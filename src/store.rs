//! Lesezeichen, Verlauf, Downloads, Einstellungen und Sitzung in SQLite.

use crate::{address::SearchEngine, tabs::Session};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Result, params};
use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Visit {
    pub id: i64,
    pub url: String,
    pub title: String,
    /// Unixzeit in Sekunden
    pub visited_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadState {
    Running,
    Done,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Download {
    pub id: i64,
    pub url: String,
    pub path: String,
    pub state: DownloadState,
}

pub struct Store {
    db: Connection,
}

/// Datenordner; `RUSTYBROWSER_DATA_DIR` ersetzt ihn bei Entwicklung und Tests.
pub fn data_dir() -> PathBuf {
    match std::env::var_os("RUSTYBROWSER_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::data_local_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("RustyBrowser"),
    }
}

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS bookmarks (
        url TEXT PRIMARY KEY, title TEXT NOT NULL, added_at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS history (
        id INTEGER PRIMARY KEY, url TEXT NOT NULL, title TEXT NOT NULL,
        visited_at INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS downloads (
        id INTEGER PRIMARY KEY, url TEXT NOT NULL, path TEXT NOT NULL,
        state INTEGER NOT NULL);
    CREATE TABLE IF NOT EXISTS settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
    PRAGMA user_version = 1;";

const RUNNING: i64 = 0;
const DONE: i64 = 1;
const FAILED: i64 = 2;

impl Store {
    /// Oeffnet die Datenbank. `true` heisst: Die alte Datei war beschaedigt und
    /// liegt jetzt als Kopie daneben.
    pub fn open(dir: &Path) -> std::result::Result<(Self, bool), Box<dyn std::error::Error>> {
        std::fs::create_dir_all(dir)?;
        let file = dir.join("browser.db");
        match Self::connect(&file) {
            Ok(store) => Ok((store, false)),
            Err(error) if is_corrupt(&error) => {
                let time = now();
                for suffix in ["", "-wal", "-shm"] {
                    let from = dir.join(format!("browser.db{suffix}"));
                    if from.exists() {
                        std::fs::rename(
                            &from,
                            dir.join(format!("browser.db.corrupt-{time}{suffix}")),
                        )?;
                    }
                }
                Ok((Self::connect(&file)?, true))
            }
            Err(error) => Err(error.into()),
        }
    }

    fn connect(file: &Path) -> Result<Self> {
        let db = Connection::open(file)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        let check: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(rusqlite::Error::SqliteFailure(
                rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CORRUPT),
                Some(check),
            ));
        }
        db.execute_batch(SCHEMA)?;
        // Was beim Beenden noch lief, ist abgebrochen.
        db.execute(
            "UPDATE downloads SET state = ?1 WHERE state = ?2",
            [FAILED, RUNNING],
        )?;
        Ok(Self { db })
    }

    fn set(&self, key: &str, value: &str) -> Result<()> {
        self.db.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            [key, value],
        )?;
        Ok(())
    }

    /// Fehlende und unlesbare Werte ergeben `None`.
    fn get<T: serde::de::DeserializeOwned>(&self, key: &str) -> Option<T> {
        let value: Option<String> = self
            .db
            .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .ok()?;
        serde_json::from_str(&value?).ok()
    }

    /// Gibt zurueck, ob die Seite danach ein Lesezeichen ist.
    pub fn toggle_bookmark(&self, url: &str, title: &str) -> Result<bool> {
        if self
            .db
            .execute("DELETE FROM bookmarks WHERE url = ?1", [url])?
            > 0
        {
            return Ok(false);
        }
        self.db.execute(
            "INSERT INTO bookmarks (url, title, added_at) VALUES (?1, ?2, ?3)",
            params![url, title, now()],
        )?;
        Ok(true)
    }

    pub fn is_bookmarked(&self, url: &str) -> Result<bool> {
        self.db
            .prepare_cached("SELECT 1 FROM bookmarks WHERE url = ?1")?
            .exists([url])
    }

    pub fn bookmarks(&self) -> Result<Vec<Bookmark>> {
        self.db
            .prepare("SELECT url, title FROM bookmarks ORDER BY added_at, rowid")?
            .query_map([], |r| {
                Ok(Bookmark {
                    url: r.get(0)?,
                    title: r.get(1)?,
                })
            })?
            .collect()
    }

    pub fn add_visit(&self, url: &str, title: &str) -> Result<i64> {
        self.db.execute(
            "INSERT INTO history (url, title, visited_at) VALUES (?1, ?2, ?3)",
            params![url, title, now()],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn set_visit_title(&self, id: i64, title: &str) -> Result<()> {
        self.db.execute(
            "UPDATE history SET title = ?2 WHERE id = ?1",
            params![id, title],
        )?;
        Ok(())
    }

    /// Neueste zuerst. Filtert in Rust, weil `LIKE` von SQLite bei Umlauten
    /// zwischen Gross und Klein unterscheidet.
    pub fn history(&self, query: &str, limit: u32) -> Result<Vec<Visit>> {
        let query = query.to_lowercase();
        self.db
            .prepare("SELECT id, url, title, visited_at FROM history ORDER BY id DESC")?
            .query_map([], |r| {
                Ok(Visit {
                    id: r.get(0)?,
                    url: r.get(1)?,
                    title: r.get(2)?,
                    visited_at: r.get(3)?,
                })
            })?
            .filter(|visit| {
                visit.as_ref().map_or(true, |v| {
                    query.is_empty()
                        || v.title.to_lowercase().contains(&query)
                        || v.url.to_lowercase().contains(&query)
                })
            })
            .take(limit as usize)
            .collect()
    }

    pub fn delete_visit(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM history WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        self.db.execute("DELETE FROM history", [])?;
        Ok(())
    }

    pub fn add_download(&self, url: &str, path: &str) -> Result<i64> {
        self.db.execute(
            "INSERT INTO downloads (url, path, state) VALUES (?1, ?2, ?3)",
            params![url, path, RUNNING],
        )?;
        Ok(self.db.last_insert_rowid())
    }

    pub fn finish_download(&self, id: i64, ok: bool) -> Result<()> {
        self.db.execute(
            "UPDATE downloads SET state = ?2 WHERE id = ?1",
            [id, if ok { DONE } else { FAILED }],
        )?;
        Ok(())
    }

    /// Neueste zuerst.
    pub fn downloads(&self) -> Result<Vec<Download>> {
        self.db
            .prepare("SELECT id, url, path, state FROM downloads ORDER BY id DESC")?
            .query_map([], |r| {
                Ok(Download {
                    id: r.get(0)?,
                    url: r.get(1)?,
                    path: r.get(2)?,
                    state: match r.get::<_, i64>(3)? {
                        RUNNING => DownloadState::Running,
                        DONE => DownloadState::Done,
                        _ => DownloadState::Failed,
                    },
                })
            })?
            .collect()
    }

    pub fn save_session(&self, session: &Session) -> Result<()> {
        self.set("session", &to_json(session))
    }

    pub fn load_session(&self) -> Option<Session> {
        self.get("session")
    }

    pub fn search_engine(&self) -> SearchEngine {
        self.get("search_engine").unwrap_or_default()
    }

    pub fn set_search_engine(&self, engine: SearchEngine) -> Result<()> {
        self.set("search_engine", &to_json(&engine))
    }
}

fn to_json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("eigene Typen sind immer als JSON darstellbar")
}

fn is_corrupt(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt)
    )
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabs::{InternalPage, Page};

    fn open(dir: &Path) -> Store {
        let (store, was_corrupt) = Store::open(dir).unwrap();
        assert!(!was_corrupt);
        store
    }

    #[test]
    fn bookmark_toggles_on_and_off() {
        let dir = tempfile::tempdir().unwrap();
        let s = open(dir.path());
        assert!(s.toggle_bookmark("https://a/", "A").unwrap());
        assert!(s.is_bookmarked("https://a/").unwrap());
        assert_eq!(
            s.bookmarks().unwrap(),
            [Bookmark {
                url: "https://a/".into(),
                title: "A".into()
            }]
        );
        assert!(!s.toggle_bookmark("https://a/", "A").unwrap());
        assert!(!s.is_bookmarked("https://a/").unwrap());
    }

    #[test]
    fn history_is_newest_first_and_searches_title_and_url() {
        let dir = tempfile::tempdir().unwrap();
        let s = open(dir.path());
        s.add_visit("https://rust-lang.org/", "Sprache").unwrap();
        let id = s.add_visit("https://b/", "").unwrap();
        s.set_visit_title(id, "Rust lernen").unwrap();
        s.add_visit("https://c/", "Anderes").unwrap();
        let urls = |q: &str, limit| -> Vec<String> {
            s.history(q, limit)
                .unwrap()
                .into_iter()
                .map(|v| v.url)
                .collect()
        };
        assert_eq!(
            urls("", 10),
            ["https://c/", "https://b/", "https://rust-lang.org/"]
        );
        assert_eq!(urls("rust", 10), ["https://b/", "https://rust-lang.org/"]);
        assert_eq!(urls("", 1), ["https://c/"]);
    }

    #[test]
    fn history_search_treats_percent_and_underscore_literally() {
        let dir = tempfile::tempdir().unwrap();
        let s = open(dir.path());
        s.add_visit("https://a/", "100% sicher").unwrap();
        s.add_visit("https://b/", "a_b").unwrap();
        s.add_visit("https://c/", r"c\d").unwrap();
        for (query, url) in [
            ("%", "https://a/"),
            ("_", "https://b/"),
            (r"\", "https://c/"),
        ] {
            let found = s.history(query, 10).unwrap();
            assert_eq!(found.len(), 1, "{query}");
            assert_eq!(found[0].url, url);
        }
    }

    #[test]
    fn history_search_ignores_case_of_umlauts() {
        let dir = tempfile::tempdir().unwrap();
        let s = open(dir.path());
        s.add_visit("https://a/", "Übersetzung").unwrap();
        assert_eq!(s.history("übersetz", 10).unwrap().len(), 1);
        assert_eq!(s.history("ÜBERSETZ", 10).unwrap().len(), 1);
    }

    #[test]
    fn delete_one_and_clear_all_visits() {
        let dir = tempfile::tempdir().unwrap();
        let s = open(dir.path());
        let id = s.add_visit("https://a/", "").unwrap();
        s.add_visit("https://b/", "").unwrap();
        s.delete_visit(id).unwrap();
        assert_eq!(s.history("", 10).unwrap()[0].url, "https://b/");
        s.clear_history().unwrap();
        assert!(s.history("", 10).unwrap().is_empty());
    }

    #[test]
    fn running_downloads_become_failed_on_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let s = open(dir.path());
        let done = s.add_download("https://a/", "C:\\a").unwrap();
        s.finish_download(done, true).unwrap();
        s.add_download("https://b/", "C:\\b").unwrap();
        assert_eq!(s.downloads().unwrap()[0].state, DownloadState::Running);
        drop(s);
        let states: Vec<_> = open(dir.path())
            .downloads()
            .unwrap()
            .into_iter()
            .map(|d| d.state)
            .collect();
        assert_eq!(states, [DownloadState::Failed, DownloadState::Done]);
    }

    #[test]
    fn data_survives_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session {
            pages: vec![
                (Page::Web("https://a/".into()), "A".into()),
                (Page::Internal(InternalPage::History), String::new()),
            ],
            active: 1,
        };
        let s = open(dir.path());
        assert_eq!(s.load_session(), None);
        assert_eq!(s.search_engine(), SearchEngine::DuckDuckGo);
        s.save_session(&session).unwrap();
        s.set_search_engine(SearchEngine::Startpage).unwrap();
        drop(s);
        let s = open(dir.path());
        assert_eq!(s.load_session(), Some(session));
        assert_eq!(s.search_engine(), SearchEngine::Startpage);
    }

    #[test]
    fn invalid_session_json_returns_none_and_keeps_bookmarks() {
        let dir = tempfile::tempdir().unwrap();
        let s = open(dir.path());
        s.toggle_bookmark("https://a/", "A").unwrap();
        s.set("session", "{kaputt").unwrap();
        drop(s);
        let s = open(dir.path());
        assert_eq!(s.load_session(), None);
        assert_eq!(s.bookmarks().unwrap().len(), 1);
    }

    #[test]
    fn corrupt_file_is_kept_as_copy() {
        let dir = tempfile::tempdir().unwrap();
        let junk = "kein sqlite ".repeat(500);
        std::fs::write(dir.path().join("browser.db"), &junk).unwrap();
        let (s, was_corrupt) = Store::open(dir.path()).unwrap();
        assert!(was_corrupt);
        assert!(s.bookmarks().unwrap().is_empty());
        let copy = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.to_string_lossy().contains("browser.db.corrupt-"))
            .unwrap();
        assert_eq!(std::fs::read_to_string(copy).unwrap(), junk);
    }
}
