use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Example {
    pub name: String,
    pub category: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub category: Option<String>,
    pub reason: String,
    pub conflict: bool,
}

fn label(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

fn tokens(name: &str) -> BTreeSet<&str> {
    let stem = match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    };

    stem.split(|c: char| !c.is_alphanumeric())
        .filter(|word| word.chars().any(char::is_alphabetic))
        .collect()
}

fn abstain(reason: &str, conflict: bool) -> Proposal {
    Proposal {
        category: None,
        reason: reason.to_owned(),
        conflict,
    }
}

fn learn(name: &str, examples: &[Example]) -> Proposal {
    let name = name.trim().to_lowercase();
    let query = tokens(&name);

    if query.is_empty() {
        return abstain("No usable name tokens.", false);
    }

    let mut seen = BTreeMap::new();
    let mut votes = BTreeMap::<String, (&str, usize)>::new();

    for example in examples {
        let Some(category) = label(Some(&example.category)) else {
            continue;
        };

        let filename = example.name.trim().to_lowercase();

        if query.is_disjoint(&tokens(&filename)) {
            continue;
        }

        let key = category.to_lowercase();

        if let Some(previous) = seen.insert(filename, key.clone()) {
            if previous != key {
                return abstain(
                    "A matching example has conflicting labels. Review needed.",
                    true,
                );
            }

            if let Some((display, _)) = votes.get_mut(&key) {
                *display = (*display).min(category);
            }

            continue;
        }

        let (display, count) = votes.entry(key).or_insert((category, 0));
        *display = (*display).min(category);
        *count += 1;
    }

    let mut ranking: Vec<_> = votes.into_values().collect();
    ranking.sort_unstable_by_key(|&(_, count)| std::cmp::Reverse(count));

    let Some(&(winner, support)) = ranking.first() else {
        return abstain("No matching approved examples.", false);
    };

    let opposition: usize = ranking.iter().skip(1).map(|&(_, count)| count).sum();

    if opposition > 0 && support <= opposition.saturating_mul(2) {
        return abstain(
            "Matching examples disagree without a decisive majority. Review needed.",
            true,
        );
    }

    if support < 2 {
        return abstain(
            "At least two distinct matching approved examples are required.",
            false,
        );
    }

    Proposal {
        category: Some(winner.into()),
        reason: format!("{support} distinct approved examples share name tokens."),
        conflict: opposition > 0,
    }
}

pub fn classify(
    name: &str,
    folder_hint: Option<&str>,
    owner: Option<&str>,
    rule: Option<&str>,
    examples: &[Example],
) -> Proposal {
    let owner = label(owner);
    let rule = label(rule);
    let folder = label(folder_hint);
    let learned = learn(name, examples);

    let Some(choice) = owner.or(rule).or(learned.category.as_deref()) else {
        return learned;
    };

    let key = choice.to_lowercase();

    let conflict = learned.conflict
        || [rule, folder, learned.category.as_deref()]
            .into_iter()
            .flatten()
            .any(|other| other.to_lowercase() != key);

    let mut reason = if owner.is_some() {
        "Owner label takes priority.".to_owned()
    } else if rule.is_some() {
        "Explicit rule applies.".to_owned()
    } else {
        learned.reason
    };

    if conflict {
        reason.push_str(" Review conflicting evidence.");
    }

    Proposal {
        category: Some(choice.into()),
        reason,
        conflict,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str, category: &str) -> Example {
        Example {
            name: name.into(),
            category: category.into(),
        }
    }

    #[test]
    fn owner_overrides_rule_even_without_a_name() {
        let result = classify("", None, Some(" Work "), Some("Home"), &[]);

        assert_eq!(result.category.as_deref(), Some("Work"));
        assert!(result.conflict);
        assert!(result.reason.contains("Owner"));
    }

    #[test]
    fn owner_and_matching_rule_do_not_conflict() {
        let result = classify(
            "anything.bin",
            Some("work"),
            Some("Work"),
            Some("WORK"),
            &[],
        );

        assert_eq!(result.category.as_deref(), Some("Work"));
        assert!(!result.conflict);
    }

    #[test]
    fn blank_owner_allows_rule_and_matching_folder() {
        let result = classify("", Some("ÉTÉ"), Some(" "), Some("Été"), &[]);

        assert_eq!(result.category.as_deref(), Some("Été"));
        assert!(!result.conflict);
    }

    #[test]
    fn blank_hints_are_absent() {
        let result = classify("unknown.xyz", Some(" "), Some("\t"), Some("\n"), &[]);

        assert_eq!(result.category, None);
        assert!(!result.conflict);
        assert!(!result.reason.is_empty());
    }

    #[test]
    fn folder_alone_cannot_assign_a_category() {
        let result = classify("unknown.bin", Some("Projects"), None, None, &[]);

        assert_eq!(result.category, None);
        assert!(!result.conflict);
        assert!(!result.reason.is_empty());
    }

    #[test]
    fn empty_or_numeric_names_do_not_learn() {
        let data = [sample("red-01.pdf", "A"), sample("red-02.pdf", "A")];

        for name in ["", "  ", "01.pdf", "12345", "---"] {
            let result = classify(name, Some("A"), None, None, &data);

            assert_eq!(result.category, None);
            assert!(!result.reason.is_empty());
            assert!(!result.conflict);
        }
    }

    #[test]
    fn shared_extension_cannot_establish_intent() {
        let data = [sample("red-01.pdf", "A"), sample("red-02.pdf", "A")];

        let result = classify("blue.pdf", None, None, None, &data);

        assert_eq!(result.category, None);
        assert!(!result.conflict);
    }

    #[test]
    fn partial_words_do_not_count_as_token_matches() {
        let data = [sample("red-01.pdf", "A"), sample("red-02.pdf", "A")];

        let result = classify("credit.pdf", None, None, None, &data);

        assert_eq!(result.category, None);
    }

    #[test]
    fn one_matching_example_is_insufficient() {
        let data = [sample("invoice-01.pdf", "Finance")];

        let result = classify("invoice-02.pdf", Some("Finance"), None, None, &data);

        assert_eq!(result.category, None);
        assert!(!result.conflict);
        assert!(!result.reason.is_empty());
    }

    #[test]
    fn two_distinct_examples_can_establish_a_category() {
        let data = [
            sample("invoice-01.pdf", "Finance"),
            sample("invoice-02.xlsx", "Finance"),
        ];

        let result = classify("INVOICE_03.txt", None, None, None, &data);

        assert_eq!(result.category.as_deref(), Some("Finance"));
        assert!(!result.conflict);
        assert!(result.reason.contains('2'));
    }

    #[test]
    fn unicode_matches_across_extensions_without_leaking_names() {
        let mut data = [
            sample("ÉTÉ_秘密.pdf", "Trips"),
            sample("été-2.png", "trips"),
        ];

        let result = classify("Été.3.txt", Some(" "), None, None, &data);

        assert_eq!(result.category.as_deref(), Some("Trips"));
        assert!(!result.conflict);
        assert!(!result.reason.contains("秘密"));
        assert!(!result.reason.contains(".pdf"));
        assert!(!result.reason.contains(".png"));

        data.reverse();

        assert_eq!(result, classify("été", None, None, None, &data));
    }

    #[test]
    fn non_latin_tokens_are_supported() {
        let data = [sample("旅行_01.jpg", "写真"), sample("旅行_02.png", "写真")];

        let result = classify("旅行_03.webp", None, None, None, &data);

        assert_eq!(result.category.as_deref(), Some("写真"));
        assert!(!result.conflict);
    }

    #[test]
    fn duplicates_and_repeated_words_cannot_create_support() {
        let data = [
            sample("blue-blue.txt", "A"),
            sample(" BLUE-blue.TXT ", "A"),
            sample("blue-2", " "),
        ];

        let result = classify("blue blue", None, None, None, &data);

        assert_eq!(result.category, None);
        assert!(!result.conflict);
    }

    #[test]
    fn contradictory_duplicate_requires_review() {
        let data = [
            sample("blue", "A"),
            sample("Blue", "B"),
            sample("blue-2", "A"),
        ];

        let result = classify("blue", None, None, None, &data);

        assert_eq!(result.category, None);
        assert!(result.conflict);
    }

    #[test]
    fn folder_never_breaks_a_tie_or_near_split() {
        let data = [
            sample("map-1", "A"),
            sample("map-2", "A"),
            sample("map-3", "B"),
            sample("map-4", "B"),
            sample("map-5", "A"),
        ];

        for end in 3..=5 {
            let result = classify("map", Some("A"), None, None, &data[..end]);

            assert_eq!(result.category, None);
            assert!(result.conflict);
            assert!(!result.reason.is_empty());
        }
    }

    #[test]
    fn strong_majority_still_flags_dissent() {
        let data = [
            sample("map-1", "A"),
            sample("map-2", "A"),
            sample("map-3", "A"),
            sample("map-4", "B"),
        ];

        let result = classify("map", None, None, None, &data);

        assert_eq!(result.category.as_deref(), Some("A"));
        assert!(result.conflict);
    }

    #[test]
    fn opposition_is_combined_across_categories() {
        let data = [
            sample("map-1", "A"),
            sample("map-2", "A"),
            sample("map-3", "A"),
            sample("map-4", "B"),
            sample("map-5", "C"),
        ];

        let result = classify("map", None, None, None, &data);

        assert_eq!(result.category, None);
        assert!(result.conflict);
    }

    #[test]
    fn folder_and_explicit_disagreements_are_visible() {
        let data = [sample("map-1", "A"), sample("map-2", "A")];

        let learned = classify("map", Some("B"), None, None, &data);

        assert_eq!(learned.category.as_deref(), Some("A"));
        assert!(learned.conflict);

        for (owner, rule) in [(Some("B"), None), (None, Some("B"))] {
            let result = classify("map", None, owner, rule, &data);

            assert_eq!(result.category.as_deref(), Some("B"));
            assert!(result.conflict);
        }
    }

    #[test]
    fn explicit_label_survives_ambiguous_learning() {
        let data = [sample("map-1", "A"), sample("map-2", "B")];

        let result = classify("map", None, Some("C"), None, &data);

        assert_eq!(result.category.as_deref(), Some("C"));
        assert!(result.conflict);
    }

    #[test]
    fn duplicate_label_casing_is_order_independent() {
        let mut data = [
            sample("map-1", "trips"),
            sample("MAP-1", "Trips"),
            sample("map-2", "trips"),
        ];

        let first = classify("map", None, None, None, &data);

        data.reverse();

        let second = classify("map", None, None, None, &data);

        assert_eq!(first, second);
        assert_eq!(first.category.as_deref(), Some("Trips"));
    }

    #[test]
    fn learning_does_not_persist_between_calls() {
        let data = [sample("map-1", "A"), sample("map-2", "A")];

        let learned = classify("map", None, None, None, &data);
        let unknown = classify("map", None, None, None, &[]);

        assert_eq!(learned.category.as_deref(), Some("A"));
        assert_eq!(unknown.category, None);
    }
}
