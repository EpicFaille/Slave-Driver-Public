use super::*;

#[derive(Default)]
pub(super) struct Order {
    column: usize,
    descending: bool,
}

impl Order {
    fn header(&mut self, ui: &mut Ui, width: f32) {
        for (i, (label, w)) in [("Name", width), ("Type", 77.), ("Size", 97.)]
            .into_iter()
            .enumerate()
        {
            let title = if self.column != i {
                label.to_owned()
            } else {
                format!("{label} {}", if self.descending { "desc" } else { "asc" })
            };
            if cell(
                ui,
                &title,
                w,
                14.,
                if self.column == i { CYAN } else { MUTED },
                Sense::click(),
            )
            .on_hover_text("Click to reverse the sort order")
            .clicked()
            {
                self.descending = self.column == i && !self.descending;
                self.column = i;
            }
        }
    }
    fn indices(&self, items: &[Item], search: &str) -> Vec<usize> {
        let mut result = (0..items.len())
            .filter(|&i| search.is_empty() || items[i].path.to_lowercase().contains(search))
            .collect::<Vec<_>>();
        match self.column {
            1 => result.sort_by_cached_key(|&i| review::extension(&items[i])),
            2 => result.sort_by_key(|&i| items[i].bytes),
            _ => result.sort_by_cached_key(|&i| items[i].name().to_lowercase()),
        }
        if self.descending {
            result.reverse()
        }
        result
    }
}

fn row(
    ui: &mut Ui,
    item: &Item,
    width: f32,
    native: &mut Native,
    demo: bool,
    show_path: bool,
) -> Response {
    let label = if show_path {
        item.path.as_str()
    } else {
        item.name()
    };
    let response = cell(ui, label, width, 15., WHITE, Sense::click()).on_hover_text(format!(
        "{}\nDouble-click to open   /   Right-click for actions",
        item.path
    ));
    if response.double_clicked() || response.has_focus() && ui.input(|i| i.key_pressed(Key::Enter))
    {
        native.open(item, demo)
    }
    response.context_menu(|ui| native.menu(ui, item, demo));
    short(ui, &review::extension(item), 77., 14., MUTED);
    short(ui, &bytes(item.bytes), 97., 14., MUTED);
    response
}

impl Dashboard {
    pub(super) fn review_list(&mut self, ui: &mut Ui) {
        let g = &self.groups[self.selected];
        let len = g.items.len();
        ui.horizontal(|ui| {
            short(ui, &g.kind, ui.available_width() - 135., 21., WHITE);
            ui.label(text(format!("{} selected", self.checked.len()), 15., CYAN));
        });
        short(
            ui,
            &format!("Suggested location   /   {}", g.destination),
            ui.available_width(),
            14.,
            MUTED,
        );
        let width = ui.available_width() - 245.;
        ui.horizontal(|ui| {
            let mut all = self.checked.len() == len;
            if ui
                .add(
                    Checkbox::new(&mut all, "")
                        .indeterminate(!self.checked.is_empty() && self.checked.len() < len),
                )
                .on_hover_text("Select or clear this entire group")
                .changed()
            {
                self.checked.clear();
                if all {
                    self.checked.extend(0..len)
                }
                self.anchor = None;
            }
            self.sort.header(ui, width);
        });
        let order = self.sort.indices(&g.items, "");
        let height = (ui.available_height() - 113.).max(62.);
        Frame::new().fill(DEEP).corner_radius(6).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_height(height);
            ScrollArea::vertical()
                .id_salt(("members", self.selected, &g.kind))
                .show_rows(ui, 25., order.len(), |ui, range| {
                    for pos in range {
                        let i = order[pos];
                        let item = &g.items[i];
                        ui.push_id(&item.path, |ui| {
                            ui.horizontal(|ui| {
                                let mut checked = self.checked.contains(&i);
                                let toggled = ui.checkbox(&mut checked, "").changed();
                                let response = row(
                                    ui,
                                    item,
                                    width,
                                    &mut self.native,
                                    self.demo,
                                    g.folder == "Across scope",
                                );
                                if toggled || response.clicked() {
                                    let modifiers = ui.input(|i| i.modifiers);
                                    if modifiers.shift
                                        && let Some(anchor) = self
                                            .anchor
                                            .and_then(|a| order.iter().position(|&k| k == a))
                                    {
                                        self.checked
                                            .extend(&order[anchor.min(pos)..=anchor.max(pos)]);
                                    } else if toggled || modifiers.command {
                                        if !self.checked.remove(&i) {
                                            self.checked.insert(i);
                                        }
                                    } else {
                                        self.checked.clear();
                                        self.checked.insert(i);
                                    }
                                    self.anchor = Some(i);
                                }
                            });
                        });
                    }
                });
        });
        let reason = if g.conflict {
            "Conflict · choose a label manually"
        } else if g.related && g.category.is_empty() {
            "Shared filename only · choose a category"
        } else {
            &g.reason
        };
        short(
            ui,
            reason,
            ui.available_width(),
            14.,
            if g.conflict { AMBER } else { MUTED },
        );
        ui.horizontal(|ui| {
            ui.label("Category");
            ui.add_sized(
                [ui.available_width(), 29.],
                TextEdit::singleline(&mut self.category)
                    .hint_text("Enter a category (up to 64 characters)"),
            );
        });
        let mut skip = false;
        let mut save = false;
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.training, "Use for training")
                .on_hover_text("Teach the local classifier with these examples");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let can_save = !self.paused
                    && self.settled
                    && !self.checked.is_empty()
                    && !self.category.trim().is_empty()
                    && self.category.chars().count() <= 64
                    && !self.category.chars().any(char::is_control);
                save = ui
                    .add_enabled_ui(can_save, |ui| {
                        button(
                            ui,
                            &format!("Approve {}", self.checked.len()),
                            can_save,
                            126.,
                        )
                    })
                    .inner
                    .clicked();
                skip = button(ui, "Skip", false, 72.)
                    .on_hover_text("Leave pending and select the next group")
                    .clicked();
            });
        });
        if skip {
            self.select((self.selected + 1) % self.groups.len())
        }
        if save {
            self.record()
        }
    }

    pub(super) fn inventory(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.add_sized(
                [ui.available_width() * 0.44, 30.],
                TextEdit::singleline(&mut self.inventory_query)
                    .hint_text("Filter folders and files"),
            );
            ui.label(text(
                "Double-click a file to open it. Right-click for actions.",
                14.,
                MUTED,
            ));
        });
        let query = self.inventory_query.to_lowercase();
        let folders = self
            .visible_folders
            .iter()
            .filter(|p| p.to_lowercase().contains(&query))
            .collect::<Vec<_>>();
        let width = ui.available_width() - 241.;
        ui.horizontal(|ui| self.sort.header(ui, width));
        let order = self.sort.indices(&self.visible, &query);
        let mut folder = None;
        ScrollArea::vertical().id_salt("directory").show_rows(
            ui,
            26.,
            folders.len() + order.len(),
            |ui, range| {
                for pos in range {
                    if pos < folders.len() {
                        let name = folders[pos];
                        if cell(
                            ui,
                            &format!("[+]    {name}"),
                            ui.available_width(),
                            16.,
                            CYAN,
                            Sense::click(),
                        )
                        .on_hover_text("Browse this folder")
                        .clicked()
                        {
                            folder = Some(name.clone())
                        }
                    } else {
                        let item = &self.visible[order[pos - folders.len()]];
                        ui.push_id(&item.path, |ui| {
                            ui.horizontal(|ui| {
                                if self.scoped.binary_search(item).is_ok() {
                                    row(ui, item, width, &mut self.native, self.demo, true);
                                } else {
                                    short(ui, &item.path, width, 15., MUTED);
                                    ui.colored_label(AMBER, "Settling");
                                }
                            });
                        });
                    }
                }
            },
        );
        if let Some(path) = folder {
            self.scope.folder = path;
            self.reset_view()
        }
    }

    pub(super) fn storage(&mut self, ui: &mut Ui) {
        let mut types = std::collections::BTreeMap::new();
        for item in &self.visible {
            let entry = types.entry(review::extension(item)).or_insert((0, 0u64));
            entry.0 += 1;
            entry.1 += item.bytes;
        }
        let mut types = types.into_iter().collect::<Vec<_>>();
        types.sort_by_key(|t| std::cmp::Reverse(t.1.1));
        ui.columns(2, |columns| {
            columns[0].heading("Storage by file type");
            columns[0].label("Selected scope · logical sizes");
            ScrollArea::vertical()
                .id_salt("sizes")
                .show(&mut columns[0], |ui| {
                    for (kind, (count, size)) in types {
                        ui.horizontal(|ui| {
                            short(ui, &kind, 123., 15., WHITE);
                            short(ui, &format!("{count} files"), 105., 14., MUTED);
                            ui.colored_label(CYAN, bytes(size));
                        });
                    }
                });
            ScrollArea::vertical()
                .id_salt("compare")
                .show(&mut columns[1], |ui| {
                    self.duplicates
                        .show(ui, &self.scoped, self.settled && !self.paused, self.demo)
                });
        });
    }
}
