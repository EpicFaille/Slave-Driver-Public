use eframe::egui;
use std::{
    mem,
    ptr::{null, null_mut},
    sync::{
        OnceLock,
        mpsc::{self, Receiver, Sender},
    },
    thread,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

pub enum Action {
    Open,
    Toggle,
    Exit,
}
static CHANNEL: OnceLock<(Sender<Action>, egui::Context)> = OnceLock::new();
const CALLBACK: u32 = WM_APP + 1;
const ALERT: u32 = WM_APP + 2;

fn restore(tray: HWND) {
    unsafe {
        let dashboard = FindWindowW(null(), w!("Slave Driver Public"));
        if dashboard.is_null() {
            return;
        }
        let mut owner = 0;
        let mut process = 0;
        GetWindowThreadProcessId(tray, &mut owner);
        GetWindowThreadProcessId(dashboard, &mut process);
        if owner != 0 && owner == process {
            ShowWindowAsync(dashboard, SW_RESTORE);
        }
    }
}

pub fn singleton() -> bool {
    unsafe {
        let handle = CreateMutexW(null(), 0, w!("Local\\SlaveDriver.Public"));
        if handle.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            let existing = FindWindowW(w!("SlaveDriverPublicTray"), null());
            if !existing.is_null() {
                restore(existing);
                PostMessageW(existing, CALLBACK, 0, WM_LBUTTONUP as isize);
            }
            return false;
        }
    }
    true
}

pub use crate::emblem::icon;

fn send(action: Action) {
    if let Some((sender, ctx)) = CHANNEL.get() {
        let _ = sender.send(action);
        ctx.request_repaint();
    }
}

fn menu(window: HWND) {
    unsafe {
        let popup = CreatePopupMenu();
        AppendMenuW(popup, MF_STRING, 1, w!("Open dashboard"));
        AppendMenuW(popup, MF_STRING, 2, w!("Pause / resume intake"));
        AppendMenuW(popup, MF_STRING, 3, w!("Exit Slave Driver Public"));
        let mut pos: POINT = mem::zeroed();
        GetCursorPos(&mut pos);
        SetForegroundWindow(window);
        let choice = TrackPopupMenu(
            popup,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pos.x,
            pos.y,
            0,
            window,
            null(),
        );
        DestroyMenu(popup);
        match choice {
            1 => {
                restore(window);
                send(Action::Open)
            }
            2 => send(Action::Toggle),
            3 => send(Action::Exit),
            _ => (),
        }
    }
}

fn wide(out: &mut [u16], text: &str) {
    for (slot, c) in out.iter_mut().zip(text.encode_utf16()) {
        *slot = c
    }
}

fn entry(window: HWND) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { mem::zeroed() };
    n.cbSize = mem::size_of_val(&n) as u32;
    n.hWnd = window;
    n.uID = 1;
    n
}

unsafe extern "system" fn events(window: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match message {
        CALLBACK => match lp as u32 {
            WM_LBUTTONUP | NIN_BALLOONUSERCLICK => {
                restore(window);
                send(Action::Open)
            }
            WM_RBUTTONUP => menu(window),
            _ => (),
        },
        ALERT => {
            let mut n = entry(window);
            n.uFlags = NIF_INFO;
            wide(&mut n.szInfoTitle, "Slave Driver Public");
            wide(
                &mut n.szInfo,
                &format!("{wp} new items ready for review. No files changed."),
            );
            unsafe {
                Shell_NotifyIconW(NIM_MODIFY, &n);
            }
        }
        WM_CLOSE => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(window, message, wp, lp) },
    }
    0
}

pub struct Tray {
    pub actions: Receiver<Action>,
    handle: usize,
    worker: Option<thread::JoinHandle<()>>,
}

impl Tray {
    pub fn start(ctx: egui::Context) -> Self {
        let (tx, actions) = mpsc::channel();
        if cfg!(test) {
            return Self {
                actions,
                handle: 0,
                worker: None,
            };
        }
        let _ = CHANNEL.set((tx, ctx));
        let (ready, init) = mpsc::channel();
        let worker = thread::spawn(move || unsafe {
            let instance = GetModuleHandleW(null());
            let mut class: WNDCLASSW = mem::zeroed();
            class.hInstance = instance;
            class.lpfnWndProc = Some(events);
            class.lpszClassName = w!("SlaveDriverPublicTray");
            if RegisterClassW(&class) == 0 {
                return;
            }
            let window = CreateWindowExW(
                0,
                class.lpszClassName,
                w!("Slave Driver Public Tray"),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null(),
            );
            if window.is_null() {
                return;
            }
            let mut pixels = icon(32).rgba;
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2)
            }
            let mut n = entry(window);
            n.hIcon = CreateIcon(
                instance,
                32,
                32,
                1,
                32,
                [0u8; 128].as_ptr(),
                pixels.as_ptr(),
            );
            n.uCallbackMessage = CALLBACK;
            n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            wide(&mut n.szTip, "Slave Driver Public | Intake");
            if !n.hIcon.is_null() && Shell_NotifyIconW(NIM_ADD, &n) != 0 {
                let _ = ready.send(window as usize);
                let mut msg = mem::zeroed();
                while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                Shell_NotifyIconW(NIM_DELETE, &n);
            }
            DestroyIcon(n.hIcon);
            DestroyWindow(window);
        });
        Self {
            actions,
            handle: init.recv().unwrap_or(0),
            worker: Some(worker),
        }
    }

    pub fn active(&self) -> bool {
        self.handle != 0
    }

    pub fn alert(&self, count: usize) {
        if self.active() {
            unsafe {
                PostMessageW(self.handle as HWND, ALERT, count, 0);
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        if self.active() {
            unsafe {
                PostMessageW(self.handle as HWND, WM_CLOSE, 0, 0);
            }
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
