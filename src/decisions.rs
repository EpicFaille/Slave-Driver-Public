use crate::{
    ledger::{Ledger, Record, ReviewStats},
    settings::Settings,
};
use eframe::egui::{self, Color32, Frame, Label, RichText, ScrollArea, TextEdit, Ui};

const CYAN: Color32 = crate::graphite::CYAN;
const MUTED: Color32 = Color32::from_rgb(164, 177, 191);
const AMBER: Color32 = Color32::from_rgb(255, 193, 116);

#[derive(Default)]
pub struct Decisions {
    filter: String,
    revoked: Option<Vec<Record>>,
    last_seen_revision: Option<i64>,
    stats: Option<ReviewStats>,
    eligible: usize,
    editor: Option<Editor>,
    notice: String,
}

struct Editor {
    timeline: Vec<Record>,
    label: String,
    train: bool,
}

enum Change {
    Back,
    Correct,
    Revoke,
    Restore(usize),
}

fn scope(record: &Record) -> &'static str {
    if record.revoked() {
        "Revoked"
    } else if record.trained {
        "Training enabled"
    } else {
        "File only"
    }
}

fn plate() -> Frame {
    Frame::new()
        .fill(Color32::from_rgb(34, 39, 46))
        .inner_margin(10)
        .corner_radius(9)
}

impl Decisions {
    pub fn count_training(&mut self, history: &[Record], settings: &Settings) {
        self.eligible = history
            .iter()
            .filter(|row| {
                cfg!(feature = "classifier") && row.trained && !settings.excludes(&row.item.path)
            })
            .count();
    }

    fn summary(&self, ui: &mut Ui) {
        let Some(stats) = self.stats else {
            ui.colored_label(AMBER, "Review totals unavailable.");
            return;
        };
        let rate = stats.acceptance().map_or_else(
            || "No suggestions reviewed".into(),
            |value| format!("{value:.1}% acceptance"),
        );
        let counts = format!(
            "{} accepted   ·   {} overridden   ·   {} manual",
            stats.accepted, stats.overridden, stats.manual,
        );
        let note = format!(
            "{} training examples eligible now. Only recorded suggestions count. Confidence is unmeasured.",
            self.eligible,
        );
        plate().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(CYAN, format!("Lifetime across all folders   /   {rate}"));
                ui.label(counts);
            });
            ui.colored_label(MUTED, note);
        });
    }

    pub fn show(&mut self, ui: &mut Ui, db: &mut Ledger, history: &[Record], paused: bool) -> bool {
        let latest = history.first().map(|r| r.revision);
        if self.last_seen_revision != latest || self.stats.is_none() {
            self.stats = db.review_stats().ok();
        }
        if self.last_seen_revision != latest {
            self.last_seen_revision = latest;
            self.revoked = None;
        }
        if !self.notice.is_empty() {
            ui.colored_label(AMBER, &self.notice);
        }
        if let Some(editor) = &mut self.editor {
            let Some(action) = editor.show(ui, paused) else {
                return false;
            };
            let current = &editor.timeline[0];
            let result = match action {
                Change::Back => {
                    self.editor = None;
                    self.notice.clear();
                    return false;
                }
                Change::Correct => db.correct(current, &editor.label, editor.train),
                Change::Revoke => db.revoke(current),
                Change::Restore(index) => db.restore(current, &editor.timeline[index]),
            };
            if result.is_err() {
                self.notice = "Nothing saved. Check the category or reopen this record.".into();
                return false;
            }
            self.notice = "Updated this file version. Original files stay in place.".into();
            self.editor = None;
            self.revoked = None;
            self.stats = None;
            return true;
        }

        self.summary(ui);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(self.revoked.is_none(), "Current")
                .clicked()
            {
                self.revoked = None;
                self.notice.clear();
            }
            if ui
                .selectable_label(self.revoked.is_some(), "Revoked")
                .clicked()
            {
                match db.revoked() {
                    Ok(rows) => {
                        self.revoked = Some(rows);
                        self.notice.clear();
                    }
                    Err(_) => self.notice = "Could not read revoked labels.".into(),
                }
            }
            if paused {
                ui.colored_label(AMBER, "Resume to edit");
            }
        });
        ui.add(
            TextEdit::singleline(&mut self.filter)
                .hint_text("Find a filename, folder or category")
                .desired_width(f32::INFINITY)
                .margin(egui::Margin::same(9)),
        );
        let filter = self.filter.trim().to_lowercase();
        let records = self.revoked.as_deref().unwrap_or(history);
        let results: Vec<_> = records
            .iter()
            .filter(|r| {
                filter.is_empty()
                    || r.item.path.to_lowercase().contains(&filter)
                    || r.label.to_lowercase().contains(&filter)
            })
            .collect();
        if results.is_empty() {
            ui.colored_label(MUTED, "No matching decisions.");
        }
        let mut chosen = None;
        ScrollArea::vertical()
            .id_salt(("label-results", self.revoked.is_some()))
            .show_rows(ui, 74., results.len(), |ui, range| {
                for i in range {
                    let row = results[i];
                    if ui.push_id(row.revision, |ui| review_card(ui, row)).inner {
                        chosen = Some(row);
                    }
                }
            });

        if let Some(row) = chosen {
            match db.timeline(&row.item) {
                Ok(rows) if rows.first().is_some_and(|r| r.revision == row.revision) => {
                    self.editor = Some(Editor {
                        timeline: rows,
                        label: row.label.clone(),
                        train: false,
                    });
                    self.notice.clear();
                }
                _ => self.notice = "This entry changed. Refresh the list.".into(),
            }
        }
        false
    }
}

fn review_card(ui: &mut Ui, row: &Record) -> bool {
    let mut open = false;
    plate().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            open = ui.button("Review").clicked();
            let line = format!("{}  /  {}  /  {}", scope(row), row.time, row.label);
            ui.add(Label::new(RichText::new(line).color(CYAN)).truncate())
                .on_hover_text(&row.label);
        });
        ui.add(Label::new(&row.item.path).truncate())
            .on_hover_text(&row.item.path);
    });
    open
}

impl Editor {
    fn show(&mut self, ui: &mut Ui, paused: bool) -> Option<Change> {
        let current = &self.timeline[0];
        let mut change = None;
        ScrollArea::vertical()
            .id_salt("review-revision")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.button("Back").clicked() {
                        change = Some(Change::Back);
                    }
                    ui.colored_label(CYAN, "This file version only");
                });
                ui.label(&current.item.path);
                ui.colored_label(
                    MUTED,
                    format!("{} bytes  /  {}", current.item.bytes, current.item.version),
                );
                plate().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(format!("{}  /  {}", scope(current), current.label));
                    ui.add_enabled_ui(!paused, |ui| {
                        ui.add(
                            TextEdit::singleline(&mut self.label)
                                .char_limit(64)
                                .desired_width(f32::INFINITY)
                                .hint_text("Correct the category"),
                        );
                        ui.add_enabled_ui(cfg!(feature = "classifier"), |ui| {
                            ui.checkbox(&mut self.train, "Use the new label for training");
                        });
                        if current.trained && !self.train {
                            ui.colored_label(
                                AMBER,
                                "Saving removes this example from future suggestions.",
                            );
                        }
                        let changed = current.revoked()
                            || current.label != self.label.trim()
                            || current.trained != self.train;
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .add_enabled(
                                    changed && !self.label.trim().is_empty(),
                                    egui::Button::new("Save label"),
                                )
                                .clicked()
                            {
                                change = Some(Change::Correct);
                            }
                            if !current.revoked()
                                && ui.button("Revoke label and training").clicked()
                            {
                                change = Some(Change::Revoke);
                            }
                        });
                    });
                });
                ui.label(RichText::new("Revision history").strong());
                for (index, row) in self.timeline.iter().enumerate() {
                    ui.label(format!("{}  /  {}  /  {}", row.time, row.action, row.label));
                    if !row.revoked() && index > 0 {
                        let button = if row.trained {
                            "Restore label and training"
                        } else {
                            "Restore label only"
                        };
                        if ui
                            .add_enabled(
                                !paused && (!row.trained || cfg!(feature = "classifier")),
                                egui::Button::new(button),
                            )
                            .clicked()
                        {
                            change = Some(Change::Restore(index));
                        }
                    }
                }
            });
        change
    }
}
