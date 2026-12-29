use crate::intake::{self, Item};
use eframe::egui::{self, Align2, Color32, Context, Frame, Id, Label, RichText, Ui};
use std::{
    path::Path,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        System::Com::{
            COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize,
        },
        UI::{
            Shell::{
                ILCreateFromPathW, ILFree, SHOP_FILEPATH, SHObjectProperties,
                SHOpenFolderAndSelectItems, ShellExecuteW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::w,
};

const CYAN: Color32 = crate::graphite::CYAN;
const AMBER: Color32 = Color32::from_rgb(255, 193, 116);
const STALE: &str = "This file changed or left the active scan. Refresh intake and try again.";
const SAMPLE: &str = "Demo files are fictional. Only their sample paths can be copied.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Open,
    Reveal,
    Copy,
    Properties,
}

struct Request {
    action: Action,
    item: Item,
    demo: bool,
}

#[derive(Default)]
pub struct Native {
    pending: Option<Request>,
    notice: Option<(&'static str, Instant)>,
}

fn valid_relative(path: &str) -> bool {
    path.split('\\').all(|part| {
        !part.is_empty()
            && !reserved_device(part)
            && !part.ends_with(['.', ' '])
            && !part.contains(['/', ':', '"', '?', '*', '<', '>', '|'])
            && !part.chars().any(|c| {
                c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
    })
}

fn reserved_device(part: &str) -> bool {
    let name = part
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        name.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    name.strip_prefix("COM")
        .or_else(|| name.strip_prefix("LPT"))
        .is_some_and(|number| {
            matches!(
                number,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

fn needs_confirmation(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    !matches!(
        ext.to_ascii_lowercase().as_str(),
        "txt"
            | "md"
            | "pdf"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "ico"
            | "tif"
            | "tiff"
            | "wav"
            | "mp3"
            | "flac"
            | "ogg"
            | "mp4"
            | "mkv"
            | "mov"
            | "webm"
            | "glb"
            | "obj"
            | "stl"
    )
}

impl Native {
    fn queue(&mut self, action: Action, item: &Item, demo: bool) {
        self.notice = None;
        if demo && action != Action::Copy {
            self.pending = None;
            self.notify(SAMPLE);
            return;
        }
        self.pending = Some(Request {
            action,
            item: item.clone(),
            demo,
        });
    }

    pub fn open(&mut self, item: &Item, demo: bool) {
        self.queue(Action::Open, item, demo);
    }

    pub fn menu(&mut self, ui: &mut Ui, item: &Item, demo: bool) {
        ui.set_min_width(174.);
        let open = if !demo && needs_confirmation(item.name()) {
            "Open with confirmation…"
        } else {
            "Open"
        };
        let copy = if demo {
            "Copy sample path"
        } else {
            "Copy full path"
        };
        for (action, title) in [
            (Action::Open, open),
            (Action::Reveal, "Show in Explorer"),
            (Action::Copy, copy),
            (Action::Properties, "Properties"),
        ] {
            if action == Action::Properties {
                ui.separator();
            }
            if ui.button(title).clicked() {
                self.queue(action, item, demo);
                ui.close_menu();
            }
        }
    }

    pub fn dialogs(&mut self, ctx: &Context, eligible: &[Item], demo: bool) {
        if let Some(request) = self.pending.take() {
            let item = &request.item;
            if request.demo != demo || !eligible.contains(item) || !valid_relative(&item.path) {
                self.notify(STALE);
            } else if demo {
                if request.action == Action::Copy {
                    ctx.copy_text(item.path.clone());
                    self.notify("Sample path sent to the clipboard.");
                } else {
                    self.notify(SAMPLE)
                }
            } else if request.action == Action::Open && needs_confirmation(item.name()) {
                match confirm(ctx, item) {
                    Some(true) => self.perform(ctx, &request),
                    Some(false) => {}
                    None => self.pending = Some(request),
                }
            } else {
                self.perform(ctx, &request);
            }
        }
        if let Some((message, until)) = self.notice {
            let remaining = until.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.notice = None;
                return;
            }
            ctx.request_repaint_after(remaining);
            egui::Area::new(Id::new("native-status"))
                .order(egui::Order::Foreground)
                .anchor(Align2::CENTER_BOTTOM, egui::vec2(0., -22.))
                .show(ctx, |ui| {
                    Frame::popup(ui.style()).inner_margin(12).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(message).color(Color32::WHITE));
                            if ui.link("Dismiss").clicked() {
                                self.notice = None;
                            }
                        });
                    });
                });
        }
    }

    fn notify(&mut self, message: &'static str) {
        self.notice = Some((message, Instant::now() + Duration::from_secs(6)));
    }

    fn perform(&mut self, ctx: &Context, request: &Request) {
        let root = crate::intake_root();
        if !intake::current(root, &request.item) {
            self.notify(STALE);
            return;
        }
        let path = root.join(&request.item.path);
        if request.action == Action::Copy {
            ctx.copy_text(path.to_string_lossy().into_owned());
            self.notify("Full path sent to the clipboard.");
        } else if let Err(message) = shell(&path, request.action) {
            self.notify(message);
        }
    }
}

fn confirm(ctx: &Context, item: &Item) -> Option<bool> {
    let dialog = egui::Modal::new(Id::new("native-confirm")).show(ctx, |ui| {
        ui.set_width(392.);
        ui.label(
            RichText::new("Open this file in Windows?")
                .size(20.)
                .strong(),
        );
        let warning = "This file may run code. Open it only if you trust its source.";
        ui.label(RichText::new(warning).color(AMBER));
        let path = crate::intake_root().join(&item.path);
        egui::ScrollArea::vertical()
            .max_height(108.)
            .show(ui, |ui| {
                let text = RichText::new(path.to_string_lossy().as_ref())
                    .monospace()
                    .size(14.);
                ui.add(Label::new(text).wrap());
            });
        ui.separator();
        ui.horizontal(|ui| {
            if ui.button("Cancel").clicked() {
                return Some(false);
            }
            if ui.button(RichText::new("Open once").color(CYAN)).clicked() {
                return Some(true);
            }
            None
        })
        .inner
    });
    if dialog.should_close() {
        Some(false)
    } else if dialog.is_top_modal {
        dialog.inner
    } else {
        None
    }
}

fn shell(path: &Path, action: Action) -> Result<(), &'static str> {
    use std::os::windows::ffi::OsStrExt;
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let file = wide.as_ptr();
    unsafe {
        let mode = (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32;
        if CoInitializeEx(null(), mode) < 0 {
            return Err("Windows shell support is unavailable. Copy the file path instead.");
        }
        let result = match action {
            Action::Open => {
                match ShellExecuteW(null_mut(), w!("open"), file, null(), null(), SW_SHOWNORMAL)
                    as isize
                {
                    2 | 3 => Err(STALE),
                    5 => Err("Windows denied access to this file."),
                    31 => Err(
                        "No app is associated with this file type. Use Show in Explorer to choose one.",
                    ),
                    33.. => Ok(()),
                    _ => Err("Windows could not open this file. Try Show in Explorer."),
                }
            }
            Action::Reveal => {
                let pidl = ILCreateFromPathW(file);
                let error = "Explorer could not select this file. Try copying its path.";
                if pidl.is_null() {
                    Err(error)
                } else {
                    let status = SHOpenFolderAndSelectItems(pidl, 0, null(), 0);
                    ILFree(pidl);
                    if status < 0 { Err(error) } else { Ok(()) }
                }
            }
            Action::Properties => {
                if SHObjectProperties(null_mut(), SHOP_FILEPATH as u32, file, null()) == 0 {
                    Err("Windows could not display properties for this file.")
                } else {
                    Ok(())
                }
            }
            Action::Copy => unreachable!(),
        };
        CoUninitialize();
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Item {
        Item {
            path: r"Examples\object.glb".into(),
            version: "a".into(),
            bytes: 90,
        }
    }

    #[test]
    fn only_known_types_skip_confirmation() {
        for file in ["model.GLB", "notes.txt", "photo.JpG", "book.pdf"] {
            assert!(!needs_confirmation(file));
        }
        for file in [
            "setup.exe",
            "report.txt.cmd",
            "x.bat",
            "photo.jpg.lnk",
            "open.url",
            "run.ps1",
            "main.py",
            "macro.docm",
            "page.html",
            "a.js",
            "no-extension",
            "untrusted.xyz",
        ] {
            assert!(needs_confirmation(file));
        }
    }

    #[test]
    fn rejects_escape_aliases_and_disguised_paths() {
        assert!(valid_relative(&fixture().path));
        for path in [
            r"X:\a.txt",
            r"..\a.txt",
            r"\a.txt",
            "file.txt:stream",
            "Con.txt",
            r"hello\com1.jpg",
            "a. ",
            "a\0b",
            "a\u{202e}txt.exe",
            "a/other",
        ] {
            assert!(!valid_relative(path));
        }
    }

    #[test]
    fn demo_never_queues_a_shell_action() {
        let mut controller = Native::default();
        for action in [Action::Open, Action::Reveal, Action::Properties] {
            controller.queue(action, &fixture(), true);
            assert!(controller.pending.is_none());
            assert_eq!(controller.notice.unwrap().0, SAMPLE);
        }
    }

    #[test]
    fn demo_copy_requests_only_the_relative_sample_path() {
        let item = fixture();
        let mut controller = Native::default();
        controller.queue(Action::Copy, &item, true);
        let output = Context::default().run(Default::default(), |ctx| {
            controller.dialogs(ctx, std::slice::from_ref(&item), true);
        });
        assert!(
            output
                .platform_output
                .commands
                .iter()
                .any(|cmd| matches!(cmd,egui::OutputCommand::CopyText(text) if text==&item.path))
        );
        assert!(controller.pending.is_none());
    }

    #[test]
    fn active_content_waits_for_a_decision_and_expires_when_paused() {
        let item = Item {
            path: "sample.ps1".into(),
            ..fixture()
        };
        let mut controller = Native::default();
        controller.open(&item, false);
        let ctx = Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            controller.dialogs(ctx, std::slice::from_ref(&item), false);
        });
        assert!(controller.pending.is_some());
        let _ = ctx.run(Default::default(), |ctx| {
            controller.dialogs(ctx, &[], false)
        });
        assert!(controller.pending.is_none());
        assert_eq!(controller.notice.unwrap().0, STALE);
    }

    #[test]
    fn paused_replaced_or_cross_mode_requests_are_discarded() {
        let item = fixture();
        let changed = Item {
            version: "b".into(),
            ..item.clone()
        };
        for (active, demo) in [
            (vec![], false),
            (vec![changed], false),
            (vec![item.clone()], true),
        ] {
            let mut controller = Native::default();
            controller.open(&item, false);
            let ctx = Context::default();
            let _ = ctx.run(Default::default(), |ctx| {
                controller.dialogs(ctx, &active, demo)
            });
            assert!(controller.pending.is_none());
            assert_eq!(controller.notice.unwrap().0, STALE);
        }
    }
}
