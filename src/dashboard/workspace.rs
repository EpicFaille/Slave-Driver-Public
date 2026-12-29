use super::*;

impl Dashboard {
    fn top(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.image((self.logo.id(), vec2(43., 43.)));
            ui.label(text("Slave Driver", 28., WHITE).strong());
            ui.label(text(
                if self.demo {
                    "DEMO   /   0.3.1"
                } else {
                    "LIVE   /   0.3.1"
                },
                13.,
                CYAN,
            ));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, "Settings", self.page == Page::Settings, 91.).clicked() {
                    self.switch(Page::Settings)
                }
                if button(
                    ui,
                    if self.paused { "Resume" } else { "Pause" },
                    self.paused,
                    86.,
                )
                .clicked()
                {
                    self.toggle()
                }
                if button(ui, "Ledger", self.page == Page::Ledger, 82.).clicked() {
                    self.switch(Page::Ledger)
                }
                if button(ui, &self.cleanup.title(), self.page == Page::Cleanup, 111.).clicked() {
                    self.switch(Page::Cleanup)
                }
            });
        });
        if self.page == Page::Cleanup {
            ui.horizontal(|ui| {
                if button(ui, "Back to intake", false, 136.).clicked() {
                    self.switch(Page::Groups)
                }
                ui.label(text("Cleanup batches", 16., MUTED));
            });
            return;
        }
        let before = self.scope.clone();
        ui.horizontal(|ui| {
            let width = ui.available_width() - 457.;
            let path = if self.scope.folder.is_empty() {
                ROOT.to_owned()
            } else {
                format!(r"{ROOT}\{}", self.scope.folder)
            };
            ui.spacing_mut().interact_size.y = 34.;
            ui.style_mut().visuals.widgets.inactive.weak_bg_fill = DEEP;
            ComboBox::from_id_salt("scope")
                .width(width)
                .truncate()
                .selected_text(text(&path, 19., WHITE))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.scope.folder, String::new(), ROOT);
                    for folder in &self.folders {
                        ui.selectable_value(&mut self.scope.folder, folder.clone(), folder);
                    }
                })
                .response
                .on_hover_text(path);
            if button(ui, "Up", false, 49.).clicked() {
                self.scope.up()
            }
            ui.checkbox(&mut self.scope.recursive, "Include subfolders");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled_ui(!self.paused, |ui| button(ui, "Scan now", false, 93.))
                    .inner
                    .clicked()
                {
                    self.next = Instant::now()
                }
                let label = if self.paused {
                    "Paused"
                } else if self.worker.is_some() {
                    "Scanning"
                } else if self.last.is_none() {
                    "Waiting"
                } else if self.partial || self.errors > 0 {
                    "Partial scan"
                } else if self.settled {
                    "Scan complete"
                } else {
                    "Settling"
                };
                ui.label(text(
                    label,
                    15.,
                    if self.settled && self.errors == 0 {
                        CYAN
                    } else {
                        AMBER
                    },
                ))
                .on_hover_text(&self.status);
            });
        });
        if before != self.scope {
            self.reset_view()
        }
        ui.horizontal(|ui| {
            if let Some((free, total)) = self.space {
                ui.label(text(
                    format!("Volume    {} free of {}", bytes(free), bytes(total)),
                    13.,
                    MUTED,
                ));
                ui.add(
                    ProgressBar::new(1. - free as f32 / total.max(1) as f32)
                        .desired_width(126.)
                        .desired_height(5.)
                        .fill(CYAN),
                );
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if let Some(t) = self.last {
                    ui.label(text(format!("{}s ago", t.elapsed().as_secs()), 13., MUTED));
                }
                ui.label(text(
                    if self.partial || self.errors > 0 {
                        "Partial totals   /   eligible entries only"
                    } else {
                        "Selected folder   /   eligible entries only"
                    },
                    13.,
                    MUTED,
                ));
            });
        });
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 3. * ui.spacing().item_spacing.x) / 4.;
            let storage = self.visible.iter().map(|i| i.bytes).sum();
            for (page, title, value, color, hint) in [
                (
                    Page::Contents,
                    "Contents",
                    format!(
                        "{} folders  /  {} files",
                        self.visible_folders.len(),
                        self.visible.len()
                    ),
                    WHITE,
                    "Browse folders and files, including unsettled transfers",
                ),
                (
                    Page::Storage,
                    "Storage",
                    bytes(storage),
                    WHITE,
                    "Break down logical file sizes and compare duplicates",
                ),
                (
                    Page::Pending,
                    "Needs review",
                    self.pending.to_string(),
                    AMBER,
                    "Review stable unlabeled files one at a time",
                ),
                (
                    Page::Groups,
                    "Groups",
                    self.group_count.to_string(),
                    WHITE,
                    "Review related files together",
                ),
            ] {
                if key(ui, title, Some((&value, color)), self.page == page, width)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.switch(page)
                }
            }
        });
    }

    fn footer(&mut self, ui: &mut Ui) {
        let gaps = self
            .gaps
            .iter()
            .filter(|g| self.scope.covers(&g.parent))
            .collect::<Vec<_>>();
        let errors = gaps.iter().filter(|g| g.error).count();
        ui.horizontal(|ui| {
            if ui
                .link(text(
                    format!("{} excluded    /    {} errors", gaps.len() - errors, errors),
                    14.,
                    if errors > 0 { AMBER } else { MUTED },
                ))
                .clicked()
            {
                self.detail = true
            }
            ui.label(text(
                format!(
                    "{} settling",
                    self.visible.len().saturating_sub(self.scoped.len())
                ),
                14.,
                MUTED,
            ));
            short(ui, &self.status, ui.available_width() - 156., 14., WHITE);
            ui.label(text("Files stay in place", 14., MUTED));
        });
        Window::new("Scan details")
            .open(&mut self.detail)
            .resizable(true)
            .default_width(455.)
            .show(ui.ctx(), |ui| {
                ui.label("Selected folder and current subfolder setting");
                if gaps.is_empty() {
                    ui.label("No exclusions or errors here.");
                }
                if self.partial {
                    ui.colored_label(AMBER, "Scan limit reached. Some entries are missing.");
                }
                ScrollArea::vertical().max_height(300.).show(ui, |ui| {
                    for g in gaps {
                        ui.label(format!(
                            "{}   /   {}",
                            if g.parent.is_empty() { ROOT } else { &g.parent },
                            g.reason
                        ));
                    }
                });
            });
    }

    fn filters(&mut self, ui: &mut Ui) {
        let prior = (self.mode, self.filter);
        let mut changed = false;
        ui.horizontal(|ui| {
            for (i, (title, width)) in [
                ("All", 50.),
                ("Suggested", 99.),
                ("Unknown", 89.),
                ("Conflicts", 83.),
                ("New", 59.),
            ]
            .into_iter()
            .enumerate()
            {
                let response = button(ui, title, self.filter == i, width);
                if response.clicked() {
                    self.filter = i;
                }
                if i == 4 {
                    response
                        .on_hover_text("Groups containing a new arrival since the initial scan");
                }
            }
            if self.page == Page::Groups {
                ComboBox::from_id_salt("group-mode")
                    .selected_text(self.mode.title())
                    .width(143.)
                    .show_ui(ui, |ui| {
                        for mode in Mode::CHOICES {
                            ui.selectable_value(&mut self.mode, mode, mode.title());
                        }
                    });
            }
            changed = ui
                .add_sized(
                    [ui.available_width(), 32.],
                    TextEdit::singleline(&mut self.query).hint_text("Find groups by name or file"),
                )
                .changed();
        });
        if prior.0 != self.mode && self.db.save_grouping(self.mode).is_err() {
            self.status = "Could not save grouping preference".into()
        }
        if changed || prior != (self.mode, self.filter) {
            self.groups.clear();
            self.refresh();
        }
    }

    fn queue(&mut self, ui: &mut Ui) {
        self.filters(ui);
        let h = ui.available_height();
        let w = ui.available_width();
        ui.horizontal_top(|ui| {
            let side = (w * 0.3).clamp(240., 380.);
            plate(DEEP).show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(side - 26.);
                    ui.set_height(h - 26.);
                    let mut selected = None;
                    ScrollArea::vertical().id_salt("queue").show_rows(
                        ui,
                        54.,
                        self.groups.len(),
                        |ui, range| {
                            for i in range {
                                let g = &self.groups[i];
                                let (r, response) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 54.),
                                    Sense::click(),
                                );
                                let active = self.selected == i;
                                let p = ui.painter_at(r);
                                p.rect_filled(
                                    r,
                                    5,
                                    if active {
                                        PLATE
                                    } else if response.hovered() {
                                        BG
                                    } else {
                                        DEEP
                                    },
                                );
                                if active {
                                    p.rect_filled(
                                        Rect::from_min_size(r.min, vec2(4., 54.)),
                                        2,
                                        CYAN,
                                    );
                                }
                                let left = r.left() + 13.;
                                let count = if self.page == Page::Groups {
                                    g.items.len().to_string()
                                } else {
                                    String::new()
                                };
                                let hint = if g.conflict {
                                    "Conflict".to_owned()
                                } else if !g.category.is_empty() {
                                    g.category.clone()
                                } else if g.related {
                                    let kinds = g
                                        .items
                                        .iter()
                                        .map(review::extension)
                                        .collect::<BTreeSet<_>>();
                                    if kinds.len() > 3 {
                                        format!("{} file types", kinds.len())
                                    } else {
                                        kinds.into_iter().collect::<Vec<_>>().join("  /  ")
                                    }
                                } else {
                                    g.folder.clone()
                                };
                                for (name, offset, size, color) in
                                    [(&g.kind, 15., 17., WHITE), (&hint, 41., 13., MUTED)]
                                {
                                    let mut job = eframe::egui::text::LayoutJob::simple_singleline(
                                        name.clone(),
                                        FontId::proportional(size),
                                        color,
                                    );
                                    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(
                                        r.width() - 66.,
                                    );
                                    let galley = ui.fonts(|f| f.layout_job(job));
                                    p.galley(
                                        pos2(left, r.top() + offset - galley.size().y / 2.),
                                        galley,
                                        color,
                                    );
                                }
                                p.text(
                                    r.right_center() - vec2(9., 0.),
                                    Align2::RIGHT_CENTER,
                                    count,
                                    FontId::proportional(18.),
                                    if active { CYAN } else { WHITE },
                                );
                                if response
                                    .on_hover_text(format!(
                                        "{}   /   {}\n{}",
                                        g.kind, g.folder, g.reason
                                    ))
                                    .clicked()
                                {
                                    selected = Some(i)
                                }
                            }
                        },
                    );
                    if let Some(i) = selected {
                        self.select(i)
                    }
                })
            });
            plate(BG).show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.set_width(w - side - 34.);
                    ui.set_height(h - 26.);
                    if self.groups.is_empty() {
                        ui.heading(if self.pending > 0 {
                            "No matching groups"
                        } else if self.settled {
                            "Nothing waiting for review"
                        } else {
                            "Waiting for stable files"
                        });
                        if self.pending > 0 && button(ui, "Clear filters", false, 115.).clicked() {
                            self.reset_view()
                        }
                    } else {
                        self.review_list(ui)
                    }
                })
            });
        });
    }
}

impl eframe::App for Dashboard {
    fn raw_input_hook(&mut self, _: &Context, input: &mut RawInput) {
        if self.capture {
            input.events.retain(|event| {
                !matches!(event, Event::PointerMoved(_) | Event::PointerButton { .. })
            });
        }
    }
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
        if self.check_window && self.settled {
            self.check_window = false;
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
        if self.capture && self.settled {
            crate::demo::preview(ctx);
        }
        if self.capture && std::env::args().any(|s| s == "--cleanup-view") {
            self.switch(Page::Cleanup);
        }
        self.draw(ctx);
    }
}

impl Dashboard {
    pub(super) fn draw(&mut self, ctx: &Context) {
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(15))
            .show(ctx, |ui| {
                let rect = ui.max_rect().expand(15.);
                ui.painter().image(
                    self.grain.id(),
                    rect,
                    Rect::from_min_size(Pos2::ZERO, rect.size() / 128.),
                    Color32::WHITE,
                );
                self.top(ui);
                ui.separator();
                let h = ui.available_height() - 40.;
                ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
                    ui.set_height(h);
                    match self.page {
                        Page::Groups | Page::Pending => self.queue(ui),
                        Page::Contents => self.inventory(ui),
                        Page::Storage => self.storage(ui),
                        Page::Ledger => self.ledger(ui),
                        Page::Settings => self.controls(ui),
                        Page::Cleanup => self.cleanup.show(ui, self.paused),
                    }
                });
                ui.separator();
                if self.page == Page::Cleanup {
                    ui.colored_label(
                        MUTED,
                        "Scheduled checks only inspect metadata. Recycling requires your approval.",
                    );
                } else {
                    self.footer(ui);
                }
            });
        self.native
            .dialogs(ctx, if self.paused { &[] } else { &self.scoped }, self.demo);
    }
}
