mod inventory;
mod recycle;
mod schedule;
mod store;
use crate::graphite::{BG, button, plate, text};
use schedule::Plan;

use crate::graphite::{AMBER, CYAN, MUTED, bytes};
use eframe::egui::{self, Ui};
use inventory::{Batch, ROOT};
use std::{
    collections::BTreeSet,
    thread::JoinHandle,
    time::{Duration, Instant},
};
use store::{DAY, Entry, Report, Result};

pub fn install() -> Result<()> {
    let mut db = store::open()?;
    let current = store::check(&mut db, false)?;
    store::configure(&mut db, current.plan, schedule::register)?;
    daily()
}
pub fn daily() -> Result<()> {
    let report = store::check(&mut store::open()?, false)?;
    println!(
        "Last check {} | enabled {} | retention {} days | {} batches | {} ready",
        schedule::display(report.checked),
        report.plan.enabled,
        report.plan.days,
        report.entries.len(),
        report.ready()
    );
    Ok(())
}

enum Job {
    Daily,
    Inspect,
    Save(Plan),
    Recycle(Vec<Entry>),
}

fn run(job: Job) -> Result<Report> {
    let mut db = store::open()?;
    match job {
        Job::Daily => store::check(&mut db, false),
        Job::Inspect => store::check(&mut db, true),
        Job::Save(plan) => {
            store::configure(&mut db, plan, schedule::register)?;
            store::check(&mut db, false)
        }
        Job::Recycle(entries) => {
            let current = store::check(&mut db, true)?;
            for entry in entries {
                let name = &entry.batch.name;
                if !current.entries.contains(&entry) || !current.eligible(&entry) {
                    store::event(
                        &db,
                        &format!("Skipped changed or ineligible batch · {name}"),
                    )?;
                    continue;
                }
                store::event(&db, &format!("Approved for recycling · {name}"))?;
                let result = if recycle::send(crate::cleanup_root(), &entry.batch).is_ok() {
                    "Recycled"
                } else {
                    "Recycle unconfirmed. Check folder and bin"
                };
                store::event(&db, &format!("{result} · {name}"))?;
            }
            store::check(&mut db, true)
        }
    }
}

fn sample() -> Report {
    let now = schedule::now();
    let mut report = Report {
        checked: now,
        history: vec!["Sample check · 3 batches".into()],
        next_check: Plan::default().next(now, 0).unwrap_or_default(),
        now,
        ..Default::default()
    };
    for (label, age, hold) in [
        ("Viewer test", 18, ""),
        ("Build output", 5, ""),
        ("Shared library", 22, "Possible dependency"),
    ] {
        report.entries.push(Entry {
            since: now - age * DAY,
            batch: Batch {
                name: label.into(),
                files: 3,
                bytes: 82_944,
                fingerprint: "sample".into(),
                hold: hold.into(),
            },
        });
    }
    report
}

pub struct Cleanup {
    demo: bool,
    report: Report,
    draft: Plan,
    worker: Option<JoinHandle<Result<Report>>>,
    next: Instant,
    chosen: BTreeSet<String>,
    confirmation: Option<Vec<Entry>>,
    issue: bool,
}

impl Cleanup {
    pub fn new(demo: bool) -> Self {
        Self {
            demo,
            report: if demo { sample() } else { Report::default() },
            draft: Plan::default(),
            worker: None,
            next: Instant::now(),
            chosen: BTreeSet::new(),
            confirmation: None,
            issue: false,
        }
    }
    pub fn title(&self) -> String {
        if self.issue {
            return "Cleanup !".into();
        }
        let n = self.report.ready();
        if n == 0 {
            "Cleanup".into()
        } else {
            format!("Cleanup {n}")
        }
    }
    fn start(&mut self, job: Job) {
        if self.worker.is_some() {
            return;
        }
        self.chosen.clear();
        self.confirmation = None;

        if self.demo {
            match job {
                Job::Recycle(items) => {
                    self.report.entries.retain(|e| !items.contains(e));
                    self.report
                        .history
                        .insert(0, format!("Simulated recycling · {} batches", items.len()));
                }
                Job::Save(plan) => {
                    self.report.plan = plan;
                    self.report.next_check = plan.next(self.report.now, 0).unwrap_or_default();
                }
                _ => self.report.history.insert(0, "Simulated check".into()),
            }
        } else {
            self.worker = Some(std::thread::spawn(move || run(job)));
        }
    }

    pub fn tick(&mut self, paused: bool) {
        if paused {
            self.confirmation = None
        }
        if self.worker.as_ref().is_some_and(|w| w.is_finished()) {
            match self.worker.take().unwrap().join() {
                Ok(Ok(report)) => {
                    if self.report.plan != report.plan || self.report.checked == 0 {
                        self.draft = report.plan
                    }
                    let delay = if report.plan.enabled {
                        report.next_check.saturating_sub(report.now).clamp(1, 86400)
                    } else {
                        86400
                    };
                    self.next = Instant::now() + Duration::from_secs(delay as u64);
                    self.report = report;
                    self.issue = false;
                }
                _ => {
                    self.issue = true;
                    self.next = Instant::now() + Duration::from_secs(900);
                }
            }
        }
        if !self.demo
            && !paused
            && self.worker.is_none()
            && self.confirmation.is_none()
            && self.chosen.is_empty()
            && Instant::now() >= self.next
        {
            self.start(Job::Daily);
        }
    }
    fn selected(&self) -> Vec<Entry> {
        self.report
            .entries
            .iter()
            .filter(|e| self.report.eligible(e) && self.chosen.contains(&e.batch.name))
            .cloned()
            .collect()
    }
    fn settings(&mut self, ui: &mut Ui, busy: bool) {
        let changed = self.draft != self.report.plan;
        let suffix = |days| if days == 1 { " day" } else { " days" };
        let cadence_label = suffix(self.draft.interval);
        let hold_label = suffix(self.draft.days);
        plate(BG).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let enabled = self.draft.enabled;
                if button(
                    ui,
                    if enabled {
                        "Schedule on"
                    } else {
                        "Schedule off"
                    },
                    enabled,
                    121.,
                )
                .clicked()
                {
                    self.draft.enabled = !enabled
                }
                ui.label("Every");
                ui.add(
                    egui::DragValue::new(&mut self.draft.interval)
                        .range(1..=365)
                        .suffix(cadence_label),
                )
                .on_hover_text("Days between checks. Click to type or drag to adjust.");
                ui.label("at");
                ui.spacing_mut().item_spacing.x = 4.;
                ui.add(
                    egui::DragValue::new(&mut self.draft.hour)
                        .range(0..=23)
                        .custom_formatter(|n, _| format!("{n:02}")),
                )
                .on_hover_text("Local hour, 00 to 23");
                ui.label(":");
                ui.add(
                    egui::DragValue::new(&mut self.draft.minute)
                        .range(0..=59)
                        .custom_formatter(|n, _| format!("{n:02}")),
                )
                .on_hover_text("Minutes, 00 to 59");
                ui.label(text(" local", 14., MUTED));
                ui.separator();
                ui.label("Hold for ");
                ui.add(
                    egui::DragValue::new(&mut self.draft.days)
                        .range(1..=365)
                        .suffix(hold_label),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled_ui(changed && !busy, |ui| button(ui, "Apply", changed, 83.))
                        .inner
                        .clicked()
                    {
                        self.start(Job::Save(self.draft))
                    }
                    if ui
                        .add_enabled_ui(changed && !busy, |ui| button(ui, "Undo", false, 70.))
                        .inner
                        .clicked()
                    {
                        self.draft = self.report.plan;
                    }
                });
            });
            ui.horizontal(|ui| {
                let next = if !self.report.plan.enabled {
                    "Off".to_owned()
                } else if self.report.next_check == 0 {
                    "Pending".into()
                } else {
                    schedule::display(self.report.next_check)
                };
                ui.label(text(format!("Next check   {next}"), 15., CYAN));
                ui.separator();
                ui.label(text(
                    format!("Last check   {}", schedule::display(self.report.checked)),
                    14.,
                    MUTED,
                ));
            });
        });
    }
    pub fn show(&mut self, ui: &mut Ui, paused: bool) {
        let busy = self.worker.is_some();
        let ready = self.report.ready();
        ui.horizontal(|ui| {
            ui.heading("Cleanup");
            ui.colored_label(CYAN, format!("{ready} ready for review"));
            if busy {
                ui.spinner();
            }
            if ui
                .add_enabled_ui(!busy && !paused, |ui| button(ui, "Check now", false, 112.))
                .inner
                .clicked()
            {
                self.start(Job::Inspect)
            }
        });
        ui.colored_label(
            MUTED,
            if self.demo {
                "Sample batches only. Recycling is simulated."
            } else {
                ROOT
            },
        );
        if self.issue {
            ui.colored_label(
                AMBER,
                "Check or schedule update failed. Retry before reviewing.",
            );
        }
        if paused {
            ui.colored_label(
                AMBER,
                "Resume to review. The scheduled task has its own switch.",
            );
        }
        ui.add_enabled_ui(!busy, |ui| self.settings(ui, busy));
        ui.label(text(
            "Click a number to type or drag to adjust. Time uses the local 24-hour clock.",
            14.,
            MUTED,
        ));
        let enabled = !busy && !paused && !self.issue && self.draft == self.report.plan;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled_ui(enabled && ready > 0, |ui| {
                    button(ui, "Select eligible", false, 129.)
                })
                .inner
                .clicked()
            {
                self.chosen = self
                    .report
                    .entries
                    .iter()
                    .filter(|e| self.report.eligible(e))
                    .map(|e| e.batch.name.clone())
                    .collect();
            }
            if button(ui, "Clear", false, 84.).clicked() {
                self.chosen.clear()
            }
            if ui
                .add_enabled_ui(enabled && !self.chosen.is_empty(), |ui| {
                    button(
                        ui,
                        &format!("Review selected ({})", self.chosen.len()),
                        !self.chosen.is_empty(),
                        185.,
                    )
                })
                .inner
                .clicked()
            {
                self.confirmation = Some(self.selected())
            }
        });
        egui::ScrollArea::vertical()
            .id_salt("cleanup-list")
            .show(ui, |ui| {
                if self.report.entries.is_empty() && !busy {
                    ui.label("No held batches.");
                }
                for entry in &self.report.entries {
                    let batch = &entry.batch;
                    let eligible = self.report.eligible(entry);
                    let mut checked = self.chosen.contains(&batch.name);
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                eligible && enabled,
                                egui::Checkbox::new(&mut checked, &batch.name),
                            )
                            .changed()
                        {
                            if checked {
                                self.chosen.insert(batch.name.clone());
                            } else {
                                self.chosen.remove(&batch.name);
                            }
                        }
                        if !batch.hold.is_empty() {
                            ui.colored_label(AMBER, &batch.hold);
                        } else {
                            let age = self.report.now.saturating_sub(entry.since) / DAY;
                            ui.colored_label(
                                if eligible { CYAN } else { MUTED },
                                format!(
                                    "{} files   /   {}   /   {age} d held",
                                    batch.files,
                                    bytes(batch.bytes as u64)
                                ),
                            );
                        }
                    });
                }
                ui.separator();
                ui.label("Recent checks and decisions");
                for item in &self.report.history {
                    ui.colored_label(MUTED, item);
                }
            });
        if let Some(snapshot) = &self.confirmation {
            let mut cancel = false;
            let mut approve = false;
            let modal = egui::Modal::new(egui::Id::new("cleanup-confirm")).show(ui.ctx(), |ui| {
                ui.set_width(480.);
                ui.heading(if self.demo {
                    "Simulate recycling?"
                } else {
                    "Send these batches to the Recycle Bin?"
                });
                ui.label("Each folder goes to the bin with its cleanup record.");
                ui.label("Confirm that no project still needs these files.");
                egui::ScrollArea::vertical()
                    .max_height(155.)
                    .show(ui, |ui| {
                        for entry in snapshot {
                            ui.label(format!(
                                "{}   /   {} files",
                                entry.batch.name, entry.batch.files
                            ));
                        }
                    });
                ui.horizontal(|ui| {
                    cancel = button(ui, "Cancel", false, 96.).clicked();
                    approve = ui
                        .add_enabled_ui(enabled, |ui| {
                            button(
                                ui,
                                if self.demo {
                                    "Simulate recycling"
                                } else {
                                    "Approve and recycle"
                                },
                                true,
                                198.,
                            )
                        })
                        .inner
                        .clicked();
                });
            });
            if cancel || modal.should_close() {
                self.confirmation = None
            } else if approve && modal.is_top_modal {
                let approved = self.confirmation.take().unwrap();
                self.start(Job::Recycle(approved));
            }
        }
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests;
