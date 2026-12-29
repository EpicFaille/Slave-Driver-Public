use super::*;
use rusqlite::Connection;
use std::{fs, os::windows::fs::OpenOptionsExt, path::PathBuf};

fn database() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    store::initialize(&db).unwrap();
    db
}
fn sample_batch() -> Batch {
    sample().entries.remove(0).batch
}

#[test]
fn local_four_am_is_the_boundary_and_missed_days_collapse() {
    let mut db = database();
    use chrono::TimeZone;
    let four = chrono::Local
        .with_ymd_and_hms(2026, 12, 28, 4, 0, 0)
        .unwrap()
        .timestamp();
    let mut calls = 0;
    for t in [four - 2, four - 1, four, four, four + DAY * 5] {
        store::check_at(&mut db, false, t, || {
            calls += 1;
            Ok(vec![])
        })
        .unwrap();
    }
    assert_eq!(calls, 3);
    let report = store::read(&db).unwrap();
    assert_eq!(report.history.len(), 3);
    assert_eq!(report.next_check, four + 6 * DAY);
}

#[test]
fn disabled_survives_reopen_and_manual_is_available() {
    let mut db = database();
    store::configure(
        &mut db,
        Plan {
            enabled: false,
            days: 30,
            ..Default::default()
        },
        |_, _| Ok(()),
    )
    .unwrap();
    store::initialize(&db).unwrap();
    let result = store::check_at(&mut db, false, DAY, || panic!("disabled scan")).unwrap();
    assert!(!result.plan.enabled);
    assert_eq!(result.plan.days, 30);
    assert!(
        store::configure(
            &mut db,
            Plan {
                enabled: true,
                days: 0,
                ..Default::default()
            },
            |_, _| Ok(())
        )
        .is_err()
    );
    assert!(
        store::configure(
            &mut db,
            Plan {
                enabled: true,
                days: 366,
                ..Default::default()
            },
            |_, _| Ok(())
        )
        .is_err()
    );
    assert_eq!(
        store::check_at(&mut db, true, DAY, || Ok(vec![sample_batch()]))
            .unwrap()
            .entries
            .len(),
        1
    );
}

#[test]
fn full_retention_required_even_after_edits_and_disappearance() {
    let mut db = database();
    let mut batch = sample_batch();
    let mut check = |time, b: &Batch| {
        store::check_at(&mut db, true, time, || Ok(vec![b.clone()]))
            .unwrap()
            .ready()
    };
    assert_eq!(check(DAY, &batch), 0);
    assert_eq!(check(15 * DAY - 1, &batch), 0);
    assert_eq!(check(15 * DAY, &batch), 1);
    batch.fingerprint = "different".into();
    assert_eq!(check(16 * DAY, &batch), 0);
    assert_eq!(check(30 * DAY, &batch), 1);
    store::check_at(&mut db, true, 31 * DAY, || Ok(vec![])).unwrap();
    assert_eq!(
        store::check_at(&mut db, true, 32 * DAY, || Ok(vec![batch]))
            .unwrap()
            .ready(),
        0
    );
}

#[test]
fn failed_read_preserves_history_and_retries() {
    let mut db = database();
    store::check_at(&mut db, true, DAY, || Ok(vec![sample_batch()])).unwrap();
    assert!(
        store::check_at(&mut db, false, DAY * 2, || Err(std::io::Error::other(
            "Offline"
        )))
        .is_err()
    );
    assert_eq!(store::read(&db).unwrap().entries.len(), 1);
    assert!(
        store::check_at(&mut db, false, DAY * 2, || Ok(vec![]))
            .unwrap()
            .entries
            .is_empty()
    );
}

#[test]
fn simulated_recycling_only_accepts_eligible_batches() {
    let mut demo = Cleanup::new(true);
    for entry in &demo.report.entries {
        demo.chosen.insert(entry.batch.name.clone());
    }
    let selected = demo.selected();
    assert_eq!(selected.len(), 1);
    demo.start(Job::Recycle(selected));
    assert_eq!(demo.report.entries.len(), 2);
    assert_eq!(demo.report.ready(), 0);
    assert!(demo.worker.is_none());
}

fn scratch() -> (PathBuf, PathBuf) {
    let profile = std::env::var_os("USERPROFILE").unwrap();
    let base = std::path::Path::new(&profile);
    inventory::safe_root(base).unwrap();
    let tag = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = base.join(format!("sd-cleanup-test-{}-{tag}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let folder = root.join(format!(
        "2026-12-28 - Disposable Slave Driver fixture {tag}"
    ));
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("Cleanup record.txt"), "Synthetic sample").unwrap();
    fs::write(folder.join("sample.dat"), b"example").unwrap();
    (root, folder)
}
#[test]
fn held_links_busy_files_dependencies_and_missing_receipts() {
    let (root, folder) = scratch();
    let scan = || inventory::scan(&root).unwrap().remove(0);
    let sample = folder.join("sample.dat");
    let original = scan();
    assert!(original.hold.is_empty(), "{}", original.hold);
    let locked = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&sample)
        .unwrap();
    assert!(!scan().hold.is_empty());
    drop(locked);
    for marker in [
        "Cargo.toml",
        ".git",
        "sample.sqlite-wal",
        "password.tmp",
        "private.tmp",
        "token.key.tmp",
    ] {
        let file = folder.join(marker);
        fs::write(&file, "Synthetic marker").unwrap();
        assert!(!scan().hold.is_empty());
        fs::remove_file(file).unwrap();
    }
    fs::create_dir(folder.join("private.tmp")).unwrap();
    assert!(!scan().hold.is_empty());
    fs::remove_dir(folder.join("private.tmp")).unwrap();
    fs::write(folder.join("scratch.tmp"), b"fixture").unwrap();
    assert!(scan().hold.is_empty());
    fs::remove_file(folder.join("scratch.tmp")).unwrap();
    let alias = root.join("alias");
    fs::hard_link(&sample, &alias).unwrap();
    assert!(!inventory::unchanged(&root, &original));
    fs::remove_file(alias).unwrap();
    fs::write(&sample, b"changed size").unwrap();
    assert!(!inventory::unchanged(&root, &original));
    fs::remove_file(folder.join("Cleanup record.txt")).unwrap();
    assert!(!scan().hold.is_empty());
    fs::remove_file(sample).unwrap();
    fs::remove_dir(folder).unwrap();
    fs::remove_dir(root).unwrap();
}

#[test]
#[ignore = "Real Windows Recycle Bin integration. Creates and recycles one synthetic batch."]
fn recycle_only_the_disposable_fixture() {
    let (root, folder) = scratch();
    let batch = inventory::scan(&root).unwrap().remove(0);
    println!("Fixture {}", folder.display());
    assert!(batch.hold.is_empty(), "{}", batch.hold);
    recycle::send(&root, &batch).unwrap();
    assert!(!folder.try_exists().unwrap());
    fs::remove_dir(root).unwrap();
}

#[test]
fn customized_clock_and_cadence_keep_their_phase() {
    use chrono::TimeZone;
    let at = |day, h, m| {
        chrono::Local
            .with_ymd_and_hms(2026, 12, day, h, m, 0)
            .unwrap()
            .timestamp()
    };
    let plan = Plan {
        interval: 3,
        hour: 18,
        minute: 35,
        days: 20,
        enabled: true,
    };
    let first = plan.next(at(1, 18, 34), 0).unwrap();
    assert_eq!(first, at(1, 18, 35));
    assert_eq!(plan.next(first, first).unwrap(), at(4, 18, 35));
    assert_eq!(plan.next(at(9, 12, 00), first).unwrap(), at(10, 18, 35));
    assert_eq!(plan.next(at(4, 18, 36), first).unwrap(), at(7, 18, 35));
    assert!(Plan { hour: 24, ..plan }.next(first, 0).is_err());
    assert!(Plan { minute: 60, ..plan }.next(first, 0).is_err());
    assert!(
        Plan {
            interval: 0,
            ..plan
        }
        .next(first, 0)
        .is_err()
    );
}
#[test]
fn failed_registration_leaves_existing_schedule_intact() {
    let mut db = database();
    let plan = Plan {
        interval: 9,
        hour: 13,
        minute: 22,
        days: 30,
        enabled: true,
    };
    let rejected = store::configure(&mut db, plan, |_, _| Err("Denied".into()));
    assert!(rejected.is_err());
    assert_eq!(store::read(&db).unwrap().plan, Plan::default());
    store::configure(&mut db, plan, |p, t| {
        assert_eq!(plan, p);
        assert!(t > schedule::now());
        Ok(())
    })
    .unwrap();
    let saved = store::read(&db).unwrap();
    assert_eq!(saved.plan, plan);
    store::check_at(&mut db, true, saved.next_check - 900, || Ok(vec![])).unwrap();
    assert_eq!(store::read(&db).unwrap().next_check, saved.next_check);
}
