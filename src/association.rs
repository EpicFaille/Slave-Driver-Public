use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
struct Bundle {
    files: BTreeSet<String>,
    shared: Vec<String>,
    display: Vec<String>,
    indices: Vec<usize>,
}

fn meaningful(token: &str) -> bool {
    let letters = token.chars().filter(|c| c.is_alphabetic()).count();

    if letters < 2 || (token.is_ascii() && letters < 3) {
        return false;
    }

    !matches!(
        token,
        "file"
            | "files"
            | "new"
            | "old"
            | "copy"
            | "backup"
            | "temp"
            | "test"
            | "sample"
            | "example"
            | "default"
            | "untitled"
            | "document"
            | "doc"
            | "report"
            | "notes"
            | "draft"
            | "final"
            | "image"
            | "images"
            | "img"
            | "photo"
            | "picture"
            | "dsc"
            | "screenshot"
            | "capture"
            | "scan"
            | "video"
            | "audio"
            | "recording"
            | "download"
            | "export"
            | "import"
            | "output"
            | "data"
            | "info"
            | "readme"
            | "license"
            | "config"
            | "settings"
            | "project"
            | "asset"
            | "assets"
            | "resource"
            | "resources"
            | "model"
            | "basemodel"
            | "base"
            | "mesh"
            | "material"
            | "texture"
            | "textures"
            | "normal"
            | "diffuse"
            | "albedo"
            | "roughness"
            | "metallic"
            | "color"
            | "map"
            | "animation"
            | "animations"
            | "scene"
            | "object"
            | "main"
            | "index"
    )
}

fn filename_tokens(stem: &str) -> Vec<&str> {
    stem.split(|c: char| !c.is_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect()
}

pub fn associations(paths: &[&str]) -> Vec<Option<String>> {
    let mut result = vec![None; paths.len()];
    let mut bundles = BTreeMap::<(String, Vec<String>), Bundle>::new();

    for (index, path) in paths.iter().enumerate() {
        let normalized = path.replace('\\', "/");
        let (parent, filename) = normalized.rsplit_once('/').unwrap_or(("", &normalized));
        let filename = filename.trim();

        if filename.is_empty() || filename.starts_with('.') {
            continue;
        }

        let stem = filename.rsplit_once('.').map_or(filename, |(stem, _)| stem);
        let tokens = filename_tokens(stem);
        let folded: Vec<String> = tokens.iter().map(|token| token.to_lowercase()).collect();

        let Some(anchor) = folded.iter().take(3).position(|token| meaningful(token)) else {
            continue;
        };

        if folded[..anchor]
            .iter()
            .any(|token| token.chars().all(|c| c.is_numeric()))
        {
            continue;
        }

        let key = (parent.to_lowercase(), folded[..=anchor].to_vec());
        let bundle = bundles.entry(key).or_default();

        bundle.indices.push(index);

        if !bundle.files.insert(filename.to_lowercase()) {
            continue;
        }

        if bundle.files.len() == 1 {
            bundle.shared = folded;
            bundle.display = tokens.iter().map(|token| token.to_string()).collect();
        } else {
            let common = bundle
                .shared
                .iter()
                .zip(&folded)
                .take_while(|(left, right)| left == right)
                .count();

            bundle.shared.truncate(common);
            bundle.display.truncate(common);
        }
    }

    for bundle in bundles.into_values() {
        if bundle.files.len() < 2 {
            continue;
        }

        let label = bundle
            .display
            .iter()
            .take(4)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        let label: String = label.chars().take(64).collect();

        for index in bundle.indices {
            result[index] = Some(label.clone());
        }
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn labels(paths: &[&str]) -> Vec<Option<String>> {
        associations(paths)
    }

    #[test]
    fn groups_related_assets_across_extensions() {
        let paths = [
            r"Models\Lumen_BaseModel.glb",
            r"Models\Lumen_Normal.png",
            r"Models\Lumen_Animations.fbx",
            r"Models\Unrelated.txt",
        ];

        let result = labels(&paths);

        assert_eq!(result[0].as_deref(), Some("Lumen"));
        assert_eq!(result[0], result[1]);
        assert_eq!(result[1], result[2]);
        assert_eq!(result[3], None);
    }

    #[test]
    fn preserves_a_shared_leading_phrase() {
        let paths = [
            "Art/Silver_Forest_Model.glb",
            "Art/Silver-Forest-Normal.png",
            "Art/Silver Forest Animations.fbx",
        ];

        assert_eq!(labels(&paths), vec![Some("Silver Forest".into()); 3]);
    }

    #[test]
    fn recognizes_identical_meaningful_stems() {
        let paths = ["Orion.pdf", "Orion.docx", "Orion.xlsx"];

        assert_eq!(labels(&paths), vec![Some("Orion".into()); 3]);
    }

    #[test]
    fn respects_windows_parent_folders() {
        let paths = [
            r"C:\Assets\Lumen.glb",
            "c:/assets/LUMEN.png",
            r"C:\Other\Lumen.fbx",
            r"D:\Assets\Lumen.jpg",
        ];

        assert_eq!(
            labels(&paths),
            vec![Some("Lumen".into()), Some("Lumen".into()), None, None]
        );
    }

    #[test]
    fn rejects_generic_and_numeric_names() {
        let paths = [
            "IMG_001.jpg",
            "IMG_002.png",
            "Screenshot_2026.png",
            "Screenshot_2025.jpg",
            "Document.pdf",
            "Document.docx",
            "Normal.png",
            "Normal.jpg",
            "123.fbx",
            "123.glb",
        ];

        assert_eq!(labels(&paths), vec![None; paths.len()]);
    }

    #[test]
    fn generic_leading_token_requires_a_meaningful_anchor() {
        let paths = [
            "Project_Aurora_Model.glb",
            "Project_Aurora_Texture.png",
            "Project_Orion_Notes.txt",
        ];

        assert_eq!(
            labels(&paths),
            vec![
                Some("Project Aurora".into()),
                Some("Project Aurora".into()),
                None,
            ]
        );
    }

    #[test]
    fn repeated_paths_do_not_create_a_bundle() {
        let paths = [r"Art\Lumen.png", "art/LUMEN.PNG", r"ART\Lumen.png"];

        assert_eq!(labels(&paths), vec![None; 3]);
    }

    #[test]
    fn repeated_paths_share_a_valid_bundle() {
        let paths = ["Lumen.png", "LUMEN.PNG", "Lumen.glb"];

        assert_eq!(labels(&paths), vec![Some("Lumen".into()); 3]);
    }

    #[test]
    fn supports_unicode_and_mixed_case() {
        let paths = [
            "Étoile_Model.glb",
            "ÉTOILE_normal.png",
            "星空_模型.fbx",
            "星空_材质.png",
        ];

        assert_eq!(
            labels(&paths),
            vec![
                Some("Étoile".into()),
                Some("Étoile".into()),
                Some("星空".into()),
                Some("星空".into()),
            ]
        );
    }

    #[test]
    fn avoids_partial_word_matches() {
        let paths = ["Lumen.glb", "Lumenthon.png", "LumenExtra.fbx"];

        assert_eq!(labels(&paths), vec![None; 3]);
    }

    #[test]
    fn preserves_input_order_across_interleaved_bundles() {
        let paths = [
            "Orion.glb",
            "Aurora.png",
            "Unknown.txt",
            "Orion.fbx",
            "Aurora.jpg",
        ];

        assert_eq!(
            labels(&paths),
            vec![
                Some("Orion".into()),
                Some("Aurora".into()),
                None,
                Some("Orion".into()),
                Some("Aurora".into()),
            ]
        );
    }

    #[test]
    fn handles_empty_inputs_and_hidden_files() {
        assert!(associations(&[]).is_empty());

        let paths = ["", " ", ".env", ".env.local", "folder/", "Solo.glb"];

        assert_eq!(labels(&paths), vec![None; paths.len()]);
    }
}
