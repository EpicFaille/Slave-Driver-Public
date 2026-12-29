use crate::{
    intake::{self, Item, ROOT, Scan},
    ledger::{Ledger, Record},
    review::{self, Group},
    tray::{Action, Tray},
};
use eframe::egui::{self, *};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use crate::{
    decisions::Decisions,
    duplicates::Duplicates,
    graphite::*,
    native::Native,
    review::Mode,
    scope::Scope,
    settings::{Editor, Settings},
};
mod files;
#[cfg(test)]
mod tests;
mod workspace;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Page {
    Cleanup,
    Contents,
    Storage,
    Pending,
    Groups,
    Ledger,
    Settings,
}

pub struct Dashboard {
    cleanup: crate::cleanup::Cleanup,
    tray: Tray,
    logo: TextureHandle,
    db: Ledger,
    history: Vec<Record>,
    previous: Vec<Item>,
    stable: Vec<Item>,
    groups: Vec<Group>,
    skipped: usize,
    errors: usize,
    next: Instant,
    worker: Option<JoinHandle<std::io::Result<Scan>>>,
    paused: bool,
    settings: Settings,
    editor: Editor,
    settings_path: Option<PathBuf>,
    ignore_worker: bool,
    native: Native,
    grain: TextureHandle,
    scope: Scope,
    scoped: Vec<Item>,
    folders: Vec<String>,
    visible_folders: Vec<String>,
    visible: Vec<Item>,
    gaps: Vec<intake::Gap>,
    fresh: BTreeSet<Item>,
    space: Option<(u64, u64)>,
    last: Option<Instant>,
    partial: bool,
    mode: Mode,
    filter: usize,
    query: String,
    inventory_query: String,
    pending: usize,
    group_count: usize,
    sort: files::Order,
    anchor: Option<usize>,
    detail: bool,
    duplicates: Duplicates,
    decisions: Decisions,
    page: Page,
    selected: usize,
    checked: BTreeSet<usize>,
    category: String,
    training: bool,
    status: String,
    alert_count: usize,
    settled: bool,
    at_start: bool,
    demo: bool,
    capture: bool,
    check_window: bool,
}

impl Dashboard {
    pub fn new(ctx: &Context) -> Result<Self, Box<dyn std::error::Error + Send + Sync>> {
        let capture = std::env::args().any(|s| s == "--preview");
        let check_window = std::env::args().any(|s| s == "--check-window");
        let demo = cfg!(test) || capture || check_window || std::env::args().any(|s| s == "--demo");
        let settings_path = (!demo).then(|| crate::data_dir().join("monitor.txt"));
        let settings = settings_path
            .as_deref()
            .map(Settings::load)
            .transpose()?
            .unwrap_or_default();
        let db = if demo {
            Ledger::open(Path::new(":memory:"))?
        } else {
            let dir = crate::data_dir();
            std::fs::create_dir_all(&dir)?;
            Ledger::open(&dir.join("decisions.sqlite"))?
        };
        let history = db.history()?;
        let mode = db.grouping();
        let icon = crate::tray::icon(128);
        let logo = ctx.load_texture(
            "Triskele",
            ColorImage::from_rgba_unmultiplied([128, 128], &icon.rgba),
            TextureOptions::LINEAR,
        );
        ctx.style_mut(|s| {
            s.visuals = Visuals::dark();
            s.visuals.override_text_color = Some(WHITE);
            s.visuals.panel_fill = BG;
            s.visuals.extreme_bg_color = DEEP;
            s.visuals.widgets.inactive.weak_bg_fill = PLATE;
            s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(50, 62, 71);
            s.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0f32, CYAN);
            s.visuals.selection.bg_fill = Color32::from_rgb(37, 87, 114);
            s.spacing.icon_width = 18.;
            s.spacing.icon_width_inner = 14.;
            s.spacing.item_spacing = vec2(8., 7.);
            s.spacing.button_padding = vec2(14., 8.);
            s.text_styles
                .insert(TextStyle::Body, FontId::proportional(15.));
            s.text_styles
                .insert(TextStyle::Button, FontId::proportional(15.));
        });
        Ok(Self {
            cleanup: crate::cleanup::Cleanup::new(demo),
            tray: Tray::start(ctx.clone()),
            logo,
            db,
            history,
            previous: vec![],
            stable: vec![],
            groups: vec![],
            skipped: 0,
            errors: 0,
            next: Instant::now(),
            worker: None,
            paused: false,
            editor: Editor::new(&settings),
            settings,
            settings_path,
            ignore_worker: false,
            native: Native::default(),
            grain: grain(ctx),
            scope: Scope::default(),
            scoped: vec![],
            folders: vec![],
            visible_folders: vec![],
            visible: vec![],
            gaps: vec![],
            fresh: BTreeSet::new(),
            space: None,
            last: None,
            partial: false,
            mode,
            filter: 0,
            query: String::new(),
            inventory_query: String::new(),
            pending: 0,
            group_count: 0,
            sort: Default::default(),
            anchor: None,
            detail: false,
            duplicates: Duplicates::default(),
            decisions: Decisions::default(),
            page: Page::Groups,
            selected: 0,
            checked: BTreeSet::new(),
            category: String::new(),
            training: false,
            status: "Waiting for first inventory".into(),
            alert_count: 0,
            settled: false,
            at_start: true,
            demo,
            capture,
            check_window,
        })
    }

    fn select(&mut self, index: usize) {
        self.anchor = None;
        self.selected = index;
        self.training = false;
        self.checked.clear();
        self.category.clear();
        if let Some(group) = self.groups.get(index) {
            self.checked.extend(0..group.items.len());
            self.category.clone_from(&group.category);
        }
    }

    fn refresh(&mut self) {
        let permitted: Vec<_> = self
            .history
            .iter()
            .filter(|row| !self.settings.excludes(&row.item.path))
            .cloned()
            .collect();
        self.scoped = self
            .stable
            .iter()
            .filter(|i| self.scope.includes(i))
            .cloned()
            .collect();
        self.visible = self
            .previous
            .iter()
            .filter(|i| self.scope.includes(i))
            .cloned()
            .collect();
        self.visible_folders = self.scope.folders(&self.folders);
        let mut next = review::organize(&self.scoped, &permitted, self.mode);
        self.pending = next.iter().map(|g| g.items.len()).sum();
        self.group_count = next.len();
        if self.page == Page::Pending {
            next = review::organize(&self.scoped, &permitted, Mode::Individual);
        }
        let search = self.query.trim().to_lowercase();
        next.retain(|g| {
            let ok = match self.filter {
                1 => !g.category.is_empty(),
                2 => g.category.is_empty() && !g.conflict,
                3 => g.conflict,
                4 => g.items.iter().any(|i| self.fresh.contains(i)),
                _ => true,
            };
            ok && (search.is_empty()
                || g.kind.to_lowercase().contains(&search)
                || g.category.to_lowercase().contains(&search)
                || g.items
                    .iter()
                    .any(|i| i.path.to_lowercase().contains(&search)))
        });
        self.anchor = None;
        if let Some(old) = self.groups.get(self.selected)
            && let Some((index, new)) = next.iter().enumerate().find(|(_, g)| {
                g.folder == old.folder
                    && g.kind == old.kind
                    && g.category == old.category
                    && g.reason == old.reason
                    && g.related == old.related
                    && g.conflict == old.conflict
            })
        {
            self.checked = review::retained(old, &self.checked, new);
            self.selected = index;
            self.groups = next;
            return;
        }
        let had_selection = !self.groups.is_empty();
        self.groups = next;
        self.select(0);
        if had_selection {
            self.checked.clear();
        }
    }

    fn reset_view(&mut self) {
        self.filter = 0;
        self.query.clear();
        self.inventory_query.clear();
        self.groups.clear();
        self.duplicates.clear();
        self.refresh();
    }
    fn switch(&mut self, page: Page) {
        if self.page != page {
            self.page = page;
            self.reset_view();
        }
    }
    fn toggle(&mut self) {
        if self.paused {
            let Ok(history) = self.db.history() else {
                self.status = "Unable to reload ledger. Scanning paused.".into();
                return;
            };
            self.history = history;
            self.refresh();
        }
        self.paused = !self.paused;
        self.anchor = None;
        self.duplicates.clear();
        self.ignore_worker = self.worker.is_some();
        self.settled = false;
        self.next = Instant::now();
        self.status = if self.paused {
            "Scanning paused"
        } else {
            "Resuming intake"
        }
        .into();
    }

    fn finish_scan(&mut self, scan: Scan) {
        if self.demo && std::env::args().any(|s| s == "--check-window") {
            println!(
                "Fixture scan completed at {:?}",
                std::time::SystemTime::now()
            );
        }
        self.skipped = scan.excluded;
        self.errors = scan.errors;
        let stable = review::ready(&self.previous, &scan.items);
        self.settled = stable == scan.items && !scan.incomplete && scan.errors == 0;
        let fresh = stable
            .iter()
            .filter(|i| self.stable.binary_search(i).is_err())
            .count();
        self.last = Some(Instant::now());
        self.partial = scan.incomplete;
        self.space = if self.demo {
            Some((398 * (1u64 << 30), 1024 * (1u64 << 30)))
        } else {
            crate::scope::drive_space()
        };
        let mut changed = scan.items != self.previous || scan.folders != self.folders;
        self.folders = scan.folders;
        if !self.partial
            && self.errors == 0
            && !self.scope.folder.is_empty()
            && self.folders.binary_search(&self.scope.folder).is_err()
        {
            changed = true;
            self.scope = Scope::default();
            self.duplicates.clear();
            self.groups.clear();
            self.query.clear();
            self.filter = 0;
        }
        self.gaps = scan.gaps;
        if !self.at_start {
            self.fresh.retain(|i| stable.binary_search(i).is_ok());
            self.fresh.extend(
                stable
                    .iter()
                    .filter(|i| self.stable.binary_search(i).is_err())
                    .cloned(),
            );
        }
        self.previous = scan.items;
        if !self.settled {
            self.duplicates.clear();
        }
        if changed || stable != self.stable {
            self.duplicates.clear();
            self.anchor = None;
            self.stable = stable;
            self.refresh();
            if !self.at_start {
                self.alert_count += fresh
            }
        }
        if self.settled {
            self.at_start = false
        }
        if review::notify(self.alert_count, self.settled, self.settings.threshold) {
            self.tray.alert(self.alert_count);
            self.alert_count = 0;
        }
        self.status = if scan.incomplete {
            "Scan limit reached · partial result"
        } else if self.errors > 0 {
            "Some entries could not be checked"
        } else if self.settled {
            "Intake checked"
        } else {
            "Waiting for transfers to settle"
        }
        .into();
        self.next = Instant::now()
            + Duration::from_secs(if self.settled {
                self.settings.interval
            } else {
                2
            });
    }

    fn tick(&mut self, ctx: &Context) {
        self.duplicates.tick();
        self.cleanup.tick(self.paused);
        while let Ok(action) = self.tray.actions.try_recv() {
            match action {
                Action::Open => {
                    ctx.send_viewport_cmd(ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                }
                Action::Toggle => self.toggle(),
                Action::Exit => ctx.send_viewport_cmd(ViewportCommand::Close),
            }
        }
        if self.worker.as_ref().is_some_and(|w| w.is_finished()) {
            let result = self.worker.take().unwrap().join();
            let ignore = std::mem::take(&mut self.ignore_worker);
            if !self.paused && !ignore {
                match result {
                    Ok(Ok(scan)) => self.finish_scan(scan),
                    _ => {
                        self.anchor = None;
                        self.duplicates.clear();
                        self.previous.clear();
                        self.errors = 0;
                        self.skipped = 0;
                        self.partial = false;
                        self.stable.clear();
                        self.last = None;
                        self.space = None;
                        self.folders.clear();
                        self.gaps.clear();
                        self.fresh.clear();
                        self.reset_view();
                        self.status = "Intake unavailable · retrying".into();
                        self.settled = false;
                        self.next = Instant::now() + Duration::from_secs(15);
                    }
                }
            }
        }
        if !self.paused && self.worker.is_none() && Instant::now() >= self.next {
            let demo = self.demo;
            let settings = self.settings.clone();
            self.worker = Some(std::thread::spawn(move || {
                if demo {
                    let mut scan = crate::demo::fixture();
                    crate::demo::filter(&mut scan, &settings);
                    Ok(scan)
                } else {
                    intake::scan_filtered(crate::intake_root(), &settings)
                }
            }));
        }
        ctx.request_repaint_after(if self.worker.is_some() {
            Duration::from_millis(150)
        } else {
            Duration::from_secs(1)
        });
    }

    fn record(&mut self) {
        let Some(group) = self.groups.get(self.selected) else {
            return;
        };
        let items: Vec<_> = self
            .checked
            .iter()
            .filter_map(|&i| group.items.get(i).cloned())
            .collect();
        if self.paused
            || !self.settled
            || items.iter().any(|i| self.settings.excludes(&i.path))
            || items.is_empty()
            || (!self.demo
                && !items
                    .iter()
                    .all(|i| intake::current(crate::intake_root(), i)))
        {
            self.status = "Selection changed · scan again".into();
            self.next = Instant::now();
            return;
        }
        let suggestions =
            vec![(!group.category.is_empty()).then(|| group.category.clone()); items.len()];
        match self
            .db
            .approve_review(&items, &self.category, self.training, &suggestions)
        {
            Ok(()) => match self.db.history() {
                Ok(rows) => {
                    self.decisions = Decisions::default();
                    self.anchor = None;
                    self.history = rows;
                    self.groups.clear();
                    self.refresh();
                    self.status = format!("Recorded {} decisions · files unchanged", items.len());
                }
                Err(_) => self.status = "Saved · reopen to reload the ledger".into(),
            },
            Err(_) => self.status = "Could not save · check label and selection".into(),
        }
    }
}

impl Drop for Dashboard {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
impl Dashboard {
    fn ledger(&mut self, ui: &mut Ui) {
        self.decisions.count_training(&self.history, &self.settings);
        if self
            .decisions
            .show(ui, &mut self.db, &self.history, self.paused)
        {
            match self.db.history() {
                Ok(rows) => {
                    self.history = rows;
                    self.refresh();
                }
                Err(_) => {
                    self.paused = true;
                    self.status = "Ledger changed. Reopen to reload.".into();
                }
            }
        }
    }

    fn apply_settings(&mut self, settings: Settings) {
        self.settings = settings;
        self.ignore_worker = self.worker.is_some();
        self.previous.clear();
        self.stable.clear();
        self.duplicates.clear();
        self.last = None;
        self.fresh.clear();
        self.folders.clear();
        self.gaps.clear();
        self.reset_view();
        self.alert_count = 0;
        self.settled = false;
        self.at_start = true;
        self.next = Instant::now();
    }

    fn controls(&mut self, ui: &mut Ui) {
        ScrollArea::vertical().show(ui, |ui| {
            if let Some(settings) =
                self.editor
                    .show(ui, &self.settings, self.settings_path.as_deref())
            {
                self.apply_settings(settings)
            }
            ui.separator();
            for (key, value) in [
                (
                    "Scope",
                    if self.demo {
                        "Demo   /   sample files only"
                    } else {
                        r"%USERPROFILE%\Slave Driver\Intake   /   read-only"
                    },
                ),
                ("Classifier", review::ENGINE),
                ("Learning", "Explicit examples only"),
                (
                    "System tray",
                    if self.tray.active() {
                        "Ready"
                    } else {
                        "Unavailable"
                    },
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [168., 24.],
                        Label::new(text(key, 14., MUTED)).halign(Align::Min),
                    );
                    ui.label(text(value, 15., WHITE));
                });
            }
            ui.separator();
            ui.label(text(
                format!(
                    "{} excluded entries    /    {} unreadable entries",
                    self.skipped, self.errors
                ),
                14.,
                AMBER,
            ));
        });
    }
}
