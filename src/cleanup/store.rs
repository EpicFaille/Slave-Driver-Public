use super::inventory::{self, Batch};
use super::schedule::{self, Plan};
use rusqlite::{Connection, TransactionBehavior, params};
use std::time::Duration;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
pub const DAY: i64 = 86400;

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Entry {
    pub batch: Batch,
    pub since: i64,
}

#[derive(Default)]
pub struct Report {
    pub plan: Plan,
    pub checked: i64,
    pub entries: Vec<Entry>,
    pub history: Vec<String>,
    pub now: i64,
    pub next_check: i64,
}

impl Report {
    pub fn eligible(&self, entry: &Entry) -> bool {
        entry.batch.hold.is_empty()
            && !entry.batch.fingerprint.is_empty()
            && entry.since > 0
            && (1..=365).contains(&self.plan.days)
            && self.now.saturating_sub(entry.since) >= self.plan.days * DAY
    }
    pub fn ready(&self) -> usize {
        self.entries.iter().filter(|e| self.eligible(e)).count()
    }
}

pub fn open() -> Result<Connection> {
    let folder = crate::data_dir();
    std::fs::create_dir_all(&folder)?;
    let db = Connection::open(folder.join("cleanup.sqlite"))?;
    initialize(&db)?;
    Ok(db)
}

pub fn initialize(db: &Connection) -> Result<()> {
    db.busy_timeout(Duration::from_secs(4))?;
    db.execute_batch("PRAGMA trusted_schema=OFF;
 CREATE TABLE IF NOT EXISTS schedule(id INTEGER PRIMARY KEY CHECK(id=1),enabled INTEGER NOT NULL,days INTEGER NOT NULL CHECK(days BETWEEN 1 AND 365),interval INTEGER,hour INTEGER,minute INTEGER,due INTEGER,checked INTEGER);
 INSERT OR IGNORE INTO schedule VALUES(1,1,14,1,4,0,0,0);
 CREATE TABLE IF NOT EXISTS batches(name TEXT PRIMARY KEY,fingerprint TEXT,files INTEGER,bytes INTEGER,hold TEXT,since INTEGER);
 CREATE TABLE IF NOT EXISTS events(id INTEGER PRIMARY KEY,local_time TEXT,message TEXT);")?;
    Ok(())
}

pub fn event(db: &Connection, message: &str) -> Result<()> {
    db.execute(
        "INSERT INTO events(local_time,message) VALUES(?,?)",
        params![schedule::display(schedule::now()), message],
    )?;
    Ok(())
}

pub fn configure(
    db: &mut Connection,
    plan: Plan,
    register: impl FnOnce(Plan, i64) -> Result<()>,
) -> Result<()> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let before = read(&tx)?;
    let now = schedule::now();
    let mut due = plan.next(now, 0)?;
    if before.plan.interval == plan.interval
        && before.plan.hour == plan.hour
        && before.plan.minute == plan.minute
        && before.next_check > now
    {
        due = before.next_check;
    }
    tx.execute(
        "UPDATE schedule SET enabled=?,days=?,interval=?,hour=?,minute=?,due=? WHERE id=1",
        params![
            plan.enabled,
            plan.days,
            plan.interval,
            plan.hour,
            plan.minute,
            due
        ],
    )?;
    register(plan, due)?;
    tx.commit()?;
    Ok(())
}

pub fn read(db: &Connection) -> Result<Report> {
    let mut report = db.query_row(
        "SELECT enabled,days,interval,hour,minute,due,checked FROM schedule WHERE id=1",
        [],
        |r| {
            Ok(Report {
                plan: Plan {
                    enabled: r.get(0)?,
                    days: r.get(1)?,
                    interval: r.get(2)?,
                    hour: r.get(3)?,
                    minute: r.get(4)?,
                },
                next_check: r.get(5)?,
                checked: r.get(6)?,
                now: schedule::now(),
                ..Default::default()
            })
        },
    )?;
    let mut query =
        db.prepare("SELECT name,fingerprint,files,bytes,hold,since FROM batches ORDER BY name")?;
    report.entries = query
        .query_map([], |r| {
            Ok(Entry {
                batch: Batch {
                    name: r.get(0)?,
                    fingerprint: r.get(1)?,
                    files: r.get(2)?,
                    bytes: r.get(3)?,
                    hold: r.get(4)?,
                },
                since: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut query =
        db.prepare("SELECT local_time || '    ' || message FROM events ORDER BY id DESC LIMIT 50")?;
    report.history = query
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(report)
}

pub fn check(db: &mut Connection, manual: bool) -> Result<Report> {
    let now = schedule::now();
    check_at(db, manual, now, || inventory::scan(crate::cleanup_root()))
}

pub fn check_at(
    db: &mut Connection,
    manual: bool,
    now: i64,
    scan: impl FnOnce() -> std::io::Result<Vec<Batch>>,
) -> Result<Report> {
    let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let previous = read(&tx)?;
    let due = previous.plan.enabled && previous.next_check <= now;
    if !manual && !due {
        return Ok(previous);
    }
    let batches = match scan() {
        Ok(batches) => batches,
        Err(e) => {
            event(&tx, "Inspection failed. Check the cleanup folder.")?;
            tx.commit()?;
            return Err(e.into());
        }
    };
    tx.execute("DELETE FROM batches", [])?;
    for batch in &batches {
        let since = previous
            .entries
            .iter()
            .find(|entry| entry.batch == *batch && batch.hold.is_empty())
            .map_or(now, |entry| entry.since.min(now));
        tx.execute(
            "INSERT INTO batches VALUES(?,?,?,?,?,?)",
            params![
                batch.name,
                batch.fingerprint,
                batch.files,
                batch.bytes,
                batch.hold,
                since
            ],
        )?;
    }
    let next = if due {
        previous.plan.next(now, previous.next_check)?
    } else {
        previous.next_check
    };
    tx.execute(
        "UPDATE schedule SET checked=?, due=? WHERE id=1",
        params![now, next],
    )?;
    let action = if manual { "Manual" } else { "Daily" };
    event(&tx, &format!("{action} check · {} batches", batches.len()))?;
    let mut result = read(&tx)?;
    result.now = now;
    tx.commit()?;
    Ok(result)
}
