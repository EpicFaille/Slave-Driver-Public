use std::collections::BTreeMap;

pub fn candidates(sizes: &[u64]) -> Vec<usize> {
    let mut counts = BTreeMap::new();

    for &size in sizes {
        *counts.entry(size).or_insert(0usize) += 1;
    }

    sizes
        .iter()
        .enumerate()
        .filter_map(|(index, size)| (counts[size] > 1).then_some(index))
        .collect()
}

pub fn matches(files: &[(u64, Option<[u8; 32]>)]) -> Vec<Vec<usize>> {
    let mut groups = BTreeMap::new();

    for (index, &(size, digest)) in files.iter().enumerate() {
        if let Some(digest) = digest {
            groups
                .entry((size, digest))
                .or_insert_with(Vec::new)
                .push(index);
        }
    }

    let mut result: Vec<_> = groups
        .into_values()
        .filter(|group| group.len() >= 2)
        .collect();

    result.sort_unstable_by_key(|group| group[0]);
    result
}

pub fn dependency_hint(relative: &str) -> bool {
    let path = relative.to_ascii_lowercase();
    let mut parts = path.split(['/', '\\']).filter(|part| !part.is_empty());
    let Some(name) = parts.next_back() else {
        return false;
    };

    if parts.any(|part| {
        matches!(
            part,
            "node_modules"
                | "vendor"
                | "target"
                | "build"
                | "dist"
                | "bin"
                | "obj"
                | "lib"
                | "libs"
                | "packages"
                | ".cargo"
                | ".gradle"
                | ".nuget"
                | ".m2"
                | ".venv"
                | "venv"
                | "site-packages"
                | "__pycache__"
                | "cmakefiles"
                | "third_party"
                | "third-party"
        )
    }) {
        return true;
    }

    matches!(
        name,
        "cargo.toml"
            | "cargo.lock"
            | "package.json"
            | "package-lock.json"
            | "npm-shrinkwrap.json"
            | "yarn.lock"
            | "pnpm-lock.yaml"
            | "requirements.txt"
            | "pyproject.toml"
            | "poetry.lock"
            | "pipfile"
            | "pipfile.lock"
            | "uv.lock"
            | "setup.py"
            | "go.mod"
            | "go.sum"
            | "pom.xml"
            | "build.gradle"
            | "build.gradle.kts"
            | "settings.gradle"
            | "settings.gradle.kts"
            | "composer.json"
            | "composer.lock"
            | "gemfile"
            | "gemfile.lock"
            | "cmakelists.txt"
            | "makefile"
            | "packages.config"
            | "packages.lock.json"
            | "directory.build.props"
    ) || [
        ".dll",
        ".lib",
        ".so",
        ".dylib",
        ".a",
        ".rlib",
        ".rmeta",
        ".jar",
        ".pyd",
        ".node",
        ".nupkg",
        ".whl",
        ".csproj",
        ".fsproj",
        ".vbproj",
        ".vcxproj",
        ".deps.json",
    ]
    .iter()
    .any(|suffix| name.ends_with(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_preserve_order_and_include_empty_files() {
        assert_eq!(candidates(&[8, 0, 3, 8, 0, 8]), vec![0, 1, 3, 4, 5]);
        assert!(candidates(&[1, 2, 3]).is_empty());
        assert!(candidates(&[]).is_empty());
        assert_eq!(candidates(&[u64::MAX, u64::MAX]), vec![0, 1]);
    }

    #[test]
    fn matches_require_size_and_full_digest() {
        let a = [1; 32];
        let mut b = a;
        b[31] = 2;
        let files = [
            (9, Some(a)),
            (9, Some(b)),
            (8, Some(a)),
            (9, Some(a)),
            (9, None),
            (9, Some(b)),
        ];

        assert_eq!(matches(&files), vec![vec![0, 3], vec![1, 5]]);
    }

    #[test]
    fn groups_follow_first_occurrence_not_key_order() {
        let files = [
            (100, Some([9; 32])),
            (0, Some([0; 32])),
            (100, Some([9; 32])),
            (0, Some([0; 32])),
            (100, Some([9; 32])),
        ];

        assert_eq!(matches(&files), vec![vec![0, 2, 4], vec![1, 3]]);
    }

    #[test]
    fn missing_and_unique_digests_never_form_groups() {
        assert!(matches(&[]).is_empty());
        assert!(matches(&[(0, None), (0, None), (0, Some([0; 32]))]).is_empty());
    }

    #[test]
    fn dependency_paths_support_both_separators_and_mixed_case() {
        for path in [
            r"App\NODE_MODULES\pkg\index.js",
            "project/Target/debug/output",
            "Project/Cargo.LOCK",
            "src/Package.JSON",
            r"Runtime\Example.DLL",
            "native/libexample.so",
            "example.CSPROJ",
            "环境/.venv/module.py",
        ] {
            assert!(dependency_hint(path), "{path}");
        }
    }

    #[test]
    fn dependency_hints_avoid_substring_matches() {
        for path in [
            "",
            "photos/building.jpg",
            "library/notes.txt",
            "vendor-old/readme.txt",
            "my-package.json",
            "example.dll.backup",
            "targets/report.pdf",
            "ordinary.txt",
        ] {
            assert!(!dependency_hint(path), "{path}");
        }
    }
}
