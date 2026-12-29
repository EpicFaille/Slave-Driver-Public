use crate::intake::Item;
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub folder: String,
    pub recursive: bool,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            folder: String::new(),
            recursive: true,
        }
    }
}

fn valid(path: &str) -> bool {
    path.is_empty()
        || path.split('\\').all(|component| {
            !component.is_empty()
                && !component.contains(['/', ':', '\0'])
                && !component.ends_with([' ', '.'])
        })
}

fn parent(path: &str) -> &str {
    path.rsplit_once('\\').map_or("", |(folder, _)| folder)
}

impl Scope {
    pub fn covers(&self, parent: &str) -> bool {
        if !valid(parent) || !valid(&self.folder) {
            return false;
        }
        parent == self.folder
            || self.recursive
                && (self.folder.is_empty()
                    || parent
                        .strip_prefix(&self.folder)
                        .is_some_and(|rest| rest.starts_with('\\')))
    }

    pub fn includes(&self, item: &Item) -> bool {
        !item.path.is_empty() && valid(&item.path) && self.covers(parent(&item.path))
    }

    pub fn folders(&self, paths: &[String]) -> Vec<String> {
        paths
            .iter()
            .filter(|path| {
                !path.is_empty()
                    && **path != self.folder
                    && valid(path)
                    && self.covers(parent(path))
            })
            .cloned()
            .collect()
    }

    pub fn up(&mut self) {
        self.folder = if valid(&self.folder) {
            parent(&self.folder).to_owned()
        } else {
            String::new()
        };
    }
}

pub fn drive_space() -> Option<(u64, u64)> {
    let folder: Vec<u16> = crate::intake_root()
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let mut available = 0;
    let mut total = 0;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            folder.as_ptr(),
            &mut available,
            &mut total,
            std::ptr::null_mut(),
        )
    };
    (ok != 0).then_some((available, total))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> Item {
        Item {
            path: path.into(),
            version: "sample".into(),
            bytes: 10,
        }
    }

    #[test]
    fn shallow_scope_shows_files_here_and_direct_child_directories() {
        let dirs = ["", "Art", "Art\\Clips", "Art\\Clips\\Old", "Artwork"].map(String::from);
        let mut scope = Scope::default();
        assert_eq!(scope.folders(&dirs), dirs[1..]);
        assert!(scope.includes(&file(r"Art\Clips\Old\sample.png")));
        scope.recursive = false;
        assert_eq!(scope.folders(&dirs), ["Art", "Artwork"]);
        assert!(scope.covers(""));
        assert!(!scope.covers("Art"));
        assert!(scope.includes(&file("sample.png")));
        assert!(!scope.includes(&file(r"Art\sample.png")));
        scope.folder = "Art".into();
        assert_eq!(scope.folders(&dirs), [r"Art\Clips"]);
        assert!(scope.includes(&file(r"Art\sample.png")));
        assert!(!scope.includes(&file(r"Art\Clips\sample.png")));
    }

    #[test]
    fn recursive_selection_respects_boundaries_and_up_stops_at_intake() {
        let mut scope = Scope {
            folder: r"Art\Clips".into(),
            recursive: true,
        };
        assert!(scope.covers(r"Art\Clips"));
        assert!(scope.covers(r"Art\Clips\Old"));
        assert!(!scope.covers(r"Art\Clips2"));
        assert!(!scope.covers("Art"));
        scope.up();
        assert_eq!(scope.folder, "Art");
        assert!(!scope.covers("Artwork"));
        assert!(scope.includes(&file(r"Art\Clips\Old\sample.png")));
        scope.up();
        scope.up();
        assert_eq!(scope, Scope::default());
    }

    #[test]
    fn malformed_paths_never_match() {
        let mut scope = Scope::default();
        for path in [
            r"C:\data",
            r"\folder",
            r"..\folder",
            r"one\\two",
            "assets/other",
            r"one\.\test",
            r"one\",
            "reserved:file",
        ] {
            assert!(!scope.covers(path));
            assert!(!scope.includes(&file(path)));
        }
        scope.folder = r"..\folder".into();
        assert!(!scope.covers(r"..\folder"));
        scope.up();
        assert_eq!(scope, Scope::default());
    }
}
