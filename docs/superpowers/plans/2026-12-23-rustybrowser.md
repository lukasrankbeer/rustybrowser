# RustyBrowser Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ein einfacher Windows-Browser in Rust für das tägliche Surfen: Tabs, Adressleiste mit Suche, Lesezeichen, Verlauf, Downloads.

**Architecture:** Ein `tao`-Fenster enthält eine `wry`-Webansicht für die Leiste und je geladenem Tab eine weitere. Der gültige Zustand liegt nur in Rust. Reine Logik liegt in einer Bibliothek und ist ohne Fenster testbar.

**Tech Stack:** Rust (mindestens 1.92), `wry` 0.58.2, `tao` 0.38.0, `webview2-com` 0.39, `windows` 0.62, `muda` (Menü), `rusqlite` mit `bundled`, `url`, `serde`, `serde_json`, `dirs`; `tempfile` nur für Tests.

**Spec:** `docs/superpowers/specs/2026-12-23-rustybrowser-design.md`

## Global Constraints

- Nur Windows 11. Kein Konto, keine eigene Telemetrie.
- Daten unter `%LOCALAPPDATA%\RustyBrowser`. Die Umgebungsvariable `RUSTYBROWSER_DATA_DIR` ersetzt den Ordner bei Entwicklung und Tests.
- SmartScreen bleibt an. `wry` schaltet es standardmäßig **aus** (`msSmartScreenProtection` in `--disable-features`). Deshalb setzt jede Webansicht `with_additional_browser_args("--disable-features=msWebOOUI,msPdfOOUI")`. Alle Ansichten brauchen identische Argumente, weil sie den Datenordner teilen.
- `with_ipc_handler` und `with_custom_protocol` nur bei Leiste und internen Seiten, nie bei Webseiten.
- Texte von Webseiten in der Oberfläche nur per `textContent`, nie per `innerHTML`.
- Oberfläche auf Deutsch, hell oder dunkel nach Windows.
- Nicht bauen: Passwortspeicher, Werbeblocker, Erweiterungen, Vorschläge beim Tippen, Import, privater Modus, Installer.
- Commits enden mit `Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>`. Es wird nichts gepusht.

## Review Focus

1. Zahl oder Dateiname in der Adressleiste (`3.14`): Suche, nicht die IP-Adresse `3.0.0.14`. → Task 2
2. Zwei gleichzeitige Downloads mit demselben Namen: zwei Dateien, nichts überschrieben. → Task 5
3. Zweiter Programmstart: vorhandenes Fenster kommt nach vorn, die Sitzung bleibt unversehrt. → Task 6
4. Webseite mit HTML im Titel (`<img src=x onerror=…>`): erscheint als Text. → Task 7
5. Beschädigte gespeicherte Sitzung: der Browser startet mit einer Startseite, Lesezeichen bleiben erhalten. → Task 4

## Dateien

| Datei | Aufgabe |
|---|---|
| `src/lib.rs` | bindet die reinen Module ein |
| `src/address.rs` | Eingabe zu Adresse oder Suche |
| `src/tabs.rs` | Tab-Liste und Sitzung |
| `src/store.rs` | SQLite |
| `src/messages.rs` | Nachrichten der Oberfläche prüfen |
| `src/downloads.rs` | freie Dateinamen |
| `src/main.rs` | Start, Einzelinstanz, Fehlermeldung ohne WebView2 |
| `src/app.rs` | Fenster, Ereignisschleife, Zustand |
| `src/webview.rs` | Webansichten und WebView2-Ereignisse |
| `ui/chrome.{html,css,js}` | Leiste |
| `ui/pages.{html,css,js}` | Startseite, Lesezeichen, Verlauf, Downloads, Einstellungen |
| `examples/spike.rs` | Prototyp, wird nach Task 1 gelöscht |

---

### Task 1: Einrichtung und Prototyp

**Files:** Create: `Cargo.toml`, `.gitignore`, `src/lib.rs`, `src/main.rs`, `examples/spike.rs`

**Interfaces:** Produces: ein baubares Paket `rustybrowser` und belegte Antworten auf die fünf Fragen unten.

- [ ] **Step 1:** Nach Zustimmung des Nutzers `rustup-init.exe` von `https://static.rust-lang.org/rustup/dist/x86_64-pc-windows-msvc/rustup-init.exe` laden (`winget` fehlt auf dem PC), die Prüfsumme mit der Datei `rustup-init.exe.sha256` daneben vergleichen und mit `-y --profile default` installieren. Prüfen: `cargo --version` meldet mindestens 1.92.
- [ ] **Step 2:** `git init`, `cargo init --name rustybrowser`, Abhängigkeiten eintragen, `/target` ignorieren. Prüfen: `cargo build` endet ohne Fehler.
- [ ] **Step 3:** `examples/spike.rs`: rahmenloses Fenster, Leiste mit 80 logischen Pixeln Höhe, zwei Tabs über `build_as_child`, Rand von 5 Pixeln zum Ändern der Größe (0 bei maximiertem Fenster).
- [ ] **Step 4:** Im laufenden Prototyp prüfen und Ergebnis notieren:

| Frage | Bestanden, wenn | Ersatz bei Fehlschlag |
|---|---|---|
| Tabs | Umschalten und Größe ändern ohne Reste oder Flackern | Design mit dem Nutzer anpassen |
| Tastenkürzel | `AcceleratorKeyPressed` meldet Strg+T bei Fokus in der Seite | Design mit dem Nutzer anpassen |
| Neues Fenster | `NewWindowResponse::Create` mit `with_environment(opener.environment)`; eine lokale Testseite erreicht `window.opener.postMessage` ohne Hänger | `NewWindowRequested` direkt mit `GetDeferral` über `webview2-com` |
| Vollbild | `ContainsFullScreenElementChanged` feuert, Video füllt den Bildschirm | Design mit dem Nutzer anpassen |
| SmartScreen | Prozessargumente enthalten `msSmartScreenProtection` nicht, `IsReputationCheckingRequired` ist `true` | Einstellung über `ICoreWebView2Settings8` setzen |

- [ ] **Step 5:** Ergebnis dem Nutzer berichten. Bei „Design anpassen“ anhalten. Sonst `examples/spike.rs` löschen.
- [ ] **Step 6:** Commit: `chore: set up project`, einschließlich Design und Plan.

---

### Task 2: Adressleiste

**Files:** Create und Test: `src/address.rs`

**Interfaces:** Produces:
- `enum SearchEngine { DuckDuckGo, Google, Bing, Startpage }`, `Default` = `DuckDuckGo`, serde
- `fn parse(input: &str, engine: SearchEngine) -> Option<String>`
- `fn is_insecure(url: &str) -> bool`

- [ ] **Step 1:** Tests schreiben, mit `p(x) = parse(x, DuckDuckGo)`:

```rust
assert_eq!(p("   "), None);
assert_eq!(p(" https://example.com/a ").unwrap(), "https://example.com/a");
assert_eq!(p("localhost:3000/x").unwrap(), "http://localhost:3000/x");
assert_eq!(p("192.168.0.1").unwrap(), "http://192.168.0.1/");
assert_eq!(p("[::1]:8080").unwrap(), "http://[::1]:8080/");
assert_eq!(p("example.com:8080/a?b=1").unwrap(), "https://example.com:8080/a?b=1");
assert_eq!(p("münchen.de").unwrap(), "https://xn--mnchen-3ya.de/");
assert_eq!(p("rust & c++").unwrap(), "https://duckduckgo.com/?q=rust+%26+c%2B%2B");
for s in ["3.14", "javascript:alert(1)", "data:text/html,x", "file:///C:/x",
          "a@example.com", "http://", "rust"] {
    assert!(p(s).unwrap().starts_with("https://duckduckgo.com/?q="), "{s}");
}
assert!(is_insecure("http://example.com/"));
assert!(!is_insecure("https://example.com/"));
```

Dazu je eine Prüfung für `https://www.google.com/search?q=`, `https://www.bing.com/search?q=` und `https://www.startpage.com/sp/search?query=`.
- [ ] **Step 2:** `cargo test address` → schlägt fehl.
- [ ] **Step 3:** Umsetzen. IPv4 nur bei genau vier Zahlen von 0 bis 255. Domain heißt: mindestens ein Punkt, gültige Teile, Endung mit mindestens zwei Buchstaben oder `xn--`.
- [ ] **Step 4:** `cargo test address` → bestanden.
- [ ] **Step 5:** Commit: `feat: parse address bar input`

---

### Task 3: Tab-Logik

**Files:** Create und Test: `src/tabs.rs`

**Interfaces:** Produces:
- `struct TabId(pub u64)`; `enum InternalPage { Start, Bookmarks, History, Downloads, Settings }`
- `enum Page { Web(String), Internal(InternalPage) }`
- `struct Tab { id: TabId, page: Page, title: String, loaded: bool, crashed: bool }`
- `struct Session { pages: Vec<(Page, String)>, active: usize }`, serde
- `TabList`: `new()`, `restore(Session)`, `session() -> Session`, `open(Page, activate: bool) -> TabId`, `close(TabId) -> CloseResult`, `reopen() -> Option<TabId>`, `activate(TabId)`, `next()`, `previous()`, `active() -> &Tab`, `get_mut(TabId) -> Option<&mut Tab>`, `iter()`
- `enum CloseResult { Closed, LastClosed, NotFound }`

- [ ] **Step 1:** Tests schreiben:
  - `new_has_one_active_start_page`
  - `open_inserts_right_of_active`
  - `closing_active_selects_right_then_left`: bei A, B, C mit aktivem B wird C aktiv, danach A
  - `closing_last_returns_last_closed`
  - `closing_unknown_id_returns_not_found`
  - `next_and_previous_wrap_around`
  - `reopen_restores_page_and_is_none_when_empty`
  - `restore_keeps_order_and_marks_all_unloaded`
  - `restore_with_empty_or_invalid_active_is_safe`: leere Liste ergibt eine Startseite, zu großer Index den letzten Tab
- [ ] **Step 2:** `cargo test tabs` → schlägt fehl.
- [ ] **Step 3:** Umsetzen. IDs werden nie wiederverwendet.
- [ ] **Step 4:** `cargo test tabs` → bestanden.
- [ ] **Step 5:** Commit: `feat: add tab model`

---

### Task 4: Speicher

**Files:** Create und Test: `src/store.rs`

**Interfaces:**
- Consumes: `Session`, `SearchEngine`
- Produces:
  - `fn data_dir() -> PathBuf`
  - `Store::open(dir: &Path) -> Result<(Store, bool)>`; `true` heißt: beschädigte Datei wurde zur Seite gelegt
  - `Bookmark { url, title }`, `Visit { id: i64, url, title, visited_at: i64 }`, `Download { id: i64, url, path, state: DownloadState }`
  - `enum DownloadState { Running, Done, Failed }`
  - `toggle_bookmark(&url, &title) -> Result<bool>`, `is_bookmarked`, `bookmarks`
  - `add_visit(&url, &title) -> Result<i64>`, `set_visit_title(id, &title)`, `history(query: &str, limit: u32)`, `delete_visit(id)`, `clear_history()`
  - `add_download(&url, &path) -> Result<i64>`, `finish_download(id, ok: bool)`, `downloads()`
  - `save_session(&Session)`, `load_session() -> Option<Session>`, `search_engine()`, `set_search_engine(SearchEngine)`

- [ ] **Step 1:** Tests mit `tempfile::tempdir()` schreiben:
  - `bookmark_toggles_on_and_off`
  - `history_is_newest_first_and_searches_title_and_url`
  - `history_search_treats_percent_and_underscore_literally`
  - `delete_one_and_clear_all_visits`
  - `running_downloads_become_failed_on_reopen`
  - `data_survives_reopen`
  - `invalid_session_json_returns_none_and_keeps_bookmarks`
  - `corrupt_file_is_kept_as_copy`: `browser.db` enthält Müll; danach ist das Flag `true`, der Speicher leer und eine Datei `browser.db.corrupt-<Unixzeit>` hat den alten Inhalt
- [ ] **Step 2:** `cargo test store` → schlägt fehl.
- [ ] **Step 3:** Umsetzen: Datei `browser.db`, WAL-Modus, `PRAGMA user_version = 1`, SQL nur mit Parametern. Nur „keine Datenbank“ oder „beschädigt“ legt die Datei zur Seite; eine gesperrte Datei ist ein normaler Fehler.
- [ ] **Step 4:** `cargo test store` → bestanden.
- [ ] **Step 5:** Commit: `feat: persist browser data`

---

### Task 5: Nachrichten und Dateinamen

**Files:** Create und Test: `src/messages.rs`, `src/downloads.rs`

**Interfaces:** Produces:
- `enum UiMessage`, serde mit `tag = "type"` und `snake_case`: `Ready`, `Navigate { input }`, `NewTab`, `CloseTab { id }`, `ActivateTab { id }`, `Back`, `Forward`, `Reload`, `ToggleBookmark`, `OpenMenu`, `DragWindow`, `Minimize`, `ToggleMaximize`, `CloseWindow`, `OpenUrl { url }`, `RemoveBookmark { url }`, `SearchHistory { query }`, `DeleteVisit { id }`, `ClearHistory`, `ShowDownload { id }`, `SetSearchEngine { engine }`, `ClearBrowsingData`
- `fn parse_message(sender: &str, body: &str) -> Option<UiMessage>`
- `fn free_path(dir: &Path, name: &str, reserved: &HashSet<PathBuf>) -> PathBuf`

- [ ] **Step 1:** Tests schreiben:
  - gültige Nachricht von `http://rusty.localhost/chrome.html` wird gelesen
  - `None` bei Absender `https://example.com/`, bei `http://rusty.localhost.evil.com/`, bei unbekanntem Typ, bei kaputtem JSON
  - `OpenUrl` lässt nur `http` und `https` zu
  - `free_path`: `a.pdf` → `a (1).pdf`, wenn die Datei existiert, ebenso wenn der Pfad reserviert ist; `a.tar.gz` → `a.tar (1).gz`; `..\..\x.exe` bleibt als `x.exe` im Zielordner; leerer Name → `download`
- [ ] **Step 2:** `cargo test messages` und `cargo test downloads` → schlagen fehl.
- [ ] **Step 3:** Umsetzen. Der Absender wird mit `url` zerlegt und der Host exakt verglichen.
- [ ] **Step 4:** Beide Testläufe → bestanden.
- [ ] **Step 5:** Commit: `feat: validate ui messages and download names`

---

### Task 6: Fenster, Leiste und Surfen

**Files:** Create: `src/app.rs`, `src/webview.rs`, `ui/chrome.html`, `ui/chrome.css`, `ui/chrome.js`. Modify: `src/main.rs`

**Interfaces:**
- Consumes: alles aus Task 2 bis 5
- Produces:
  - `enum AppEvent { Ui(UiMessage), TitleChanged(TabId, String), UrlChanged(TabId, String), Loading(TabId, bool), Shortcut(Shortcut), Fullscreen(TabId, bool), Crashed(TabId), DownloadStarted { url, path }, DownloadFinished { path, ok }, Menu(InternalPage) }`
  - `fn build_chrome(..)`, `fn build_internal(..)`, `fn build_web(..)` in `webview.rs`, alle mit gemeinsamem `WebContext` und `EventLoopProxy<AppEvent>`
  - `App::push_state()` ruft in der Leiste `window.setState(json)` auf: Tabs, aktive ID, Adresse, `loading`, `insecure`, `bookmarked`, `can_back`, `can_forward`

- [ ] **Step 1:** `main.rs`: benannter Mutex für die Einzelinstanz; ein zweiter Start holt das vorhandene Fenster nach vorn und endet. Fehlt WebView2, erscheint ein Meldungsfenster mit dem Text „Die Microsoft Edge WebView2 Runtime fehlt.“
- [ ] **Step 2:** Leiste nach der Skizze im Design: Tab-Zeile, Fensterknöpfe, Navigation, Adressfeld, ☆, ☰. Alle Knöpfe haben `aria-label` und sind per Tastatur erreichbar. Schmale Tabs, danach scrollbare Zeile.
- [ ] **Step 3:** Oberfläche über das Protokoll `rusty` ausliefern, mit der Richtlinie `default-src 'none'; script-src 'self'; style-src 'self'`. Unbekannte Pfade ergeben 404.
- [ ] **Step 4:** Webansichten anlegen, zeigen und verstecken. Wechsel zwischen interner Seite und Webseite legt die Ansicht neu an. Webseiten dürfen `rusty.localhost` nicht öffnen, interne Seiten nichts anderes. `with_hotkeys_zoom(true)` setzen. Adresse über `SourceChanged` verfolgen, damit auch Seiten ohne Neuladen stimmen.
- [ ] **Step 5:** Besuche bei abgeschlossenem Laden speichern, Titel nachtragen. Während der Nutzer tippt, überschreibt `setState` das Adressfeld nicht.
- [ ] **Step 6:** `cargo test` und `cargo clippy --all-targets -- -D warnings` → ohne Fehler.
- [ ] **Step 7:** Im Programm prüfen: Suche, `example.com`, Zurück und Vor, drei Tabs, Maximieren, Größe ändern, zweiter Start.
- [ ] **Step 8:** Commit: `feat: browse with tabs`

---

### Task 7: Interne Seiten und Menü

**Files:** Create: `ui/pages.html`, `ui/pages.css`, `ui/pages.js`. Modify: `src/app.rs`, `src/webview.rs`

**Interfaces:** Consumes: `Store`, `UiMessage`, `InternalPage`. Produces: `App::push_page(TabId)` ruft `window.setPage(json)` auf.

- [ ] **Step 1:** Eine HTML-Datei für fünf Ansichten, gewählt über den Pfad `/start`, `/bookmarks`, `/history`, `/downloads`, `/settings`. Leere Listen haben einen kurzen Hinweistext.
- [ ] **Step 2:** ☰ öffnet ein `muda`-Menü: Lesezeichen, Verlauf, Downloads, Einstellungen.
- [ ] **Step 3:** Einstellungen: Suchmaschine und „Browserdaten löschen“ über `clear_all_browsing_data`. Diese Aktion und „Verlauf löschen“ fragen vorher nach.
- [ ] **Step 4:** Im Programm prüfen: alle Aktionen je Seite; eine lokale Testseite mit dem Titel `<img src=x onerror=alert(1)>` erscheint in Tab, Verlauf und Lesezeichen als Text.
- [ ] **Step 5:** `cargo test` und `clippy` → ohne Fehler. Commit: `feat: add bookmarks, history, downloads and settings pages`

---

### Task 8: Sitzung, Tastenkürzel, neue Fenster

**Files:** Modify: `src/app.rs`, `src/webview.rs`. Create und Test: `src/shortcuts.rs`

**Interfaces:** Produces:
- `enum Shortcut { NewTab, CloseTab, ReopenTab, NextTab, PreviousTab, FocusAddress, Reload, Back, Forward, ToggleBookmark, History, Downloads }`
- `fn shortcut(key: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Shortcut>`

- [ ] **Step 1:** Tests: jedes Kürzel aus der Tabelle im Design trifft genau; Strg+Alt+T und Strg+F ergeben `None`, denn AltGr meldet Strg+Alt und Suchen übernimmt WebView2.
- [ ] **Step 2:** `cargo test shortcuts` → schlägt fehl, danach umsetzen → bestanden.
- [ ] **Step 3:** `AcceleratorKeyPressed` bei allen Ansichten anbinden, auch bei der Leiste. Erkannte Kürzel als behandelt markieren.
- [ ] **Step 4:** Sitzung bei jeder Änderung von Tabs oder Adresse speichern. Beim Start nur den aktiven Tab laden.
- [ ] **Step 5:** Neue Fenster als Tab öffnen, mit dem in Task 1 belegten Weg. `window.close()` der Seite schließt ihren Tab.
- [ ] **Step 6:** Im Programm prüfen: alle Kürzel bei Fokus in der Seite; Programm hart beenden und neu starten, die Tabs sind wieder da; die Testseite für neue Fenster aus Task 1.
- [ ] **Step 7:** Commit: `feat: restore sessions, shortcuts and new windows`

---

### Task 9: Downloads, Vollbild, Fehlerfälle

**Files:** Modify: `src/app.rs`, `src/webview.rs`, `ui/chrome.js`

**Interfaces:** Consumes: `free_path`, `Store`-Downloads, `AppEvent`

- [ ] **Step 1:** Downloads in den Windows-Ordner „Downloads“ leiten. Laufende Pfade bis zum Ende reservieren und Downloads über den Pfad zuordnen, nicht über die Adresse.
- [ ] **Step 2:** „Ordner öffnen“ startet `explorer.exe` mit `/select,` und dem Pfad aus der Datenbank. Dateien werden nie gestartet.
- [ ] **Step 3:** Vollbild: Leiste ausblenden, Fenster füllt den Bildschirm; danach kommt der vorherige Zustand zurück, auch beim Schließen des Tabs.
- [ ] **Step 4:** `ProcessFailed` markiert den Tab als abgestürzt; die Leiste zeigt „Dieser Tab ist abgestürzt.“ mit „Neu laden“, das die Ansicht neu anlegt.
- [ ] **Step 5:** Hinweis nach beschädigter Datenbank: „Die Browserdaten waren beschädigt. Eine Kopie wurde aufbewahrt.“
- [ ] **Step 6:** Im Programm prüfen: zwei gleichzeitige Downloads mit gleichem Namen; abgebrochener Download; Vollbildvideo; `edge://crash` in einem Tab, die anderen laufen weiter. Lässt die Adressleiste `edge:` nicht zu, wird der Absturz im Debug-Build ausgelöst.
- [ ] **Step 7:** Commit: `feat: handle downloads, fullscreen and crashes`

---

### Task 10: Abnahme

**Files:** Create: `README.md`

- [ ] **Step 1:** README auf Deutsch: Zweck, Bauen, Starten, Datenordner, bekannte Grenzen.
- [ ] **Step 2:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `cargo build --release` → alle ohne Fehler.
- [ ] **Step 3:** Mit `target\release\rustybrowser.exe` prüfen: Suche, YouTube, Download, neues Fenster, Neustart mit Tabs, helles und dunkles Design. SmartScreen-Prüfung aus Task 1 wiederholen.
- [ ] **Step 4:** Abschließende Prüfung des gesamten Codes, Befunde beheben, Schritt 2 wiederholen.
- [ ] **Step 5:** Commit: `docs: add readme`. Der Nutzer testet seine Logins selbst.
