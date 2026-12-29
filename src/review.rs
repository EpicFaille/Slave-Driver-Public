use crate::{
    intake::Item,
    ledger::{Record, pending},
};
use std::collections::BTreeMap;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Mode {
    #[default]
    Related,
    Category,
    Folder,
    Type,
    Individual,
}
impl Mode {
    pub const CHOICES: [Self; 4] = [Self::Related, Self::Category, Self::Folder, Self::Type];
    pub fn title(self) -> &'static str {
        match self {
            Self::Related => "Related files",
            Self::Category => "Category",
            Self::Folder => "Folder",
            Self::Type => "File type",
            Self::Individual => "Individual",
        }
    }
}

pub fn extension(item: &Item) -> String {
    std::path::Path::new(item.name())
        .extension()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .map_or_else(|| "Other".into(), str::to_uppercase)
}

pub fn destination(items: &[Item], conflict: bool, related: bool) -> &'static str {
    if items
        .iter()
        .any(|i| crate::identity::dependency_hint(&i.path))
    {
        return "Keep in place · possible dependency";
    }
    if conflict {
        return "Resolve the category conflict first";
    }
    let mut asset = false;
    let mut code = false;
    for item in items {
        match extension(item).as_str() {
            "GLB" | "GLTF" | "OBJ" | "FBX" | "STL" | "BLEND" => asset = true,
            "PNG" | "TGA" | "JPEG" | "JPG" | "WEBP" | "MD" | "TXT" if related => (),
            "RS" | "JS" | "CS" | "JAVA" | "PY" | "TS" => code = true,
            _ => return "Choose a destination after review",
        }
    }
    match (asset, code) {
        (true, false) => r"Assets\3D",
        (false, true) => r"Assets\Development",
        _ => "Choose a destination after review",
    }
}

#[derive(Clone)]
pub struct Group {
    pub folder: String,
    pub kind: String,
    pub category: String,
    pub reason: String,
    pub conflict: bool,
    pub related: bool,
    pub destination: &'static str,
    pub items: Vec<Item>,
}

#[cfg(feature = "classifier")]
pub const ENGINE: &str = "Local classifier";
#[cfg(not(feature = "classifier"))]
pub const ENGINE: &str = "File types only";

pub fn groups(items: &[Item], history: &[Record]) -> Vec<Group> {
    organize(items, history, Mode::Related)
}

pub fn organize(items: &[Item], history: &[Record], mode: Mode) -> Vec<Group> {
    #[cfg(feature = "classifier")]
    let examples: Vec<_> = history
        .iter()
        .filter(|r| r.trained)
        .map(|r| sd_engine::Example {
            name: r.item.name().into(),
            category: r.label.clone(),
        })
        .collect();
    let mut by_evidence = BTreeMap::new();
    let batch = pending(items, history);
    let labels = if mode == Mode::Related {
        crate::association::associations(&batch.iter().map(|i| i.path.as_str()).collect::<Vec<_>>())
    } else {
        vec![None; batch.len()]
    };
    for (item, association) in batch.into_iter().zip(labels) {
        #[cfg(feature = "classifier")]
        let (category, reason, conflict) = {
            let p = sd_engine::classify(item.name(), None, None, None, &examples);
            (
                if p.conflict { None } else { p.category }.unwrap_or_default(),
                p.reason,
                p.conflict,
            )
        };
        #[cfg(not(feature = "classifier"))]
        let (category, reason, conflict) = (String::new(), String::from("Label required"), false);
        let folder = item.group().to_string();
        let related = association.is_some();
        let kind = match mode {
            Mode::Individual => item.name().to_owned(),
            Mode::Related if related => association.unwrap(),
            Mode::Folder => folder.clone(),
            Mode::Category if !category.is_empty() => category.clone(),
            Mode::Category if conflict => "Conflicting labels".into(),
            Mode::Category => "Unknown".into(),
            Mode::Related if !category.is_empty() => category.clone(),
            _ => format!("{} files", extension(&item)),
        };
        let source = if mode == Mode::Category
            || mode == Mode::Type
            || (mode == Mode::Related && !related && !category.is_empty())
        {
            "Across scope".to_owned()
        } else {
            folder
        };
        by_evidence
            .entry((source, kind, category, conflict, related))
            .or_insert_with(|| (reason, Vec::new()))
            .1
            .push(item);
    }
    by_evidence
        .into_iter()
        .map(
            |((folder, kind, category, conflict, related), (reason, items))| {
                let destination = destination(&items, conflict, related);
                Group {
                    folder,
                    kind,
                    category,
                    reason,
                    conflict,
                    related,
                    destination,
                    items,
                }
            },
        )
        .collect()
}

pub fn ready(previous: &[Item], now: &[Item]) -> Vec<Item> {
    now.iter()
        .filter(|item| previous.binary_search(item).is_ok())
        .cloned()
        .collect()
}

pub fn retained(
    old: &Group,
    checked: &std::collections::BTreeSet<usize>,
    new: &Group,
) -> std::collections::BTreeSet<usize> {
    new.items
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            old.items
                .binary_search(item)
                .is_ok_and(|i| checked.contains(&i))
        })
        .map(|(index, _)| index)
        .collect()
}

pub fn notify(new: usize, settled: bool, threshold: usize) -> bool {
    new >= threshold || (settled && new > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn file(name: &str) -> Item {
        Item {
            path: name.into(),
            version: "1".into(),
            bytes: 12,
        }
    }

    #[test]
    fn type_and_folder_separate_unknowns() {
        let batch = [
            file("a.png"),
            file("b.PNG"),
            file("c.doc"),
            file(r"sub\d.png"),
        ];
        let result = groups(&batch, &[]);
        assert_eq!(result.len(), 3);
        assert!(result.iter().all(|g| g.category.is_empty()));
        assert!(
            result
                .iter()
                .any(|g| g.kind == "PNG files" && g.items.len() == 2)
        );
    }

    #[test]
    fn new_arrivals_do_not_inherit_checks() {
        let old = groups(&[file("a.xyz"), file("c.xyz")], &[]);
        let new = groups(&[file("a.xyz"), file("b.xyz"), file("c.xyz")], &[]);
        assert_eq!(retained(&old[0], &[1].into(), &new[0]), [2].into());
    }

    #[cfg(feature = "classifier")]
    #[test]
    fn deliberate_examples_only() {
        let mut ledger = crate::ledger::Ledger::open(std::path::Path::new(":memory:")).unwrap();
        let input = [
            file("stone-01.glb"),
            file("stone-02.glb"),
            file("stone-03.glb"),
            file("stone-04.glb"),
        ];
        ledger.approve(&input[..1], "World", false).unwrap();
        ledger.approve(&input[1..2], "World", true).unwrap();
        let partial = groups(&input, &ledger.history().unwrap());
        assert_eq!(partial[0].items.len(), 2);
        assert!(partial[0].category.is_empty());
        ledger.approve(&input[2..3], "World", true).unwrap();
        let result = groups(&input, &ledger.history().unwrap());
        assert_eq!(result[0].items.len(), 1);
        assert_eq!(result[0].category, "World");
    }
    #[test]
    fn bundles_and_destinations() {
        let set = [
            file(r"Art\Lumen_Base.glb"),
            file(r"Art\Lumen_Normal.png"),
            file(r"Art\Lumen_Rig.fbx"),
        ];
        let result = groups(&set, &[]);
        assert_eq!(result.len(), 1);
        assert!(result[0].related);
        assert_eq!(result[0].destination, r"Assets\3D");
        assert_eq!(organize(&set, &[], Mode::Type).len(), 3);
        assert_eq!(organize(&set, &[], Mode::Individual).len(), 3);
        assert!(destination(&[file(r"vendor\asset.glb")], false, false).contains("dependency"));
        assert!(destination(&set, true, true).contains("conflict"));
    }
    #[test]
    fn imports_are_batched() {
        let demo = Item {
            path: "abc.foo".into(),
            bytes: 9,
            version: "initial".into(),
        };
        let items = vec![demo; 300];
        assert!(ready(&[], &items).is_empty());
        assert_eq!(ready(&items, &items).len(), 300);
        assert_eq!(groups(&items, &[]).len(), 1);
        assert!(!notify(24, false, 25));
        assert!(notify(25, false, 25));
        assert!(notify(3, false, 3));
        assert!(!notify(3, false, 4));
        assert!(notify(1, true, 25));
        assert!(!notify(0, true, 25));
    }
}
