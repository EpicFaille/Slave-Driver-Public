#![cfg(feature = "classifier")]
use sd_engine::{Example, classify};

fn sample(name: &str, category: &str) -> Example {
    Example {
        name: name.into(),
        category: category.into(),
    }
}

#[test]
fn earlier_opinions_do_not_override_owner_or_rule() {
    let wrong = [
        sample("delta-head.png", "Art"),
        sample("delta-face.png", "Art"),
    ];
    let pick = |owner, rule| classify("delta-tail.png", Some("Art"), owner, rule, &wrong).category;
    assert_eq!(pick(Some("Study"), Some("Games")).as_deref(), Some("Study"));
    assert_eq!(pick(None, Some("Games")).as_deref(), Some("Games"));
}

#[test]
fn location_and_repeated_data_are_not_proof() {
    let same = sample("alpha-run.zzz", "Labs");
    let result = classify(
        "alpha-track.zzz",
        Some("Labs"),
        None,
        None,
        &[same.clone(), same],
    );
    assert!(result.category.is_none());
    assert!(!result.reason.is_empty());
}

#[test]
fn examples_help_and_conflict_goes_to_review() {
    let mut data = vec![
        sample("obsidian-left.zzz", "Models"),
        sample("obsidian-right.zzz", "Models"),
    ];
    let result = classify("OBSIDIAN-top.zzz", None, None, None, &data);
    assert_eq!(result.category.as_deref(), Some("Models"));
    assert!(!result.conflict);
    assert!(classify("obsidian-top.zzz", Some("School"), None, None, &data).conflict);
    data.extend([
        sample("obsidian-a.zzz", "Study"),
        sample("obsidian-b.zzz", "Study"),
    ]);
    let tied = classify("obsidian-top.zzz", None, None, None, &data);
    assert!(tied.conflict && tied.category.is_none());
    data.reverse();
    assert_eq!(tied, classify("obsidian-top.zzz", None, None, None, &data));
}

#[test]
fn no_path_or_training_data_in_rationale() {
    let data = [
        sample("draft-sensitive-name.abc", "Training"),
        sample("draft-another-name.abc", "Training"),
    ];
    let result = classify("draft-final.abc", None, None, None, &data);
    assert!(!result.reason.contains("sensitive"));
    assert!(!result.reason.contains("another-name"));
}

#[test]
fn distinct_queries_across_300_files() {
    let examples: Vec<_> = (0..100)
        .map(|i| {
            sample(
                &format!("asset{}-{i}.png", i / 2),
                &format!("Group {}", i / 2),
            )
        })
        .collect();
    let start = std::time::Instant::now();
    for i in 0..300 {
        let result = classify(
            &format!("asset{}-sample-{i}.glb", i % 50),
            None,
            None,
            None,
            &examples,
        );
        assert_eq!(result.category, Some(format!("Group {}", i % 50)));
        assert!(!result.conflict);
    }
    println!(
        "300 synthetic matches against 100 examples in {:?}",
        start.elapsed()
    );
}
