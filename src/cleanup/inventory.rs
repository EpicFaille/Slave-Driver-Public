use crate::{identity, intake};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, OpenOptions},
    io::{self, Error},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;

pub const ROOT: &str = r"%USERPROFILE%\Slave Driver\Cleanup";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Batch {
    pub name: String,
    pub fingerprint: String,
    pub files: i64,
    pub bytes: i64,
    pub hold: String,
}

fn valid_component(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '$', '~'])
        && !name.ends_with([' ', '.'])
        && !name.contains(['\\', '/', ':', '?', '*', '<', '>', '|', '"'])
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn valid_batch(name: &str) -> bool {
    let Some(prefix) = name.get(..10) else {
        return false;
    };
    valid_component(name)
        && name[10..].starts_with(" - ")
        && prefix.bytes().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

fn directory(path: &Path) -> io::Result<()> {
    if intake::identify(path)?.dwFileAttributes & 16 == 0 {
        return Err(Error::other("Expected an ordinary folder"));
    }
    Ok(())
}

pub(super) fn safe_root(root: &Path) -> io::Result<()> {
    for part in root.ancestors() {
        if part.parent().is_some() {
            directory(part)?;
        }
        for marker in [".git", ".hg", ".svn"] {
            if part.join(marker).try_exists()? {
                return Err(Error::other("Repository detected"));
            }
        }
    }
    Ok(())
}

fn children(path: &Path, limit: usize) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in fs::read_dir(path)? {
        if paths.len() == limit {
            return Err(Error::other("Inspection limit reached"));
        }
        paths.push(entry?.path());
    }
    paths.sort();
    Ok(paths)
}

fn name(path: &Path) -> io::Result<&str> {
    path.file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| Error::other("Unrecognized filename"))
}

fn inspect(root: &Path, folder: &str) -> io::Result<Batch> {
    if !valid_batch(folder) {
        return Err(Error::other("Expected a dated cleanup folder"));
    }
    let base = root.join(folder);
    directory(&base)?;
    let mut digest = Sha256::new();
    let mut stack = vec![base.clone()];
    let mut remaining = 10000;
    let (mut files, mut bytes, mut receipt) = (0, 0i64, false);
    while let Some(path) = stack.pop() {
        let relative = path.strip_prefix(root).map_err(Error::other)?;
        let key = relative
            .to_str()
            .ok_or_else(|| Error::other("Invalid path"))?;
        let leaf = name(&path)?;
        let lower = leaf.to_lowercase();
        if !valid_component(leaf)
            || intake::blocked(lower.strip_suffix(".tmp").unwrap_or(&lower))
            || identity::dependency_hint(key)
            || matches!(
                lower.as_str(),
                "objects" | "refs" | "packed-refs" | "head" | "backups" | "backup"
            )
            || [
                ".exe", ".lnk", ".sys", ".bak", ".vhdx", ".git", ".url", "-journal", "-shm", "-wal",
            ]
            .iter()
            .any(|s| lower.ends_with(s))
        {
            return Err(Error::other("Protected path or possible dependency"));
        }
        let info = intake::identify(&path)?;
        let size = ((info.nFileSizeHigh as u64) << 32) | info.nFileSizeLow as u64;
        digest.update((key.len() as u64).to_le_bytes());
        digest.update(key.as_bytes());
        for field in [
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
            info.dwFileAttributes,
            info.ftCreationTime.dwHighDateTime,
            info.ftCreationTime.dwLowDateTime,
            info.ftLastWriteTime.dwHighDateTime,
            info.ftLastWriteTime.dwLowDateTime,
            info.nFileSizeHigh,
            info.nFileSizeLow,
        ] {
            digest.update(field.to_le_bytes());
        }
        if info.dwFileAttributes & 16 != 0 {
            let entries = children(&path, remaining)?;
            remaining -= entries.len();
            stack.extend(entries);
        } else {
            if info.nNumberOfLinks != 1 || info.dwFileAttributes & 1 != 0 {
                return Err(Error::other("Shared or read-only file"));
            }
            OpenOptions::new()
                .read(true)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)?;
            if path.parent() == Some(&base)
                && matches!(lower.as_str(), "cleanup record.txt" | "cleanup record.md")
                && size > 0
            {
                receipt = true
            }
            bytes = bytes
                .checked_add(i64::try_from(size).map_err(Error::other)?)
                .ok_or_else(|| Error::other("Size limit"))?;
            files += 1;
        }
    }
    if !receipt || files < 2 {
        return Err(Error::other("Missing cleanup record or payload"));
    }
    Ok(Batch {
        name: folder.into(),
        files,
        bytes,
        fingerprint: format!("{:x}", digest.finalize()),
        hold: String::new(),
    })
}

pub fn scan(root: &Path) -> io::Result<Vec<Batch>> {
    safe_root(root)?;
    let mut results = vec![];
    for path in children(root, 1000)? {
        let folder = name(&path)?;
        let batch = inspect(root, folder).unwrap_or_else(|error| Batch {
            name: folder.into(),
            fingerprint: String::new(),
            files: 0,
            bytes: 0,
            hold: if error.raw_os_error().is_some() {
                "In use or inaccessible".into()
            } else {
                error.to_string()
            },
        });
        results.push(batch);
    }
    Ok(results)
}

pub fn unchanged(root: &Path, batch: &Batch) -> bool {
    batch.hold.is_empty()
        && safe_root(root).is_ok()
        && inspect(root, &batch.name).is_ok_and(|b| b == *batch)
}
