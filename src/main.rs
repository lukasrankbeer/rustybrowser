#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Start von RustyBrowser.

mod app;
mod webview;

use app::AppEvent;
use rustybrowser::store::{self, Store};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};
use tao::event_loop::{EventLoop, EventLoopBuilder, EventLoopProxy};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND},
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
        UI::WindowsAndMessaging::{
            ASFW_ANY, AllowSetForegroundWindow, IDYES, MB_ICONERROR, MB_ICONWARNING, MB_YESNO,
            MESSAGEBOX_STYLE, MessageBoxW,
        },
    },
    core::{HSTRING, h},
};

fn main() {
    let dir = store::data_dir();
    let event_loop: EventLoop<AppEvent> = EventLoopBuilder::with_user_event().build();
    if !claim_instance(&dir, event_loop.create_proxy()) {
        return;
    }
    if wry::webview_version().is_err() {
        return message_box(None, "Die Microsoft Edge WebView2 Runtime fehlt.");
    }
    let result = Store::open(&dir)
        .and_then(|(store, was_corrupt)| app::run(event_loop, store, was_corrupt, dir));
    if let Err(error) = result {
        message_box(None, &format!("RustyBrowser kann nicht starten: {error}"));
    }
}

/// `false`, wenn RustyBrowser mit diesen Daten schon laeuft. Dessen Fenster kommt
/// dann nach vorn.
fn claim_instance(dir: &Path, proxy: EventLoopProxy<AppEvent>) -> bool {
    let mut hash = DefaultHasher::new();
    dir.to_string_lossy().to_lowercase().hash(&mut hash);
    let name = HSTRING::from(format!(r"Local\RustyBrowser-{:x}", hash.finish()));
    unsafe {
        let Ok(event) = CreateEventW(None, false, false, &name) else {
            return true;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = SetEvent(event);
            return false;
        }
        // Das Ereignis bleibt bis zum Programmende offen.
        let event = event.0 as isize;
        std::thread::spawn(move || {
            while WaitForSingleObject(HANDLE(event as _), INFINITE).0 == 0 {
                if proxy.send_event(AppEvent::ShowWindow).is_err() {
                    break;
                }
            }
        });
    }
    true
}

pub fn message_box(owner: Option<isize>, text: &str) {
    show_box(owner, text, MB_ICONERROR);
}

pub fn confirm_box(owner: isize, text: &str) -> bool {
    show_box(Some(owner), text, MB_YESNO | MB_ICONWARNING) == IDYES.0
}

fn show_box(owner: Option<isize>, text: &str, style: MESSAGEBOX_STYLE) -> i32 {
    unsafe {
        MessageBoxW(
            owner.map(|h| HWND(h as _)),
            &HSTRING::from(text),
            h!("RustyBrowser"),
            style,
        )
        .0
    }
}
