//! Webansichten anlegen und Ereignisse von WebView2 an die App weiterreichen.

use crate::app::AppEvent;
use rustybrowser::{
    address, downloads,
    messages::{self, UI_HOST},
    shortcuts::shortcut,
};
use std::{
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};
use tao::{event_loop::EventLoopProxy, window::Window};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::{
    Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT},
    core::{BOOL, HSTRING, Interface, PWSTR},
};
use wry::{
    NewWindowResponse, Rect, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows,
    WebViewExtWindows,
    http::{Request, Response},
};

/// `wry` schaltet SmartScreen sonst ab. Alle Ansichten teilen sich diese Umgebung.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI";

/// So lange darf ein abgebrochener Download auf den naechsten Versuch warten.
const GIVE_UP_AFTER: Duration = Duration::from_secs(10);

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'";

/// Kennung einer Webansicht. Ein Tab bekommt beim Neuanlegen eine neue Ansicht,
/// spaete Ereignisse der alten laufen dann ins Leere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewId(u64);

/// Die Leiste oben.
pub const CHROME: ViewId = ViewId(0);

pub struct Factory {
    window: Rc<Window>,
    proxy: EventLoopProxy<AppEvent>,
    environment: ICoreWebView2Environment,
    next_id: Cell<u64>,
    /// Bereich fuer neue Ansichten, gepflegt von der App.
    pub bounds: Cell<Rect>,
    /// Fertige Ansichten fuer neue Fenster, bis die App sie als Tab uebernimmt.
    pub popups: RefCell<HashMap<ViewId, WebView>>,
    /// Laufende Downloads nach Zielpfad.
    running: RefCell<HashMap<PathBuf, Running>>,
}

struct Running {
    view: ViewId,
    url: String,
    /// Muss gehalten werden, sonst meldet WebView2 kein Ende.
    operation: ICoreWebView2DownloadOperation,
    broken_since: Option<Instant>,
}

impl Running {
    /// Bricht die Verbindung ab, versucht WebView2 es mehrmals mit einem neuen
    /// Objekt. Das alte bleibt auf "laeuft" stehen, nennt aber einen Grund und
    /// 0 Bytes. Nach dem letzten Versuch gilt das auch fuer das aktuelle.
    fn is_broken(&self) -> bool {
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON::default();
        let mut bytes = 0;
        let known = unsafe {
            self.operation.InterruptReason(&mut reason).is_ok()
                && self.operation.BytesReceived(&mut bytes).is_ok()
        };
        known && reason != COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE && bytes == 0
    }
}

/// Legt die Leiste an und mit ihr die gemeinsame WebView2-Umgebung.
pub fn build_chrome(
    window: &Rc<Window>,
    context: &mut WebContext,
    proxy: &EventLoopProxy<AppEvent>,
    bounds: Rect,
) -> wry::Result<(WebView, Rc<Factory>)> {
    let view = WebViewBuilder::new_with_web_context(context)
        .with_additional_browser_args(BROWSER_ARGS)
        .with_browser_accelerator_keys(false)
        .with_bounds(bounds)
        .with_focused(false);
    let view = with_ui(view, proxy, CHROME)
        .with_url("rusty://localhost/chrome.html")
        .build_as_child(&**window)?;
    attach_common(&view, proxy, CHROME)?;
    let factory = Rc::new(Factory {
        window: window.clone(),
        proxy: proxy.clone(),
        environment: view.environment(),
        next_id: Cell::new(1),
        bounds: Cell::new(bounds),
        popups: RefCell::default(),
        running: RefCell::default(),
    });
    Ok((view, factory))
}

impl Factory {
    fn next_id(&self) -> ViewId {
        let id = self.next_id.get();
        self.next_id.set(id + 1);
        ViewId(id)
    }

    fn builder(&self) -> WebViewBuilder<'static> {
        WebViewBuilder::new()
            .with_environment(self.environment.clone())
            .with_bounds(self.bounds.get())
            .with_visible(false)
            .with_focused(false)
    }

    /// Eigene Seite mit Zugang zu den Browserfunktionen.
    pub fn build_internal(&self, path: &str) -> wry::Result<(ViewId, WebView)> {
        let id = self.next_id();
        let view = with_ui(self.builder(), &self.proxy, id)
            .with_url(format!("rusty://localhost/{path}"))
            .build_as_child(&*self.window)?;
        attach_common(&view, &self.proxy, id)?;
        Ok((id, view))
    }

    /// Webseite. Bekommt weder `ipc` noch das Protokoll `rusty`.
    pub fn build_web(self: &Rc<Self>, url: Option<&str>) -> wry::Result<(ViewId, WebView)> {
        let id = self.next_id();
        let user_initiated = Rc::new(RefCell::new(VecDeque::new()));
        let (factory, initiated) = (self.clone(), user_initiated.clone());
        let proxy = self.proxy.clone();
        let view = self
            .builder()
            .with_hotkeys_zoom(true)
            .with_navigation_handler(|url| !is_ui_url(&url))
            .with_document_title_changed_handler(move |title| {
                let _ = proxy.send_event(AppEvent::TitleChanged(id, title));
            })
            .with_new_window_req_handler(move |url, _| {
                // Ohne Klick des Nutzers ist es ein unerwuenschtes Pop-up.
                if initiated.borrow_mut().pop_front() != Some(true) || is_ui_url(&url) {
                    return NewWindowResponse::Deny;
                }
                match factory.build_web(None) {
                    Ok((popup, view)) => {
                        let webview = view.webview();
                        factory.popups.borrow_mut().insert(popup, view);
                        let _ = factory.proxy.send_event(AppEvent::Popup {
                            opener: id,
                            view: popup,
                        });
                        NewWindowResponse::Create { webview }
                    }
                    Err(_) => NewWindowResponse::Deny,
                }
            })
            .build_as_child(&*self.window)?;
        attach_common(&view, &self.proxy, id)?;
        self.attach_web(&view, id, user_initiated)?;
        // Erst jetzt laden, damit kein Ereignis verloren geht.
        if let Some(url) = url {
            view.load_url(url)?;
        }
        Ok((id, view))
    }

    fn attach_web(
        self: &Rc<Self>,
        view: &WebView,
        id: ViewId,
        user_initiated: Rc<RefCell<VecDeque<bool>>>,
    ) -> windows::core::Result<()> {
        let core = view.webview();
        let send = {
            let proxy = self.proxy.clone();
            move |event| {
                let _ = proxy.send_event(event);
            }
        };
        let mut token = 0;
        unsafe {
            // Laeuft nach dem Handler von `wry`, der seine Entscheidung verzoegert trifft.
            core.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    let mut value = BOOL::default();
                    if let Some(args) = args {
                        args.IsUserInitiated(&mut value)?;
                    }
                    user_initiated.borrow_mut().push_back(value.as_bool());
                    Ok(())
                })),
                &mut token,
            )?;
            let s = send.clone();
            core.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, _| {
                    s(AppEvent::Loading(id, true));
                    Ok(())
                })),
                &mut token,
            )?;
            let s = send.clone();
            core.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let mut ok = BOOL::default();
                    if let Some(args) = args {
                        args.IsSuccess(&mut ok)?;
                    }
                    s(AppEvent::Loading(id, false));
                    if ok.as_bool() {
                        s(AppEvent::Visited(id));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let s = send.clone();
            core.add_SourceChanged(
                &SourceChangedEventHandler::create(Box::new(move |core, args| {
                    let (Some(core), Some(args)) = (core, args) else {
                        return Ok(());
                    };
                    s(AppEvent::UrlChanged(id, read(|p| core.Source(p))?));
                    let mut new_document = BOOL::default();
                    args.IsNewDocument(&mut new_document)?;
                    if !new_document.as_bool() {
                        s(AppEvent::Visited(id));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let s = send.clone();
            core.add_HistoryChanged(
                &HistoryChangedEventHandler::create(Box::new(move |_, _| {
                    s(AppEvent::Refresh);
                    Ok(())
                })),
                &mut token,
            )?;
            let s = send.clone();
            core.add_ContainsFullScreenElementChanged(
                &ContainsFullScreenElementChangedEventHandler::create(Box::new(move |core, _| {
                    let mut on = BOOL::default();
                    if let Some(core) = core {
                        core.ContainsFullScreenElement(&mut on)?;
                    }
                    s(AppEvent::Fullscreen(id, on.as_bool()));
                    Ok(())
                })),
                &mut token,
            )?;
            let s = send.clone();
            core.add_WindowCloseRequested(
                &WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
                    s(AppEvent::PageClosed(id));
                    Ok(())
                })),
                &mut token,
            )?;
            let factory = self.clone();
            core.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(move |core, args| {
                    let (Some(core), Some(args)) = (core, args) else {
                        return Ok(());
                    };
                    let profile = core.cast::<ICoreWebView2_13>()?.Profile()?;
                    let default_dir =
                        PathBuf::from(read(|p| profile.DefaultDownloadFolderPath(p))?);
                    factory.start_download(id, &args, &default_dir)
                })),
                &mut token,
            )?;
        }
        Ok(())
    }

    unsafe fn start_download(
        self: &Rc<Self>,
        id: ViewId,
        args: &ICoreWebView2DownloadStartingEventArgs,
        default_dir: &Path,
    ) -> windows::core::Result<()> {
        unsafe {
            let operation = args.DownloadOperation()?;
            let url = read(|p| operation.Uri(p))?;
            let suggested = PathBuf::from(read(|p| args.ResultFilePath(p))?);
            let name = suggested.file_name().unwrap_or_default().to_string_lossy();
            // Ein im Dialog gewaehlter Pfad gilt, das Ueberschreiben ist dort bestaetigt.
            // Ein neuer Versuch desselben Downloads behaelt seinen bisherigen Pfad.
            let chosen = downloads::chosen_path(&suggested, default_dir)
                .filter(|path| !self.running.borrow().contains_key(path));
            let retry = self
                .running
                .borrow()
                .iter()
                .find(|(_, r)| chosen.is_none() && r.view == id && r.url == url && r.is_broken())
                .map(|(path, _)| path.clone());
            let is_retry = retry.is_some();
            let path = retry.or(chosen).unwrap_or_else(|| {
                let dir = download_dir();
                let reserved: HashSet<PathBuf> = self.running.borrow().keys().cloned().collect();
                downloads::free_path(&dir, &name, &reserved)
            });
            args.SetResultFilePath(&HSTRING::from(path.as_path()))?;
            args.SetHandled(true)?;
            self.running.borrow_mut().insert(
                path.clone(),
                Running {
                    view: id,
                    url: url.clone(),
                    operation: operation.clone(),
                    broken_since: None,
                },
            );
            if !is_retry {
                let _ = self.proxy.send_event(AppEvent::DownloadStarted {
                    view: id,
                    url,
                    path: path.clone(),
                });
            }

            let factory = self.clone();
            operation.add_StateChanged(
                &StateChangedEventHandler::create(Box::new(move |_, _| {
                    factory.check_downloads();
                    Ok(())
                })),
                &mut 0,
            )
        }
    }

    /// Meldet beendete Downloads. Die App ruft das auch regelmaessig auf, weil
    /// WebView2 den letzten Fehlversuch nicht immer als Ereignis meldet.
    pub fn check_downloads(&self) {
        let mut abandoned = Vec::new();
        self.running.borrow_mut().retain(|path, running| {
            let mut state = COREWEBVIEW2_DOWNLOAD_STATE::default();
            let known = unsafe { running.operation.State(&mut state) }.is_ok();
            if known && state == COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                if !running.is_broken() {
                    running.broken_since = None;
                    return true;
                }
                let since = *running.broken_since.get_or_insert_with(Instant::now);
                if since.elapsed() < GIVE_UP_AFTER {
                    return true;
                }
                abandoned.push(running.operation.clone());
            }
            let _ = self.proxy.send_event(AppEvent::DownloadFinished {
                path: path.clone(),
                ok: known && state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
            });
            false
        });
        // Erst nach der Schleife, weil `Cancel` wieder hierher fuehren kann.
        for operation in abandoned {
            let _ = unsafe { operation.Cancel() };
        }
    }

    pub fn is_downloading(&self) -> bool {
        !self.running.borrow().is_empty()
    }

    pub fn has_downloads(&self, id: ViewId) -> bool {
        self.running.borrow().values().any(|r| r.view == id)
    }
}

/// Nachrichten und eigene Dateien, nur fuer Leiste und interne Seiten.
fn with_ui<'a>(
    builder: WebViewBuilder<'a>,
    proxy: &EventLoopProxy<AppEvent>,
    id: ViewId,
) -> WebViewBuilder<'a> {
    let proxy = proxy.clone();
    builder
        .with_custom_protocol("rusty".into(), |_, request| serve(request.uri().path()))
        .with_navigation_handler(|url| is_ui_url(&url))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request: Request<String>| {
            let sender = request.uri().to_string();
            if let Some(message) = messages::parse_message(&sender, request.body()) {
                let _ = proxy.send_event(AppEvent::Ui(id, message));
            }
        })
}

/// Tastenkuerzel, Fokus und Abstuerze gelten fuer jede Ansicht.
fn attach_common(
    view: &WebView,
    proxy: &EventLoopProxy<AppEvent>,
    id: ViewId,
) -> windows::core::Result<()> {
    let controller = view.controller();
    let mut token = 0;
    unsafe {
        let p = proxy.clone();
        controller.add_AcceleratorKeyPressed(
            &AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                args.KeyEventKind(&mut kind)?;
                if kind != COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN
                    && kind != COREWEBVIEW2_KEY_EVENT_KIND_SYSTEM_KEY_DOWN
                {
                    return Ok(());
                }
                let mut key = 0;
                args.VirtualKey(&mut key)?;
                let down = |k: u16| GetKeyState(k.into()) < 0;
                let Some(shortcut) =
                    shortcut(key, down(VK_CONTROL.0), down(VK_SHIFT.0), down(VK_MENU.0))
                else {
                    return Ok(());
                };
                args.SetHandled(true)?;
                let mut status = COREWEBVIEW2_PHYSICAL_KEY_STATUS::default();
                args.PhysicalKeyStatus(&mut status)?;
                // Gedrueckt halten soll nicht alle Tabs schliessen.
                if !status.WasKeyDown.as_bool() {
                    let _ = p.send_event(AppEvent::Shortcut(shortcut));
                }
                Ok(())
            })),
            &mut token,
        )?;
        let p = proxy.clone();
        controller.add_GotFocus(
            &FocusChangedEventHandler::create(Box::new(move |_, _| {
                let _ = p.send_event(AppEvent::GotFocus(id));
                Ok(())
            })),
            &mut token,
        )?;
        let p = proxy.clone();
        view.webview().add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                args.ProcessFailedKind(&mut kind)?;
                let _ = match kind {
                    COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED => {
                        p.send_event(AppEvent::EngineExited)
                    }
                    COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED => {
                        p.send_event(AppEvent::Crashed(id))
                    }
                    _ => Ok(()),
                };
                Ok(())
            })),
            &mut token,
        )?;
    }
    Ok(())
}

fn serve(path: &str) -> Response<Cow<'static, [u8]>> {
    let (kind, body): (_, &'static [u8]) = match path {
        "/chrome.html" => ("text/html", include_bytes!("../ui/chrome.html")),
        "/chrome.css" => ("text/css", include_bytes!("../ui/chrome.css")),
        "/chrome.js" => ("text/javascript", include_bytes!("../ui/chrome.js")),
        "/start" | "/bookmarks" | "/history" | "/downloads" | "/settings" => {
            ("text/html", include_bytes!("../ui/pages.html"))
        }
        "/pages.css" => ("text/css", include_bytes!("../ui/pages.css")),
        "/pages.js" => ("text/javascript", include_bytes!("../ui/pages.js")),
        _ => ("", b""),
    };
    let response = Response::builder()
        .header("Content-Type", format!("{kind}; charset=utf-8"))
        .header("Content-Security-Policy", CSP)
        .header("Cache-Control", "no-store");
    if kind.is_empty() {
        response.status(404)
    } else {
        response
    }
    .body(Cow::Borrowed(body))
    .expect("feste Kopfzeilen sind gueltig")
}

fn is_ui_url(url: &str) -> bool {
    address::host(url).is_some_and(|host| host == UI_HOST)
}

fn download_dir() -> PathBuf {
    dirs::download_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
        .filter(|d: &PathBuf| Path::is_dir(d))
        .unwrap_or_else(std::env::temp_dir)
}

/// Liest einen von WebView2 gelieferten Text und gibt dessen Speicher frei.
fn read(
    get: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>,
) -> windows::core::Result<String> {
    let mut text = PWSTR::null();
    get(&mut text)?;
    Ok(take_pwstr(text))
}
