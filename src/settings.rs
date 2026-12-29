use eframe::egui::{Button, Color32, Frame, RichText, ScrollArea, Slider, Stroke, TextEdit, Ui};
use std::{
    collections::BTreeSet,
    fs::{self, OpenOptions},
    io::{self, Error, ErrorKind, Write},
    ops::RangeInclusive,
    os::windows::fs::MetadataExt,
    path::Path,
};

const SECONDS: RangeInclusive<u64> = 2..=600;
const BATCH: RangeInclusive<usize> = 1..=500;
const MAX_BYTES: u64 = 64 * 1024;
const HEADER: &str = "Slave Driver monitoring v1";
const CYAN: Color32 = crate::graphite::CYAN;
const MUTED: Color32 = Color32::from_rgb(164, 177, 191);
const WARNING: Color32 = Color32::from_rgb(255, 193, 116);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub interval: u64,
    pub threshold: usize,
    exclusions: BTreeSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            interval: 8,
            threshold: 25,
            exclusions: BTreeSet::new(),
        }
    }
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(ErrorKind::InvalidData, message.into())
}

fn validate_filter(value: &str) -> bool {
    let name = value.strip_prefix("*.").unwrap_or(value);
    !name.is_empty()
        && !name.ends_with('.')
        && name.trim() == name
        && name.encode_utf16().count() <= 255
        && !name.contains(['/', '\\', '*', '?', '<', '>', ':', '"', '|'])
        && !name.chars().any(char::is_control)
        && !(value.starts_with("*.") && name.contains('.'))
}

impl Settings {
    pub fn excludes(&self, relative: &str) -> bool {
        if self.exclusions.is_empty() {
            return false;
        }
        relative.split(['/', '\\']).any(|part| {
            let name = part.to_lowercase();
            self.exclusions.contains(&name)
                || name
                    .rsplit_once('.')
                    .is_some_and(|(_, ext)| self.exclusions.contains(&format!("*.{ext}")))
        })
    }

    fn from_fields(interval: u64, threshold: usize, filters: &str) -> io::Result<Self> {
        if !SECONDS.contains(&interval) || !BATCH.contains(&threshold) {
            return Err(invalid("Choose 2 to 600 seconds and 1 to 500 files."));
        }
        let mut exclusions = BTreeSet::new();
        for (index, line) in filters.lines().enumerate() {
            let value = line.trim();
            if value.is_empty() {
                continue;
            }
            if !validate_filter(value) {
                return Err(invalid(format!(
                    "Line {} needs a single name or extension like *.png. Remove paths and other wildcards.",
                    index + 1
                )));
            }
            exclusions.insert(value.to_lowercase());
        }
        let result = Self {
            interval,
            threshold,
            exclusions,
        };
        if result.encode().len() as u64 > MAX_BYTES {
            return Err(invalid("Shorten the exclusion list to fit 64 KiB."));
        }
        Ok(result)
    }

    fn filters(&self) -> String {
        self.exclusions
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn encode(&self) -> String {
        format!(
            "{HEADER}\nseconds={}\nthreshold={}\nfilters={}\n{}\nend\n",
            self.interval,
            self.threshold,
            self.exclusions.len(),
            self.filters()
        )
    }

    fn decode(text: &str) -> io::Result<Self> {
        let damaged = || invalid("Incomplete or invalid monitoring settings.");
        let mut lines = text.lines();
        if lines.next() != Some(HEADER) {
            return Err(damaged());
        }
        let interval = lines
            .next()
            .and_then(|s| s.strip_prefix("seconds="))
            .and_then(|s| s.parse().ok())
            .ok_or_else(damaged)?;
        let threshold = lines
            .next()
            .and_then(|s| s.strip_prefix("threshold="))
            .and_then(|s| s.parse().ok())
            .ok_or_else(damaged)?;
        let count = lines
            .next()
            .and_then(|s| s.strip_prefix("filters="))
            .and_then(|s| s.parse::<usize>().ok())
            .ok_or_else(damaged)?;
        let body = lines.collect::<Vec<_>>();
        if body.last() != Some(&"end") {
            return Err(damaged());
        }
        let settings = Self::from_fields(interval, threshold, &body[..body.len() - 1].join("\n"))?;
        if count != settings.exclusions.len() {
            return Err(damaged());
        }
        Ok(settings)
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(err),
        };
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() > MAX_BYTES {
            return Err(invalid("Expected a small local settings file."));
        }
        Self::decode(&fs::read_to_string(path)?)
    }

    fn save(&self, path: &Path) -> io::Result<()> {
        let mut pending = path.as_os_str().to_owned();
        pending.push(format!(".{}.pending", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&pending)?;
        let result = file
            .write_all(self.encode().as_bytes())
            .and_then(|_| file.sync_all());
        drop(file);
        if let Err(error) = result.and_then(|_| fs::rename(&pending, path)) {
            let _ = fs::remove_file(&pending);
            return Err(error);
        }
        Ok(())
    }
}

pub struct Editor {
    interval: u64,
    threshold: usize,
    filters: String,
    status: Option<(Color32, String)>,
}

impl Editor {
    pub fn new(current: &Settings) -> Self {
        Self {
            interval: current.interval,
            threshold: current.threshold,
            filters: current.filters(),
            status: None,
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        current: &Settings,
        path: Option<&Path>,
    ) -> Option<Settings> {
        Frame::new()
            .fill(Color32::from_rgb(34, 39, 46))
            .stroke(Stroke::new(1.0f32, Color32::from_rgb(57, 65, 75)))
            .corner_radius(12)
            .inner_margin(15)
            .show(ui, |ui| self.controls(ui, current, path))
            .inner
    }

    fn controls(
        &mut self,
        ui: &mut Ui,
        current: &Settings,
        path: Option<&Path>,
    ) -> Option<Settings> {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("Intake monitoring").size(17.).strong());
        ui.spacing_mut().slider_width = (ui.available_width() * 0.3).clamp(100., 230.);
        let interval = ui.add(
            Slider::new(&mut self.interval, SECONDS)
                .logarithmic(true)
                .suffix(" s")
                .text("Scan interval when stable"),
        );
        let threshold = ui.add(
            Slider::new(&mut self.threshold, BATCH)
                .logarithmic(true)
                .suffix(" files")
                .text("Early notification"),
        );
        ui.colored_label(
            MUTED,
            "For smaller batches, alerts wait until the import settles.",
        );
        ui.separator();
        ui.label(RichText::new("Additional exclusions").strong());
        ui.colored_label(MUTED, "Enter one file or folder name per line, or an extension like *.png. Matches ignore case at every level. Built-in protections stay on.");
        let edited = ScrollArea::vertical()
            .id_salt("exclusion-list")
            .max_height(100.)
            .show(ui, |ui| {
                ui.add(
                    TextEdit::multiline(&mut self.filters)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text("Scratch\n*.bak"),
                )
                .changed()
            })
            .inner;
        if interval.changed() || threshold.changed() || edited {
            self.status = None;
        }
        let candidate = Settings::from_fields(self.interval, self.threshold, &self.filters);
        let changed = candidate.as_ref().is_ok_and(|value| value != current);
        let mut apply = false;
        ui.horizontal(|ui| {
            let title = if path.is_some() {
                "Save settings"
            } else {
                "Apply to demo"
            };
            let save = Button::new(RichText::new(title).color(CYAN).strong())
                .fill(Color32::from_rgb(24, 55, 60))
                .corner_radius(9);
            apply = ui.add_enabled(changed, save).clicked();
            if ui.button("Discard edits").clicked() {
                *self = Self::new(current);
            }
        });
        if let Some((color, message)) = &self.status {
            ui.colored_label(*color, message);
        }
        match candidate {
            Err(error) => {
                ui.colored_label(WARNING, error.to_string());
                None
            }
            Ok(settings) if apply => {
                if let Some(path) = path
                    && let Err(error) = settings.save(path)
                {
                    self.status = Some((WARNING, format!("Settings unchanged. {error}")));
                    return None;
                }
                *self = Self::new(&settings);
                let status = if path.is_some() {
                    "Settings saved."
                } else {
                    "Demo only. Changes reset on exit."
                };
                self.status = Some((CYAN, status.into()));
                Some(settings)
            }
            Ok(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_preserve_pilot_behavior() {
        let default = Settings::default();
        assert_eq!(default.interval, 8);
        assert_eq!(default.threshold, 25);
        assert!(!default.excludes(r"Sample\image.png"));
        assert_eq!(Settings::decode(&default.encode()).unwrap(), default);
    }

    #[test]
    fn matches_complete_components_and_final_extensions_only() {
        let cfg =
            Settings::from_fields(9, 3, " Archive \n*.TIF\nCafé\nplan.docx\narchive\n").unwrap();
        assert_eq!(cfg.exclusions.len(), 4);
        for path in [
            r"assets\Archive\file.glb",
            "images/shade.Tif",
            "cAFÉ/thing",
            "case/Plan.DoCx",
        ] {
            assert!(cfg.excludes(path), "{path}");
        }
        for path in [
            "archives/1",
            r"archive2025\project",
            "images/shade.tiff",
            "shade.tif.txt",
            "replan.docx",
        ] {
            assert!(!cfg.excludes(path), "{path}");
        }
        assert_eq!(
            Settings::decode(&cfg.encode().replace('\n', "\r\n")).unwrap(),
            cfg
        );
    }

    #[test]
    fn bad_inputs_cannot_expand_scope_or_break_polling() {
        for illegal in [
            "*",
            "*.tar.gz",
            "*.",
            "draft*",
            ".",
            "..",
            r"C:\Windows",
            "assets/src",
            "a?b",
            "a\0b",
            "bad:name",
        ] {
            assert!(Settings::from_fields(8, 25, illegal).is_err(), "{illegal}");
        }
        for (seconds, batch) in [(0, 10), (601, 10), (2, 0), (600, 501)] {
            assert!(Settings::from_fields(seconds, batch, "").is_err());
        }
        assert!(Settings::from_fields(2, 500, "").is_ok());
        assert!(Settings::from_fields(600, 1, "").is_ok());
    }

    #[test]
    fn truncated_lists_fail_closed() {
        let valid = Settings::from_fields(10, 15, "draft\n*.bak")
            .unwrap()
            .encode();
        for bad in [
            "".to_owned(),
            valid.replace("draft\n", ""),
            valid.replace("end\n", ""),
            valid.replace("seconds=10", "seconds=0"),
            format!("{valid}extra"),
        ] {
            assert!(Settings::decode(&bad).is_err());
        }
    }

    #[test]
    fn scanning_applies_custom_and_builtin_exclusions_together() {
        let dir = std::env::temp_dir().join(format!(
            "sd-filters-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("Scratch")).unwrap();
        let names = [
            r"Scratch\skip.md",
            "special.DAT",
            "visible.md",
            "private.key",
        ];
        for name in names {
            fs::write(dir.join(name), b"demo").unwrap();
        }
        let settings = Settings::from_fields(2, 3, "scratch\n*.dat").unwrap();
        let scan = crate::intake::scan_filtered(&dir, &settings).unwrap();
        assert_eq!(scan.items.len(), 1);
        assert_eq!(scan.items[0].name(), "visible.md");
        assert_eq!(scan.excluded, 3);
        assert_eq!(crate::intake::scan(&dir).unwrap().items.len(), 3);
        for name in names {
            fs::remove_file(dir.join(name)).unwrap();
        }
        fs::remove_dir(dir.join("Scratch")).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn persisted_settings_replace_atomically_and_reject_corrupt_input() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let folder =
            std::env::temp_dir().join(format!("sd-controls-{}-{nonce}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let path = folder.join("monitoring.txt");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        let first = Settings::from_fields(22, 16, "draft").unwrap();
        first.save(&path).unwrap();
        let next = Settings::from_fields(23, 3, "*.psd").unwrap();
        let blocked = folder.join(format!("monitoring.txt.{}.pending", std::process::id()));
        fs::write(&blocked, "preserve").unwrap();
        assert!(next.save(&path).is_err());
        assert_eq!(Settings::load(&path).unwrap(), first);
        assert_eq!(fs::read_to_string(&blocked).unwrap(), "preserve");
        fs::remove_file(&blocked).unwrap();
        next.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), next);
        fs::write(&path, "bad").unwrap();
        assert!(Settings::load(&path).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(folder).unwrap();
    }
}
