use crate::settings::Settings;
use std::{
    fs::{self, OpenOptions},
    io,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
    GetFileInformationByHandle,
};

pub const ROOT: &str = r"Intake";
const UNSAFE_ATTRIBUTES: u32 = 0x401400;
const MAX_ITEMS: usize = 50000;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Item {
    pub path: String,
    pub version: String,
    pub bytes: u64,
}

impl Item {
    pub fn name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or("")
    }
    pub fn group(&self) -> &str {
        self.path.rsplit_once('\\').map_or(ROOT, |x| x.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub parent: String,
    pub reason: &'static str,
    pub error: bool,
}

#[derive(Default)]
pub struct Scan {
    pub items: Vec<Item>,
    pub folders: Vec<String>,
    pub gaps: Vec<Gap>,
    pub excluded: usize,
    pub errors: usize,
    pub incomplete: bool,
}

impl Scan {
    fn gap(&mut self, parent: &str, reason: &'static str, error: bool) {
        if error {
            self.errors += 1;
        } else {
            self.excluded += 1;
        }
        self.gaps.push(Gap {
            parent: parent.into(),
            reason,
            error,
        });
    }
}

pub(crate) fn blocked(name: &str) -> bool {
    let name = name.to_lowercase();
    name.starts_with(['.', '$', '~'])
        || name == "read me.txt"
        || [
            "private",
            "passport",
            "password",
            "credential",
            "secret",
            "recovery key",
            "token",
            "node_modules",
            "wallet",
            "appdata",
            "keychain",
        ]
        .iter()
        .any(|s| name.contains(s))
        || matches!(
            name.rsplit('.').next(),
            Some(
                "vhdx"
                    | "vhd"
                    | "vmdk"
                    | "pem"
                    | "key"
                    | "kdbx"
                    | "pfx"
                    | "crdownload"
                    | "partial"
                    | "part"
                    | "tmp"
                    | "download"
            )
        )
}

pub(crate) fn identify(path: &Path) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let file = OpenOptions::new()
        .access_mode(0)
        .share_mode(7)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    information(&file)
}
fn information(file: &fs::File) -> io::Result<BY_HANDLE_FILE_INFORMATION> {
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & (UNSAFE_ATTRIBUTES | 6) != 0 {
        return Err(io::Error::other("Link or remote entry"));
    }
    Ok(info)
}

fn inventory_item(root: &Path, path: &Path) -> io::Result<Item> {
    let relative = path
        .strip_prefix(root)
        .map_err(io::Error::other)?
        .to_str()
        .ok_or_else(|| io::Error::other("Invalid name"))?;
    let info = identify(path)?;
    describe(relative, info)
}

fn describe(relative: &str, info: BY_HANDLE_FILE_INFORMATION) -> io::Result<Item> {
    if info.dwFileAttributes & 16 != 0 || info.nNumberOfLinks > 1 {
        return Err(io::Error::other("Directory or shared file"));
    }
    let bytes = (info.nFileSizeHigh as u64) << 32 | info.nFileSizeLow as u64;
    let time = info.ftLastWriteTime;
    let version = format!(
        "{}-{}-{}-{}-{}",
        info.dwVolumeSerialNumber,
        info.nFileIndexHigh,
        info.nFileIndexLow,
        time.dwHighDateTime,
        time.dwLowDateTime
    );
    Ok(Item {
        path: relative.into(),
        version,
        bytes,
    })
}

fn repository(dir: &Path) -> io::Result<bool> {
    for marker in [".git", ".hg", ".svn"] {
        if dir.join(marker).try_exists()? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn managed(dir: &Path) -> bool {
    repository(dir).unwrap_or(true)
}

pub fn current(root: &Path, item: &Item) -> bool {
    let mut path = root.to_path_buf();
    if identify(&path).is_err() || managed(&path) {
        return false;
    }
    for name in item.path.split('\\') {
        if name.is_empty() || name.contains(['/', ':']) || blocked(name) {
            return false;
        }
        path.push(name);
        if identify(&path).is_err() || (path.is_dir() && managed(&path)) {
            return false;
        }
    }
    inventory_item(root, &path).is_ok_and(|now| now == *item)
}

pub fn open_verified(root: &Path, item: &Item) -> io::Result<fs::File> {
    let stale = || io::Error::other("File unavailable or changed");
    let mut locks = Vec::new();
    let mut path = root.to_path_buf();
    for name in item.path.split('\\') {
        if blocked(name)
            || name.is_empty()
            || name.contains(['/', ':'])
            || name.ends_with([' ', '.'])
        {
            return Err(stale());
        }
        let dir = OpenOptions::new()
            .access_mode(0)
            .share_mode(3)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&path)?;
        if information(&dir)?.dwFileAttributes & 16 == 0 || managed(&path) {
            return Err(stale());
        }
        locks.push(dir);
        path.push(name);
    }
    if locks.is_empty() {
        return Err(stale());
    }
    let file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    if describe(&item.path, information(&file)?)? != *item {
        return Err(stale());
    }
    Ok(file)
}

#[cfg(test)]
pub fn scan(root: &Path) -> io::Result<Scan> {
    scan_filtered(root, &Settings::default())
}

pub fn scan_filtered(root: &Path, settings: &Settings) -> io::Result<Scan> {
    identify(root)?;
    let mut result = Scan::default();
    let mut dirs = vec![PathBuf::from(root)];
    let mut budget = MAX_ITEMS;
    'folders: while let Some(dir) = dirs.pop() {
        let relative = dir
            .strip_prefix(root)
            .ok()
            .and_then(Path::to_str)
            .ok_or_else(|| io::Error::other("Invalid intake folder"))?;
        let parent = relative.rsplit_once('\\').map_or("", |(folder, _)| folder);
        if identify(&dir).is_err() {
            result.gap(parent, "Folder metadata unavailable", true);
            continue;
        }
        match repository(&dir) {
            Ok(false) => {}
            Ok(true) => {
                result.gap(parent, "Managed repository", false);
                continue;
            }
            Err(_) => {
                result.gap(parent, "Cannot verify repository markers", true);
                continue;
            }
        }
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) if dir == root => return Err(err),
            Err(_) => {
                result.gap(parent, "Cannot list folder", true);
                continue;
            }
        };
        if !relative.is_empty() {
            result.folders.push(relative.into());
        }
        for entry in entries {
            if budget == 0 {
                result.incomplete = true;
                break 'folders;
            }
            budget -= 1;
            let Ok(entry) = entry else {
                result.gap(relative, "Unreadable directory entry", true);
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                result.gap(relative, "Unsupported entry name", true);
                continue;
            };
            if blocked(name) || name.ends_with([' ', '.']) {
                result.gap(relative, "Built-in exclusion", false);
                continue;
            }
            if settings.excludes(name) {
                result.gap(relative, "Custom exclusion", false);
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                result.gap(relative, "Entry metadata unavailable", true);
                continue;
            };
            if meta.file_attributes() & (UNSAFE_ATTRIBUTES | 6) != 0 {
                result.gap(relative, "Link, offline or protected entry", false);
                continue;
            }
            if meta.is_dir() {
                dirs.push(entry.path());
                continue;
            }
            let Ok(info) = identify(&entry.path()) else {
                result.gap(relative, "File metadata unavailable", true);
                continue;
            };
            if info.nNumberOfLinks > 1 {
                result.gap(relative, "Shared hard link", false);
                continue;
            }
            let file = if relative.is_empty() {
                name.to_owned()
            } else {
                format!(r"{relative}\{name}")
            };
            match describe(&file, info) {
                Ok(item) => result.items.push(item),
                Err(_) => result.gap(relative, "File identity changed", true),
            }
        }
    }
    result.items.sort();
    result.folders.sort();
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_keeps_empty_folders_without_naming_exclusions() {
        let dir = std::env::temp_dir().join(format!(
            "sd-folders-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let folders = ["Assets", r"Assets\Empty", r"Assets\Private", "Versions"];
        for folder in folders {
            fs::create_dir(dir.join(folder)).unwrap();
        }
        let skipped = dir.join(r"Assets\transfer.part");
        let eligible = dir.join(r"Assets\sample.md");
        fs::write(&skipped, "example").unwrap();
        fs::write(&eligible, "example").unwrap();
        let result = scan(&dir).unwrap();
        assert_eq!(result.folders, ["Assets", r"Assets\Empty", "Versions"]);
        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].path, r"Assets\sample.md");
        assert_eq!(result.excluded, 2);
        assert_eq!(result.errors, 0);
        assert_eq!(result.gaps.len(), 2);
        for gap in result.gaps {
            assert_eq!(gap.parent, "Assets");
            assert_eq!(gap.reason, "Built-in exclusion");
            assert!(!gap.error);
        }
        fs::remove_file(eligible).unwrap();
        fs::remove_file(skipped).unwrap();
        for folder in folders.into_iter().rev() {
            fs::remove_dir(dir.join(folder)).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn errors_and_exclusions_have_independent_counts() {
        let mut result = Scan::default();
        result.gap("", "Built-in exclusion", false);
        result.gap("Models", "File metadata unavailable", true);
        assert_eq!((result.errors, result.excluded), (1, 1));
        assert!(result.gaps[1].error);
        assert_eq!(result.gaps[1].parent, "Models");
        assert_eq!(result.gaps.len(), result.excluded + result.errors);
    }
    #[test]
    fn excluded_by_scope() {
        for s in [
            "passwords.txt",
            "data.vhdx",
            "DRAFT.PART",
            "private",
            ".git",
        ] {
            assert!(blocked(s), "{s}");
        }
        assert!(!blocked("fictional props.glb"));
    }

    #[test]
    fn edited_files_cannot_be_approved() {
        let dir = std::env::temp_dir().join(format!(
            "sd-fixture-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("synthetic.md");
        fs::write(&file, "sample").unwrap();
        let first = scan(&dir).unwrap();
        assert_eq!(first.items.len(), 1);
        assert!(current(&dir, &first.items[0]));
        assert!(open_verified(&dir, &first.items[0]).is_ok());
        let mut outside = first.items[0].clone();
        outside.path = r"..\synthetic.md".into();
        assert!(open_verified(&dir, &outside).is_err());
        fs::write(&file, "different sample").unwrap();
        assert!(!current(&dir, &first.items[0]));
        assert!(open_verified(&dir, &first.items[0]).is_err());
        fs::remove_file(&file).unwrap();
        fs::remove_dir(&dir).unwrap();
    }
}
