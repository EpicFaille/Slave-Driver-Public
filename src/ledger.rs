use crate::intake::Item;
use rusqlite::{Connection, Error, Result, Row, TransactionBehavior, params};
use std::{collections::HashSet, path::Path};

pub struct Ledger(Connection);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReviewStats {
    pub accepted: usize,
    pub overridden: usize,
    pub manual: usize,
}

impl ReviewStats {
    pub fn acceptance(&self) -> Option<f64> {
        let suggestions = self.accepted + self.overridden;
        (suggestions > 0).then(|| 100.0 * self.accepted as f64 / suggestions as f64)
    }
}

#[derive(Debug, Clone)]
pub struct Record {
    pub item: Item,
    pub label: String,
    pub trained: bool,
    pub time: String,
    pub action: String,
    pub revision: i64,
}

impl Record {
    fn read(row: &Row<'_>) -> Result<Self> {
        Ok(Self {
            revision: row.get("id")?,
            item: Item {
                path: row.get("path")?,
                version: row.get("version")?,
                bytes: row.get("bytes")?,
            },
            label: row.get("category")?,
            trained: row.get("train")?,
            time: format!("{} UTC", row.get::<_, String>("created")?),
            action: row.get("action")?,
        })
    }

    pub fn revoked(&self) -> bool {
        self.action == "Revoked"
    }
}

fn valid_label(label: &str) -> Result<&str> {
    if label.trim().is_empty() || label.chars().count() > 64 || label.chars().any(char::is_control)
    {
        return Err(Error::InvalidParameterName("Invalid label".into()));
    }
    Ok(label.trim())
}

impl Ledger {
    pub fn open(path: &Path) -> Result<Self> {
        Self::initialize(Connection::open(path)?)
    }

    fn initialize(mut conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA trusted_schema=OFF;")?;
        let tx = conn.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS preferences(name TEXT PRIMARY KEY,value TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS decisions(
              id INTEGER PRIMARY KEY,
              path TEXT NOT NULL, version TEXT NOT NULL, bytes INTEGER NOT NULL,
              category TEXT NOT NULL, train INTEGER NOT NULL,
              created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
              UNIQUE(path,version,bytes)
            );
            CREATE TABLE IF NOT EXISTS decision_events(
              id INTEGER PRIMARY KEY,
              path TEXT NOT NULL, version TEXT NOT NULL, bytes INTEGER NOT NULL,
              category TEXT NOT NULL, train INTEGER NOT NULL,
              created TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
              action TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS event_file ON decision_events(path,version,bytes,id);
            CREATE TABLE IF NOT EXISTS review_evidence(
              decision_id INTEGER PRIMARY KEY REFERENCES decision_events(id),
              suggestion TEXT,
              accepted INTEGER CHECK(accepted IN (0,1)),
              CHECK((suggestion IS NULL) = (accepted IS NULL))
            );
            INSERT INTO decision_events(path,version,bytes,category,train,created,action)
              SELECT path,version,bytes,category,train,created,'Approved' FROM decisions d
              WHERE NOT EXISTS (SELECT 1 FROM decision_events e
                WHERE e.path=d.path AND e.version=d.version AND e.bytes=d.bytes)
              ORDER BY d.id;",
        )?;
        tx.commit()?;
        Ok(Self(conn))
    }

    pub fn grouping(&self) -> crate::review::Mode {
        let value = self
            .0
            .query_row(
                "SELECT value FROM preferences WHERE name='grouping'",
                [],
                |row| row.get::<_, String>(0),
            )
            .unwrap_or_default();
        crate::review::Mode::CHOICES
            .into_iter()
            .find(|mode| mode.title() == value)
            .unwrap_or_default()
    }

    pub fn save_grouping(&self, mode: crate::review::Mode) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO preferences VALUES ('grouping',?)",
            [mode.title()],
        )?;
        Ok(())
    }

    fn latest(&self, revoked: bool) -> Result<Vec<Record>> {
        let mut stmt = self.0.prepare(
            "SELECT * FROM decision_events
             WHERE id IN (SELECT MAX(id) FROM decision_events GROUP BY path,version,bytes)
             AND (action='Revoked')=?
             ORDER BY id DESC",
        )?;
        stmt.query_map([revoked], Record::read)?.collect()
    }

    pub fn history(&self) -> Result<Vec<Record>> {
        self.latest(false)
    }

    pub fn revoked(&self) -> Result<Vec<Record>> {
        self.latest(true)
    }

    pub fn timeline(&self, item: &Item) -> Result<Vec<Record>> {
        let mut stmt = self.0.prepare(
            "SELECT * FROM decision_events WHERE path=? AND version=? AND bytes=? ORDER BY id DESC",
        )?;
        stmt.query_map(params![item.path, item.version, item.bytes], Record::read)?
            .collect()
    }

    pub fn review_stats(&self) -> Result<ReviewStats> {
        self.0.query_row(
            "SELECT COUNT(CASE WHEN accepted=1 THEN 1 END),
                    COUNT(CASE WHEN accepted=0 THEN 1 END),
                    COUNT(*) - COUNT(accepted)
             FROM review_evidence r
             JOIN decision_events d ON d.id=r.decision_id
             WHERE d.action='Approved'",
            [],
            |row| {
                Ok(ReviewStats {
                    accepted: row.get(0)?,
                    overridden: row.get(1)?,
                    manual: row.get(2)?,
                })
            },
        )
    }

    #[cfg(test)]
    pub fn approve(&mut self, items: &[Item], label: &str, train: bool) -> Result<()> {
        self.approve_review(items, label, train, &vec![None; items.len()])
    }

    pub fn approve_review(
        &mut self,
        items: &[Item],
        label: &str,
        train: bool,
        suggestions: &[Option<String>],
    ) -> Result<()> {
        let label = valid_label(label)?;
        if items.is_empty() {
            return Err(Error::InvalidParameterName("Empty selection".into()));
        }
        if suggestions.len() != items.len() {
            return Err(Error::InvalidParameterName("Mismatched suggestions".into()));
        }
        let normalized = label.to_lowercase();
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        {
            let mut insert = tx.prepare(
                "INSERT INTO decision_events(path,version,bytes,category,train,action)
                SELECT ?1,?2,?3,?4,?5,'Approved'
                WHERE COALESCE((SELECT action FROM decision_events
                  WHERE path=?1 AND version=?2 AND bytes=?3
                  ORDER BY id DESC LIMIT 1),'Revoked')='Revoked'",
            )?;
            let mut evidence = tx.prepare(
                "INSERT INTO review_evidence(decision_id,suggestion,accepted) VALUES (?,?,?)",
            )?;
            for (i, suggestion) in items.iter().zip(suggestions) {
                let shown = suggestion.as_deref().map(valid_label).transpose()?;
                let accepted = shown.map(|value| value.to_lowercase() == normalized);
                if insert.execute(params![i.path, i.version, i.bytes, label, train])? != 1 {
                    return Err(Error::QueryReturnedNoRows);
                }
                evidence.execute(params![tx.last_insert_rowid(), shown, accepted])?;
            }
        }
        tx.commit()
    }

    fn append(&mut self, current: &Record, label: &str, train: bool, action: &str) -> Result<()> {
        let item = &current.item;
        let inserted = self.0.execute(
            "INSERT INTO decision_events(path,version,bytes,category,train,action)
             SELECT ?1,?2,?3,?4,?5,?6
             WHERE ?7=(SELECT MAX(id) FROM decision_events
                WHERE path=?1 AND version=?2 AND bytes=?3)",
            params![
                item.path,
                item.version,
                item.bytes,
                label,
                train,
                action,
                current.revision
            ],
        )?;
        if inserted == 1 {
            Ok(())
        } else {
            Err(Error::QueryReturnedNoRows)
        }
    }

    pub fn correct(&mut self, current: &Record, label: &str, train: bool) -> Result<()> {
        let label = valid_label(label)?;
        let action = if current.revoked() {
            "Restored"
        } else {
            "Corrected"
        };
        self.append(current, label, train, action)
    }

    pub fn revoke(&mut self, current: &Record) -> Result<()> {
        if current.revoked() {
            return Err(Error::QueryReturnedNoRows);
        }
        self.append(current, &current.label, false, "Revoked")
    }

    pub fn restore(&mut self, current: &Record, previous: &Record) -> Result<()> {
        if current.item != previous.item
            || previous.revoked()
            || previous.revision >= current.revision
        {
            return Err(Error::QueryReturnedNoRows);
        }
        let original = self.0.query_row(
            "SELECT * FROM decision_events WHERE id=?",
            [previous.revision],
            Record::read,
        )?;
        if current.item != original.item || original.revoked() {
            return Err(Error::QueryReturnedNoRows);
        }
        self.append(current, &original.label, original.trained, "Restored")
    }
}

pub fn pending(stable: &[Item], history: &[Record]) -> Vec<Item> {
    let recorded: HashSet<_> = history
        .iter()
        .map(|r| (&r.item.path, &r.item.version, r.item.bytes))
        .collect();
    stable
        .iter()
        .filter(|i| !recorded.contains(&(&i.path, &i.version, i.bytes)))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(version: &str) -> Item {
        Item {
            path: "basalt.glb".into(),
            version: version.into(),
            bytes: 42,
        }
    }

    #[test]
    fn old_approvals_import_once_and_revocation_survives_reopen() {
        let legacy = Connection::open_in_memory().unwrap();
        legacy
            .execute_batch(
                "CREATE TABLE decisions(
            id INTEGER PRIMARY KEY, path TEXT, version TEXT, bytes INTEGER,
            category TEXT, train INTEGER, created TEXT, UNIQUE(path,version,bytes));
            INSERT INTO decisions VALUES(1,'basalt.glb','a',42,'World',1,'2026-12-01 08:00:00');",
            )
            .unwrap();
        let mut db = Ledger::initialize(legacy).unwrap();
        assert_eq!(db.review_stats().unwrap(), ReviewStats::default());
        let first = db.history().unwrap().remove(0);
        assert_eq!(first.item, sample("a"));
        assert_eq!(first.time, "2026-12-01 08:00:00 UTC");
        assert!(first.trained);
        db.revoke(&first).unwrap();
        let mut db = Ledger::initialize(db.0).unwrap();
        assert!(db.history().unwrap().is_empty());
        assert_eq!(db.timeline(&first.item).unwrap().len(), 2);
        let revoked = db.revoked().unwrap().remove(0);
        assert!(!revoked.trained);
        db.restore(&revoked, &first).unwrap();
        assert!(db.history().unwrap()[0].trained);
        assert_eq!(db.timeline(&first.item).unwrap().len(), 3);
        let old: String =
            db.0.query_row("SELECT category FROM decisions WHERE id=1", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(old, "World");
        assert_eq!(db.review_stats().unwrap(), ReviewStats::default());
    }

    #[test]
    fn historical_decisions_have_no_inferred_suggestions_or_manual_counts() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE decision_events(
                id INTEGER PRIMARY KEY, path TEXT, version TEXT, bytes INTEGER,
                category TEXT, train INTEGER, created TEXT DEFAULT CURRENT_TIMESTAMP, action TEXT);
             INSERT INTO decision_events(path,version,bytes,category,train,action)
             VALUES ('basalt.glb','a',42,'World',1,'Approved'),
                    ('basalt.glb','b',42,'School',0,'Approved');",
            )
            .unwrap();
        let mut db = Ledger::initialize(connection).unwrap();
        assert_eq!(db.history().unwrap().len(), 2);
        assert_eq!(db.review_stats().unwrap(), ReviewStats::default());
        db.approve_review(&[sample("c")], "World", false, &[None])
            .unwrap();
        let stats = db.review_stats().unwrap();
        assert_eq!(stats.manual, 1);
        assert_eq!(stats.acceptance(), None);
    }

    #[test]
    fn acceptance_compares_what_was_shown_at_approval_and_excludes_manual_labels() {
        let mut db = Ledger::open(Path::new(":memory:")).unwrap();
        let items = [sample("a"), sample("b"), sample("c")];
        let shown = [Some("ÉTÉ".into()), None, Some("School".into())];
        db.approve_review(&items, " été ", true, &shown).unwrap();
        let expected = ReviewStats {
            accepted: 1,
            overridden: 1,
            manual: 1,
        };
        assert_eq!(db.review_stats().unwrap(), expected);
        assert_eq!(expected.acceptance(), Some(50.0));
        let last = db.history().unwrap().remove(0);
        let suggestion: String =
            db.0.query_row(
                "SELECT suggestion FROM review_evidence WHERE decision_id=?",
                [last.revision],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(suggestion, "School");
        db.correct(&last, "School", false).unwrap();
        db.revoke(&db.history().unwrap()[0]).unwrap();
        db.restore(&db.revoked().unwrap()[0], &last).unwrap();
        let db = Ledger::initialize(db.0).unwrap();
        assert_eq!(db.review_stats().unwrap(), expected);
        assert_eq!(db.history().unwrap().len(), 3);
    }

    #[test]
    fn review_requires_one_valid_suggestion_slot_per_item_and_rolls_back_on_failure() {
        let mut db = Ledger::open(Path::new(":memory:")).unwrap();
        let items = [sample("1"), sample("2")];
        assert!(db.approve_review(&items, "World", false, &[None]).is_err());
        assert!(
            db.approve_review(&items, "World", false, &[None, Some(" ".into())])
                .is_err()
        );
        assert!(db.history().unwrap().is_empty());
        db.0.execute_batch(
            "CREATE TRIGGER fail_evidence BEFORE INSERT ON review_evidence
             WHEN NEW.suggestion='Test' BEGIN SELECT RAISE(ABORT,'stop'); END;",
        )
        .unwrap();
        assert!(
            db.approve_review(&items, "World", true, &[None, Some("Test".into())])
                .is_err()
        );
        assert!(db.history().unwrap().is_empty());
        assert_eq!(db.review_stats().unwrap(), ReviewStats::default());
        let rows: i64 =
            db.0.query_row("SELECT count(*) FROM review_evidence", [], |r| r.get(0))
                .unwrap();
        assert_eq!(rows, 0);
    }

    #[test]
    fn correction_changes_only_one_version_and_rejects_stale_edits() {
        let mut db = Ledger::open(Path::new(":memory:")).unwrap();
        let items = [sample("1"), sample("2")];
        db.approve(&items, "Models", true).unwrap();
        let before = db.history().unwrap();
        let edited = &before[0];
        assert!(db.correct(edited, "  ", true).is_err());
        db.correct(edited, " Animation ", false).unwrap();
        assert!(db.revoke(edited).is_err());
        assert!(db.correct(edited, "Wrong", true).is_err());
        let after = db.history().unwrap();
        assert_eq!(after.len(), 2);
        assert_eq!(after[0].label, "Animation");
        assert!(!after[0].trained);
        assert_eq!(after[1].label, "Models");
        assert!(after[1].trained);
        assert!(db.restore(&after[0], &before[1]).is_err());
        db.restore(&after[0], edited).unwrap();
        let final_rows = db.history().unwrap();
        assert_eq!(final_rows.len(), 2);
        assert!(final_rows.iter().all(|r| r.trained && r.label == "Models"));
        assert_eq!(db.timeline(&edited.item).unwrap().len(), 3);
    }

    #[test]
    fn revoked_file_can_be_approved_again_without_reusing_training() {
        let mut db = Ledger::open(Path::new(":memory:")).unwrap();
        let items = [sample("1")];
        db.approve(&items, "Art", true).unwrap();
        let first = db.history().unwrap().remove(0);
        db.revoke(&first).unwrap();
        let revoked = db.revoked().unwrap().remove(0);
        assert_eq!(pending(&items, &db.history().unwrap()), items);
        db.approve(&items, "School", false).unwrap();
        assert!(db.restore(&revoked, &first).is_err());
        assert!(db.revoked().unwrap().is_empty());
        assert!(!db.history().unwrap()[0].trained);
        assert_eq!(db.timeline(&items[0]).unwrap().len(), 3);
    }

    #[test]
    #[cfg(feature = "classifier")]
    fn taking_back_an_example_withdraws_the_suggestion() {
        let mut db = Ledger::open(Path::new(":memory:")).unwrap();
        let items = [
            sample("1"),
            Item {
                path: "basalt-02.glb".into(),
                ..sample("2")
            },
            Item {
                path: "basalt-03.glb".into(),
                ..sample("3")
            },
        ];
        db.approve(&items[..2], "Rocks", true).unwrap();
        let first = db.history().unwrap();
        assert_eq!(crate::review::groups(&items, &first)[0].category, "Rocks");
        db.correct(&first[0], "Rocks", false).unwrap();
        let second = db.history().unwrap();
        assert!(
            crate::review::groups(&items, &second)[0]
                .category
                .is_empty()
        );
        db.restore(&second[0], &first[0]).unwrap();
        assert_eq!(
            crate::review::groups(&items, &db.history().unwrap())[0].category,
            "Rocks"
        );
    }
    #[test]
    fn saved_decisions_survive_reopening() {
        let dir = std::env::temp_dir().join(format!(
            "sd-ledger-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("demo.sqlite");
        let items = [Item {
            path: "A.png".into(),
            version: "1".into(),
            bytes: 19,
        }];
        Ledger::open(&path)
            .unwrap()
            .approve(&items, "Test", true)
            .unwrap();
        let history = Ledger::open(&path).unwrap().history().unwrap();
        assert_eq!(history[0].label, "Test");
        assert!(history[0].trained && pending(&items, &history).is_empty());
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn receipt_is_scoped_and_atomic() {
        let mut db = Ledger::open(Path::new(":memory:")).unwrap();
        let a = Item {
            path: "a'b.doc".into(),
            version: "1".into(),
            bytes: 13,
        };
        let b = Item {
            version: "2".into(),
            ..a.clone()
        };
        db.approve(std::slice::from_ref(&a), "Study", false)
            .unwrap();
        assert!(db.approve(&[b.clone(), a.clone()], "Art", true).is_err());
        let h = db.history().unwrap();
        assert_eq!(h.len(), 1);
        assert!(!h[0].trained);
        assert_eq!(pending(&[a, b.clone()], &h), vec![b]);
    }
}
