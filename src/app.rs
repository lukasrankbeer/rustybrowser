//! Fenster und Zustand: verbindet Tabs, Speicher und Webansichten.

use crate::webview::{self, CHROME, Factory, ViewId};
use muda::{ContextMenu, Menu, MenuEvent, MenuItem};
use rustybrowser::{
    address,
    messages::UiMessage,
    shortcuts::Shortcut,
    store::{DownloadState, Store},
    tabs::{CloseResult, InternalPage, Page, TabId, TabList},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    os::windows::process::CommandExt,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopProxy},
    platform::windows::WindowExtWindows,
    window::{Fullscreen, Theme, Window, WindowBuilder},
};
use wry::{
    Rect, WebContext, WebView, WebViewExtWindows,
    dpi::{LogicalPosition, LogicalSize as Size},
};

const CHROME_HEIGHT: f64 = 80.0;
const NOTICE_HEIGHT: f64 = 40.0;
/// Oben bleibt ein Streifen frei, an dem Windows das Fenster vergroessern laesst.
const RESIZE_EDGE: f64 = 4.0;
const HISTORY_LIMIT: u32 = 500;

#[derive(Debug)]
pub enum AppEvent {
    Ui(ViewId, UiMessage),
    TitleChanged(ViewId, String),
    UrlChanged(ViewId, String),
    Loading(ViewId, bool),
    /// Die aktuelle Adresse gehoert in den Verlauf.
    Visited(ViewId),
    /// Zurueck oder Vor hat sich geaendert.
    Refresh,
    Shortcut(Shortcut),
    GotFocus(ViewId),
    Fullscreen(ViewId, bool),
    Crashed(ViewId),
    EngineExited,
    PageClosed(ViewId),
    Popup {
        opener: ViewId,
        view: ViewId,
    },
    DownloadStarted {
        view: ViewId,
        url: String,
        path: PathBuf,
    },
    DownloadFinished {
        path: PathBuf,
        ok: bool,
    },
    /// Ein zweiter Programmstart holt dieses Fenster nach vorn.
    ShowWindow,
}

struct View {
    id: ViewId,
    webview: WebView,
    loading: bool,
    /// Hat schon einmal eine Seite angezeigt.
    committed: bool,
    /// Letzter Eintrag im Verlauf, fuer Doppelte und nachgereichte Titel.
    visit: Option<(i64, String)>,
    /// Suchtext der Verlaufsseite
    query: String,
}

impl View {
    fn new((id, webview): (ViewId, WebView)) -> Self {
        Self {
            id,
            webview,
            loading: false,
            committed: false,
            visit: None,
            query: String::new(),
        }
    }
}

// Die Ansichten stehen vor dem Fenster, damit sie zuerst geschlossen werden.
struct App {
    views: HashMap<TabId, View>,
    /// Geschlossene Ansichten, deren Downloads noch laufen.
    parked: Vec<View>,
    chrome: WebView,
    chrome_ready: bool,
    chrome_focused: bool,
    factory: Rc<Factory>,
    store: Store,
    tabs: TabList,
    download_ids: HashMap<PathBuf, i64>,
    unseen_downloads: bool,
    notice: Option<String>,
    fullscreen: Option<ViewId>,
    /// Zuletzt gezeigter Tab. Nur ein Wechsel darf den Fokus versetzen.
    shown: Option<TabId>,
    quit: bool,
    _context: WebContext,
    window: Rc<Window>,
}

pub fn run(
    event_loop: EventLoop<AppEvent>,
    store: Store,
    was_corrupt: bool,
    data_dir: PathBuf,
) -> Result<(), Box<dyn std::error::Error>> {
    let window = Rc::new(
        WindowBuilder::new()
            .with_title("RustyBrowser")
            .with_decorations(false)
            .with_inner_size(LogicalSize::new(1200.0, 800.0))
            .with_min_inner_size(LogicalSize::new(420.0, 300.0))
            .build(&event_loop)?,
    );
    let mut app = App::new(
        window,
        event_loop.create_proxy(),
        store,
        was_corrupt,
        data_dir,
    )?;
    let mut next_check: Option<Instant> = None;
    event_loop.run(move |event, _, flow| {
        match event {
            // Ausserhalb von Downloads schlaeft die Schleife bis zum naechsten Ereignis.
            Event::MainEventsCleared => {
                if next_check.is_some_and(|time| time <= Instant::now()) {
                    app.factory.check_downloads();
                    next_check = None;
                }
                *flow = if app.factory.is_downloading() {
                    ControlFlow::WaitUntil(
                        *next_check.get_or_insert_with(|| Instant::now() + Duration::from_secs(1)),
                    )
                } else {
                    next_check = None;
                    ControlFlow::Wait
                };
            }
            Event::UserEvent(event) => app.handle(event),
            Event::WindowEvent { event, .. } => app.window_event(event),
            _ => {}
        }
        if app.quit {
            *flow = ControlFlow::Exit;
        }
    })
}

impl App {
    fn new(
        window: Rc<Window>,
        proxy: EventLoopProxy<AppEvent>,
        store: Store,
        was_corrupt: bool,
        data_dir: PathBuf,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        paint_background(&window);
        let tabs = store
            .load_session()
            .map_or_else(TabList::new, TabList::restore);
        let mut context = WebContext::new(Some(data_dir.join("WebView2")));
        let bounds = Rect {
            position: LogicalPosition::new(0.0, RESIZE_EDGE).into(),
            size: Size::new(1200.0, CHROME_HEIGHT).into(),
        };
        let (chrome, factory) = webview::build_chrome(&window, &mut context, &proxy, bounds)?;
        let mut app = Self {
            views: HashMap::new(),
            parked: Vec::new(),
            chrome,
            chrome_ready: false,
            chrome_focused: false,
            factory,
            store,
            tabs,
            download_ids: HashMap::new(),
            unseen_downloads: false,
            notice: was_corrupt.then(|| {
                "Die Browserdaten waren beschädigt. Eine Kopie wurde aufbewahrt.".to_string()
            }),
            fullscreen: None,
            shown: None,
            quit: false,
            _context: context,
            window,
        };
        app.show_active();
        Ok(app)
    }

    fn window_event(&mut self, event: WindowEvent) {
        // Nach dem Beenden kommen noch gepufferte Ereignisse an.
        if self.quit {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.request_quit(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.layout();
                self.push_state();
            }
            WindowEvent::Moved(_) => {
                // Sonst klappen Auswahllisten an der alten Stelle auf.
                for view in self
                    .views
                    .values()
                    .map(|v| &v.webview)
                    .chain([&self.chrome])
                {
                    let _ = unsafe { view.controller().NotifyParentWindowPositionChanged() };
                }
            }
            WindowEvent::Focused(true) => self.focus(),
            WindowEvent::ThemeChanged(_) => paint_background(&self.window),
            _ => {}
        }
    }

    fn handle(&mut self, event: AppEvent) {
        if self.quit {
            return;
        }
        match event {
            AppEvent::Ui(view, message) => self.message(view, message),
            AppEvent::Shortcut(shortcut) => self.shortcut(shortcut),
            AppEvent::GotFocus(view) => {
                self.chrome_focused = view == CHROME;
                if !self.chrome_focused && self.chrome_ready {
                    // Eine angefangene Eingabe darf die echte Adresse nicht verdecken.
                    let _ = self.chrome.evaluate_script("window.resetAddress()");
                }
                return;
            }
            AppEvent::ShowWindow => {
                self.window.set_minimized(false);
                self.window.set_focus();
            }
            AppEvent::EngineExited => {
                self.save_session();
                self.quit = true;
                crate::message_box(
                    Some(self.window.hwnd()),
                    "Die Browser-Engine wurde unerwartet beendet. Starte RustyBrowser neu, \
                     deine Tabs sind gespeichert.",
                );
            }
            AppEvent::Refresh => {}
            AppEvent::TitleChanged(view, title) => {
                let Some(tab) = self.tab_of(view) else { return };
                if let Some((id, _)) = &self.views[&tab].visit {
                    self.store.set_visit_title(*id, &title).unwrap_or_default();
                }
                if let Some(tab) = self.tabs.get_mut(tab) {
                    tab.title = title;
                }
                self.save_session();
            }
            AppEvent::UrlChanged(view, url) => {
                let Some(tab) = self.tab_of(view) else { return };
                let view = self.view_mut(tab);
                view.committed = true;
                // Der naechste Titel gehoert schon zur neuen Seite.
                if view
                    .visit
                    .as_ref()
                    .is_some_and(|(_, last)| last != without_fragment(&url))
                {
                    view.visit = None;
                }
                if let Some(tab) = self.tabs.get_mut(tab) {
                    tab.page = Page::Web(url);
                }
                self.save_session();
            }
            AppEvent::Loading(view, loading) => {
                let Some(tab) = self.tab_of(view) else { return };
                self.view_mut(tab).loading = loading;
            }
            AppEvent::Visited(view) => {
                let Some(tab) = self.tab_of(view) else { return };
                self.record_visit(tab);
            }
            AppEvent::Fullscreen(view, on) => {
                if on && self.active_view().is_some_and(|v| v.id == view) {
                    self.fullscreen = Some(view);
                    self.window
                        .set_fullscreen(Some(Fullscreen::Borderless(None)));
                    self.layout();
                } else if !on && self.fullscreen == Some(view) {
                    self.leave_fullscreen();
                }
            }
            AppEvent::Crashed(CHROME) => {
                let _ = self.chrome.reload();
                return;
            }
            AppEvent::Crashed(view) => {
                let Some(tab) = self.tab_of(view) else { return };
                self.view_mut(tab).loading = false;
                if let Some(tab) = self.tabs.get_mut(tab) {
                    tab.crashed = true;
                }
                if self.fullscreen == Some(view) {
                    self.leave_fullscreen();
                }
                self.layout();
            }
            AppEvent::PageClosed(view) => {
                let Some(tab) = self.tab_of(view) else { return };
                self.close_tab(tab);
            }
            AppEvent::Popup { opener, view } => {
                let webview = self.factory.popups.borrow_mut().remove(&view);
                let (Some(webview), Some(opener)) = (webview, self.tab_of(opener)) else {
                    return;
                };
                // Nur in den Vordergrund, wenn der Nutzer noch auf der Seite ist.
                let activate = self.tabs.active().id == opener;
                // Bis die Seite da ist, kann der Ursprung den Inhalt bestimmen.
                // Ihre Adresse steht deshalb erst mit `UrlChanged` in der Leiste.
                let blank = Page::Web("about:blank".into());
                let tab = self.tabs.open_from(opener, blank, activate);
                if let Some(tab) = self.tabs.get_mut(tab) {
                    tab.loaded = true;
                }
                self.views.insert(tab, View::new((view, webview)));
                self.tabs_changed();
            }
            AppEvent::DownloadStarted { view, url, path } => {
                let url: String = url.chars().take(2000).collect();
                match self.store.add_download(&url, &path.to_string_lossy()) {
                    Ok(id) => {
                        self.download_ids.insert(path, id);
                    }
                    Err(error) => self.report(&error),
                }
                self.push_page();
                // Ein Tab, der nur fuer den Download aufging, bliebe leer.
                if let Some(tab) = self.tab_of(view)
                    && !self.views[&tab].committed
                    && self.tabs.iter().count() > 1
                {
                    self.close_tab(tab);
                }
            }
            AppEvent::DownloadFinished { path, ok } => {
                if let Some(id) = self.download_ids.remove(&path)
                    && let Err(error) = self.store.finish_download(id, ok)
                {
                    self.report(&error);
                }
                if !ok {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    self.notify(format!("Download fehlgeschlagen: {name}"));
                }
                self.unseen_downloads =
                    self.tabs.active().page != Page::Internal(InternalPage::Downloads);
                let factory = self.factory.clone();
                self.parked.retain(|v| factory.has_downloads(v.id));
                self.push_page();
            }
        }
        self.push_state();
    }

    fn message(&mut self, view: ViewId, message: UiMessage) {
        match message {
            UiMessage::Ready if view == CHROME => {
                self.chrome_ready = true;
                self.push_state();
                if self.tabs.active().page == Page::Internal(InternalPage::Start) {
                    self.focus_address();
                } else {
                    self.focus();
                }
            }
            UiMessage::Ready => self.push_page(),
            UiMessage::Navigate { input } => {
                if let Some(url) = address::parse(&input, self.store.search_engine()) {
                    self.navigate(&url);
                }
            }
            UiMessage::OpenUrl { url } => self.navigate(&url),
            UiMessage::NewTab => self.shortcut(Shortcut::NewTab),
            UiMessage::CloseTab { id } => self.close_tab(id),
            UiMessage::ActivateTab { id } => {
                self.tabs.activate(id);
                self.tabs_changed();
            }
            UiMessage::Back => self.shortcut(Shortcut::Back),
            UiMessage::Forward => self.shortcut(Shortcut::Forward),
            UiMessage::Reload => self.shortcut(Shortcut::Reload),
            UiMessage::ToggleBookmark => self.shortcut(Shortcut::ToggleBookmark),
            UiMessage::OpenMenu => self.open_menu(),
            UiMessage::OpenDownloads => self.open_internal(InternalPage::Downloads),
            UiMessage::DismissNotice => {
                self.notice = None;
                self.layout();
            }
            UiMessage::DragWindow => {
                let _ = self.window.drag_window();
            }
            UiMessage::Minimize => self.window.set_minimized(true),
            UiMessage::ToggleMaximize => self.window.set_maximized(!self.window.is_maximized()),
            UiMessage::CloseWindow => self.request_quit(),
            UiMessage::RemoveBookmark { url } => {
                if self.store.is_bookmarked(&url).unwrap_or(false) {
                    let result = self.store.toggle_bookmark(&url, "");
                    self.check(result);
                }
                self.push_page();
            }
            UiMessage::SearchHistory { query } => {
                if let Some(tab) = self.tab_of(view) {
                    self.view_mut(tab).query = query;
                }
                self.push_page();
            }
            UiMessage::DeleteVisit { id } => {
                let result = self.store.delete_visit(id);
                self.check(result);
                self.push_page();
            }
            UiMessage::ClearHistory => {
                let result = self.store.clear_history();
                self.check(result);
                self.push_page();
            }
            UiMessage::ShowDownload { id } => self.show_download(id),
            UiMessage::SetSearchEngine { engine } => {
                let result = self.store.set_search_engine(engine);
                self.check(result);
                self.push_page();
            }
            UiMessage::ClearBrowsingData => match self.chrome.clear_all_browsing_data() {
                Ok(()) => self.notify("Cookies und Cache werden gelöscht.".into()),
                Err(error) => self.report(&error),
            },
        }
    }

    fn shortcut(&mut self, shortcut: Shortcut) {
        match shortcut {
            Shortcut::NewTab => {
                self.tabs.open(Page::Internal(InternalPage::Start), true);
                self.tabs_changed();
            }
            Shortcut::CloseTab => self.close_tab(self.tabs.active().id),
            Shortcut::ReopenTab => {
                if self.tabs.reopen().is_some() {
                    self.tabs_changed();
                }
            }
            Shortcut::NextTab => {
                self.tabs.next();
                self.tabs_changed();
            }
            Shortcut::PreviousTab => {
                self.tabs.previous();
                self.tabs_changed();
            }
            Shortcut::FocusAddress => self.focus_address(),
            Shortcut::Reload => {
                if self.tabs.active().crashed {
                    self.rebuild_active();
                } else if let Some(view) = self.active_view() {
                    let _ = view.webview.reload();
                }
            }
            Shortcut::Back => {
                if let Some(view) = self.active_view() {
                    let _ = view.webview.go_back();
                }
            }
            Shortcut::Forward => {
                if let Some(view) = self.active_view() {
                    let _ = view.webview.go_forward();
                }
            }
            Shortcut::ToggleBookmark => {
                let tab = self.tabs.active();
                if let Page::Web(url) = &tab.page
                    && is_web(url)
                {
                    let title = if tab.title.is_empty() {
                        url
                    } else {
                        &tab.title
                    };
                    let result = self.store.toggle_bookmark(url, title);
                    self.check(result);
                }
            }
            Shortcut::History => self.open_internal(InternalPage::History),
            Shortcut::Downloads => self.open_internal(InternalPage::Downloads),
        }
    }

    // ---- Tabs ----

    fn navigate(&mut self, url: &str) {
        let tab = self.tabs.active();
        let id = tab.id;
        let reuse = matches!(tab.page, Page::Web(_)) && !tab.crashed;
        if reuse && let Some(view) = self.views.get(&id) {
            let _ = view.webview.load_url(url);
        } else {
            if let Some(tab) = self.tabs.get_mut(id) {
                tab.page = Page::Web(url.to_string());
                tab.title = String::new();
            }
            self.rebuild_active();
        }
        self.chrome_focused = false;
        self.focus();
    }

    fn open_internal(&mut self, page: InternalPage) {
        let existing = self
            .tabs
            .iter()
            .find(|t| t.page == Page::Internal(page))
            .map(|t| t.id);
        let active = self.tabs.active();
        if let Some(id) = existing {
            self.tabs.activate(id);
        } else if active.page == Page::Internal(InternalPage::Start) {
            let id = active.id;
            if let Some(tab) = self.tabs.get_mut(id) {
                tab.page = Page::Internal(page);
            }
            self.drop_view(id);
        } else {
            self.tabs.open(Page::Internal(page), true);
        }
        if page == InternalPage::Downloads {
            self.unseen_downloads = false;
        }
        self.tabs_changed();
    }

    fn close_tab(&mut self, id: TabId) {
        match self.tabs.close(id) {
            CloseResult::NotFound => {}
            CloseResult::LastClosed => {
                if self.confirm_quit() {
                    let result = self.store.save_session(&TabList::new().session());
                    self.check(result);
                    self.quit = true;
                }
            }
            CloseResult::Closed => {
                self.drop_view(id);
                self.tabs_changed();
            }
        }
    }

    /// Entfernt die Ansicht eines Tabs. Laufende Downloads halten sie im Hintergrund.
    fn drop_view(&mut self, id: TabId) {
        let Some(view) = self.views.remove(&id) else {
            return;
        };
        if self.shown == Some(id) {
            self.shown = None;
        }
        if self.fullscreen == Some(view.id) {
            self.leave_fullscreen();
        }
        if self.factory.has_downloads(view.id) {
            let _ = view.webview.set_visible(false);
            let _ = view.webview.load_url("about:blank");
            self.parked.push(view);
        }
    }

    fn rebuild_active(&mut self) {
        let id = self.tabs.active().id;
        self.drop_view(id);
        self.show_active();
    }

    fn tabs_changed(&mut self) {
        self.save_session();
        self.show_active();
    }

    /// Zeigt den aktiven Tab und legt seine Ansicht bei Bedarf an.
    fn show_active(&mut self) {
        let id = self.tabs.active().id;
        if let Some(view) = self.fullscreen
            && self.tab_of(view) != Some(id)
        {
            if let Some(tab) = self.tab_of(view) {
                let _ = self.views[&tab]
                    .webview
                    .evaluate_script("document.exitFullscreen()");
            }
            self.leave_fullscreen();
        }
        self.layout();
        if !self.views.contains_key(&id) {
            let built = match &self.tabs.active().page {
                Page::Web(url) => self.factory.build_web(Some(url)),
                Page::Internal(page) => self.factory.build_internal(path(*page)),
            };
            match built {
                Ok(view) => {
                    self.views.insert(id, View::new(view));
                    if let Some(tab) = self.tabs.get_mut(id) {
                        tab.loaded = true;
                        tab.crashed = false;
                    }
                }
                Err(error) => self.report(&error),
            }
        }
        // Erst zeigen, dann verstecken: So blitzt der Hintergrund nicht auf.
        if let Some(view) = self.views.get(&id) {
            let _ = view.webview.set_visible(true);
        }
        for (tab, view) in &self.views {
            if *tab != id {
                let _ = view.webview.set_visible(false);
            }
        }
        self.layout();
        self.push_page();
        if self.shown.replace(id) == Some(id) {
            return;
        }
        if self.tabs.active().page == Page::Internal(InternalPage::Start) {
            self.focus_address();
        } else {
            self.chrome_focused = false;
            self.focus();
        }
    }

    fn record_visit(&mut self, tab: TabId) {
        let Some((url, title)) = self.tabs.iter().find(|t| t.id == tab).and_then(|t| {
            let Page::Web(url) = &t.page else { return None };
            Some((url.clone(), t.title.clone()))
        }) else {
            return;
        };
        let page = without_fragment(&url).to_string();
        let same = self.views[&tab]
            .visit
            .as_ref()
            .is_some_and(|(_, last)| *last == page);
        if !is_web(&url) || same {
            return;
        }
        match self.store.add_visit(&url, &title) {
            Ok(id) => self.view_mut(tab).visit = Some((id, page)),
            Err(error) => self.report(&error),
        }
    }

    fn save_session(&mut self) {
        let result = self.store.save_session(&self.tabs.session());
        self.check(result);
    }

    // ---- Fenster ----

    fn layout(&self) {
        let size = self
            .window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor());
        let full = self.fullscreen.is_some();
        let edge = if full || self.window.is_maximized() {
            0.0
        } else {
            RESIZE_EDGE
        };
        let chrome = CHROME_HEIGHT
            + if self.notice_state().is_some() {
                NOTICE_HEIGHT
            } else {
                0.0
            };
        let top = if full { 0.0 } else { edge + chrome };
        let rect = |y: f64, height: f64| Rect {
            position: LogicalPosition::new(0.0, y).into(),
            size: Size::new(size.width, height.max(0.0)).into(),
        };
        let content = rect(top, size.height - top);
        self.factory.bounds.set(content);
        let _ = self.chrome.set_visible(!full);
        let _ = self.chrome.set_bounds(rect(edge, chrome));
        for view in self.views.values() {
            let _ = view.webview.set_bounds(content);
        }
    }

    fn leave_fullscreen(&mut self) {
        self.fullscreen = None;
        self.window.set_fullscreen(None);
        self.layout();
    }

    /// Gibt den Fokus dorthin, wo er zuletzt war.
    fn focus(&self) {
        if self.chrome_focused && self.fullscreen.is_none() {
            let _ = self.chrome.focus();
        } else if let Some(view) = self.active_view() {
            let _ = view.webview.focus();
        }
    }

    fn focus_address(&mut self) {
        self.chrome_focused = true;
        let _ = self.chrome.focus();
        if self.chrome_ready {
            let _ = self.chrome.evaluate_script("window.focusAddress()");
        }
    }

    fn open_menu(&mut self) {
        const ITEMS: [(&str, InternalPage); 4] = [
            ("Lesezeichen", InternalPage::Bookmarks),
            ("Verlauf\tStrg+H", InternalPage::History),
            ("Downloads\tStrg+J", InternalPage::Downloads),
            ("Einstellungen", InternalPage::Settings),
        ];
        let menu = Menu::new();
        let items = ITEMS.map(|(text, page)| (MenuItem::new(text, true, None), page));
        for (item, _) in &items {
            if let Err(error) = menu.append(item) {
                return self.report(&error);
            }
        }
        let width = self
            .window
            .inner_size()
            .to_logical::<f64>(self.window.scale_factor())
            .width;
        let position = muda::dpi::LogicalPosition::new((width - 230.0).max(0.0), CHROME_HEIGHT);
        // Wartet, bis das Menue zu ist. Die Auswahl liegt danach in der Warteschlange.
        unsafe { menu.show_context_menu_for_hwnd(self.window.hwnd(), Some(position.into())) };
        if let Ok(event) = MenuEvent::receiver().try_recv()
            && let Some((_, page)) = items.iter().find(|(item, _)| *item.id() == event.id)
        {
            self.open_internal(*page);
        }
    }

    fn request_quit(&mut self) {
        if self.confirm_quit() {
            self.save_session();
            self.quit = true;
        }
    }

    fn confirm_quit(&self) -> bool {
        !self.factory.is_downloading()
            || crate::confirm_box(
                self.window.hwnd(),
                "Es laufen noch Downloads. Trotzdem beenden und abbrechen?",
            )
    }

    fn show_download(&mut self, id: i64) {
        let downloads = self.store.downloads().unwrap_or_default();
        let Some(download) = downloads.into_iter().find(|d| d.id == id) else {
            return;
        };
        if !PathBuf::from(&download.path).exists() {
            return self.notify("Die Datei liegt nicht mehr im Ordner.".into());
        }
        // Zeigt die Datei nur an. Der Explorer verlangt genau diese Schreibweise.
        let result = std::process::Command::new("explorer.exe")
            .raw_arg(format!("/select,\"{}\"", download.path))
            .spawn();
        if let Err(error) = result {
            self.report(&error);
        }
    }

    // ---- Oberflaeche ----

    fn notify(&mut self, text: String) {
        self.notice = Some(text);
        self.layout();
    }

    fn report(&mut self, error: &dyn std::fmt::Display) {
        self.notify(format!("Fehler: {error}"));
    }

    fn check<T, E: std::fmt::Display>(&mut self, result: Result<T, E>) {
        if let Err(error) = result {
            self.report(&error);
        }
    }

    fn notice_state(&self) -> Option<Value> {
        if self.tabs.active().crashed {
            Some(json!({ "text": "Dieser Tab ist abgestürzt.", "reload": true }))
        } else {
            let text = self.notice.as_ref()?;
            Some(json!({ "text": text, "reload": false }))
        }
    }

    fn push_state(&self) {
        if !self.chrome_ready {
            return;
        }
        let active = self.tabs.active();
        let view = self.active_view();
        let url = match &active.page {
            Page::Web(url) => url.as_str(),
            Page::Internal(_) => "",
        };
        let tabs: Vec<Value> = self
            .tabs
            .iter()
            .map(|t| {
                json!({
                    "id": t.id,
                    "title": title(&t.page, &t.title),
                    "loading": self.views.get(&t.id).is_some_and(|v| v.loading),
                })
            })
            .collect();
        let downloads = if self.factory.is_downloading() {
            "running"
        } else if self.unseen_downloads {
            "done"
        } else {
            ""
        };
        let state = json!({
            "tabs": tabs,
            "active": active.id,
            "address": url,
            "loading": view.is_some_and(|v| v.loading),
            "insecure": address::is_insecure(url),
            "can_bookmark": is_web(url),
            "bookmarked": self.store.is_bookmarked(url).unwrap_or(false),
            "can_back": view.is_some_and(|v| v.webview.can_go_back().unwrap_or(false)),
            "can_forward": view.is_some_and(|v| v.webview.can_go_forward().unwrap_or(false)),
            "maximized": self.window.is_maximized(),
            "downloads": downloads,
            "notice": self.notice_state(),
        });
        let _ = self
            .chrome
            .evaluate_script(&format!("window.setState({state})"));
        self.window.set_title(&format!(
            "{} - RustyBrowser",
            title(&active.page, &active.title)
        ));
    }

    /// Schickt der sichtbaren internen Seite ihre Daten.
    fn push_page(&self) {
        let (Page::Internal(page), Some(view)) = (&self.tabs.active().page, self.active_view())
        else {
            return;
        };
        let data = match page {
            InternalPage::Start | InternalPage::Bookmarks => {
                json!({ "bookmarks": self.store.bookmarks().unwrap_or_default() })
            }
            InternalPage::History => json!({
                "visits": self.store.history(&view.query, HISTORY_LIMIT).unwrap_or_default(),
                "query": view.query,
            }),
            InternalPage::Downloads => {
                let items: Vec<Value> = self
                    .store
                    .downloads()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|d| {
                        let path = PathBuf::from(&d.path);
                        json!({
                            "id": d.id,
                            "name": path.file_name().unwrap_or_default().to_string_lossy(),
                            "host": address::host(&d.url).unwrap_or_default(),
                            "state": d.state,
                            "exists": d.state == DownloadState::Done && path.exists(),
                        })
                    })
                    .collect();
                json!({ "downloads": items })
            }
            InternalPage::Settings => json!({ "engine": self.store.search_engine() }),
        };
        // Vor `Ready` gibt es die Funktion noch nicht.
        let _ = view
            .webview
            .evaluate_script(&format!("window.setPage && window.setPage({data})"));
    }

    // ---- Nachschlagen ----

    fn active_view(&self) -> Option<&View> {
        self.views.get(&self.tabs.active().id)
    }

    fn tab_of(&self, view: ViewId) -> Option<TabId> {
        self.views
            .iter()
            .find_map(|(tab, v)| (v.id == view).then_some(*tab))
    }

    /// Nur mit einem Tab aus `tab_of` aufrufen.
    fn view_mut(&mut self, tab: TabId) -> &mut View {
        self.views
            .get_mut(&tab)
            .expect("tab_of liefert nur geladene Tabs")
    }
}

fn without_fragment(url: &str) -> &str {
    url.split('#').next().unwrap_or_default()
}

fn is_web(url: &str) -> bool {
    url.starts_with("http://") || url.starts_with("https://")
}

fn path(page: InternalPage) -> &'static str {
    match page {
        InternalPage::Start => "start",
        InternalPage::Bookmarks => "bookmarks",
        InternalPage::History => "history",
        InternalPage::Downloads => "downloads",
        InternalPage::Settings => "settings",
    }
}

fn title<'a>(page: &'a Page, title: &'a str) -> &'a str {
    match page {
        Page::Internal(InternalPage::Start) => "Neuer Tab",
        Page::Internal(InternalPage::Bookmarks) => "Lesezeichen",
        Page::Internal(InternalPage::History) => "Verlauf",
        Page::Internal(InternalPage::Downloads) => "Downloads",
        Page::Internal(InternalPage::Settings) => "Einstellungen",
        Page::Web(url) if title.is_empty() => url,
        Page::Web(_) => title,
    }
}

/// Gleiche Farbe wie die Tab-Zeile (`--strip` in `chrome.css`).
fn paint_background(window: &Window) {
    window.set_background_color(Some(match window.theme() {
        Theme::Dark => (0x1c, 0x1b, 0x1a, 255),
        _ => (0xe4, 0xe1, 0xdd, 255),
    }));
}
