use crate::{
    identity,
    intake::{self, Item},
};
use eframe::egui::{Color32, Frame, ProgressBar, RichText, ScrollArea, Ui};
use sha2::{Digest, Sha256};
use std::{
    io::{self, Read},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::Duration,
};

#[derive(Default)]
struct Progress {
    cancel: AtomicBool,
    done: AtomicUsize,
}

#[derive(Default)]
struct Report {
    sets: Vec<Vec<Item>>,
    skipped: usize,
}

fn fingerprint(mut reader: impl Read, expected: u64, progress: &Progress) -> io::Result<[u8; 32]> {
    let mut sha = Sha256::new();
    let mut buffer = vec![0u8; 128 * 1024];
    let mut count = 0u64;
    loop {
        if progress.cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > expected {
            return Err(io::Error::other("Size changed"));
        }
        sha.update(&buffer[..n]);
    }
    if count != expected {
        return Err(io::Error::other("Short read"));
    }
    Ok(sha.finalize().into())
}

fn verified_digest(root: &Path, item: &Item, progress: &Progress) -> io::Result<[u8; 32]> {
    let file = intake::open_verified(root, item)?;
    let result = fingerprint(&file, item.bytes, progress)?;
    if !intake::current(root, item) {
        return Err(io::Error::other("Stale version"));
    }
    Ok(result)
}

fn compare(items: &[Item], progress: &Progress, root: Option<&Path>) -> Report {
    let mut files = Vec::with_capacity(items.len());
    let mut skipped = 0;
    for item in items {
        if progress.cancel.load(Ordering::Relaxed) {
            return Report::default();
        }
        let hash = match root {
            Some(path) => verified_digest(path, item, progress).ok(),
            None => Some(crate::demo::digest(item)),
        };
        if hash.is_none() {
            skipped += 1;
        }
        files.push((item.bytes, hash));
        progress.done.fetch_add(1, Ordering::Relaxed);
    }
    let sets = identity::matches(&files)
        .into_iter()
        .map(|set| set.into_iter().map(|i| items[i].clone()).collect())
        .collect();
    Report { sets, skipped }
}

#[derive(Default)]
pub struct Duplicates {
    worker: Option<JoinHandle<Report>>,
    progress: Arc<Progress>,
    report: Option<Report>,
    total: usize,
    failed: bool,
}

impl Duplicates {
    pub fn clear(&mut self) {
        self.progress.cancel.store(true, Ordering::Relaxed);
        self.report = None;
        self.failed = false;
    }
    pub fn tick(&mut self) {
        if self.worker.as_ref().is_some_and(|w| w.is_finished()) {
            let outcome = self.worker.take().unwrap().join();
            if !self.progress.cancel.load(Ordering::Relaxed) {
                self.failed = outcome.is_err();
                self.report = outcome.ok();
            }
        }
    }

    fn start(&mut self, items: Vec<Item>, demo: bool) {
        self.total = items.len();
        self.report = None;
        self.failed = false;
        self.progress = Arc::default();
        let progress = self.progress.clone();
        let result = std::thread::Builder::new()
            .name("Content comparison".into())
            .spawn(move || {
                let root = (!demo).then(crate::intake_root);
                compare(&items, &progress, root)
            });
        self.failed = result.is_err();
        self.worker = result.ok();
    }

    pub fn show(&mut self, ui: &mut Ui, stable: &[Item], ready: bool, demo: bool) {
        let accent = crate::graphite::CYAN;
        let warning = Color32::from_rgb(255, 193, 116);
        let candidates = identity::candidates(&stable.iter().map(|i| i.bytes).collect::<Vec<_>>());
        let bytes: u64 = candidates.iter().map(|&i| stable[i].bytes).sum();
        ui.label(
            RichText::new(format!(
                "{} files share a size   /   {:.2} MiB to compare",
                candidates.len(),
                bytes as f64 / 1_048_576.
            ))
            .size(18.)
            .strong(),
        );
        ui.label(if demo {
            "Sample matches use simulated content. No disk files are read."
        } else {
            "Compare reads these files locally and checks SHA-256. Nothing is moved or deleted."
        });
        if self.worker.is_some() {
            let done = self.progress.done.load(Ordering::Relaxed);
            ui.add(
                ProgressBar::new(done as f32 / self.total.max(1) as f32)
                    .text(format!("{done} / {}", self.total)),
            );
            if ui.button("Cancel comparison").clicked() {
                self.clear()
            }
            ui.ctx().request_repaint_after(Duration::from_millis(120));
        } else if ui
            .add_enabled(
                ready && !candidates.is_empty(),
                eframe::egui::Button::new("Compare contents"),
            )
            .clicked()
        {
            self.start(
                candidates.iter().map(|&i| stable[i].clone()).collect(),
                demo,
            )
        }
        ui.separator();
        if self.failed {
            ui.colored_label(
                warning,
                "Comparison failed. Check the intake and try again.",
            );
        }
        let Some(report) = self.report.as_ref() else {
            return;
        };
        ui.colored_label(
            accent,
            format!(
                "Matching sets   {}       /       Unreadable or changed   {}",
                report.sets.len(),
                report.skipped
            ),
        );
        ui.colored_label(warning,"Copies can serve different projects. Dependency hints are incomplete. Review each copy before removing it.");
        ScrollArea::vertical().show(ui, |ui| {
            for (n, set) in report.sets.iter().enumerate() {
                Frame::new()
                    .fill(Color32::from_rgb(34, 39, 46))
                    .inner_margin(14)
                    .corner_radius(10)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!(
                                "Set {}    /    {} copies    /    {} bytes each",
                                n + 1,
                                set.len(),
                                set[0].bytes
                            ))
                            .strong(),
                        );
                        for item in set {
                            ui.label(&item.path);
                            if identity::dependency_hint(&item.path) {
                                ui.colored_label(warning, "Possible dependency");
                            }
                        }
                    });
            }
        });
    }
}

impl Drop for Duplicates {
    fn drop(&mut self) {
        self.clear();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn demo_compares_different_names_and_preserves_dependency_hint() {
        let batch = crate::demo::fixture();
        let report = compare(&batch.items, &Progress::default(), None);
        assert_eq!(report.sets.len(), 1);
        assert_eq!(report.sets[0].len(), 2);
        assert_ne!(report.sets[0][0].name(), report.sets[0][1].name());
        assert!(
            report.sets[0]
                .iter()
                .any(|i| identity::dependency_hint(&i.path))
        );
    }

    #[test]
    fn short_read_and_cancellation_cannot_match() {
        let p = Progress::default();
        assert!(fingerprint(&b"abc"[..], 4, &p).is_err());
        assert!(fingerprint(&b"abc"[..], 2, &p).is_err());
        p.cancel.store(true, Ordering::Relaxed);
        assert!(fingerprint(&b"abc"[..], 3, &p).is_err());
    }
    #[test]
    fn renamed_copies_match_and_stale_files_are_skipped() {
        let root = std::env::temp_dir().join(format!(
            "sd-dupe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let files = ["one.dat", "two.jpg", "three.dll", "four.dat"];
        for (name, value) in files.iter().zip(["xyz", "xyz", "abc", "xyz"]) {
            std::fs::write(root.join(name), value).unwrap();
        }
        let items = intake::scan(&root).unwrap().items;
        std::fs::write(root.join("four.dat"), "changed").unwrap();
        let report = compare(&items, &Progress::default(), Some(&root));
        assert_eq!(report.skipped, 1);
        assert_eq!(report.sets.len(), 1);
        assert_eq!(
            report.sets[0].iter().map(Item::name).collect::<Vec<_>>(),
            ["one.dat", "two.jpg"]
        );
        for name in files {
            std::fs::remove_file(root.join(name)).unwrap()
        }
        std::fs::remove_dir(root).unwrap();
    }
}
