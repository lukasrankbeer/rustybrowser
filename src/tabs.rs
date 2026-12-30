//! Tab-Liste und Sitzung, ohne Fenster und Webansichten.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TabId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InternalPage {
    Start,
    Bookmarks,
    History,
    Downloads,
    Settings,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Page {
    Web(String),
    Internal(InternalPage),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tab {
    pub id: TabId,
    pub page: Page,
    pub title: String,
    pub loaded: bool,
    pub crashed: bool,
    /// Tab, aus dem dieser geoeffnet wurde.
    opener: Option<TabId>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    pub pages: Vec<(Page, String)>,
    pub active: usize,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CloseResult {
    Closed,
    LastClosed,
    NotFound,
}

/// Enthaelt immer mindestens einen Tab: Der letzte bleibt bei `CloseResult::LastClosed` stehen.
pub struct TabList {
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    closed: Vec<(Page, String)>,
}

impl Default for TabList {
    fn default() -> Self {
        Self::new()
    }
}

impl TabList {
    pub fn new() -> Self {
        Self::restore(Session {
            pages: Vec::new(),
            active: 0,
        })
    }

    pub fn restore(session: Session) -> Self {
        let mut list = Self {
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            closed: Vec::new(),
        };
        for (page, title) in session.pages {
            let tab = list.create(page, title);
            list.tabs.push(tab);
        }
        if list.tabs.is_empty() {
            let tab = list.create(Page::Internal(InternalPage::Start), String::new());
            list.tabs.push(tab);
        }
        list.active = session.active.min(list.tabs.len() - 1);
        list
    }

    pub fn session(&self) -> Session {
        Session {
            pages: self
                .tabs
                .iter()
                .map(|t| (t.page.clone(), t.title.clone()))
                .collect(),
            active: self.active,
        }
    }

    /// Fuegt einen Tab rechts neben dem aktiven ein.
    pub fn open(&mut self, page: Page, activate: bool) -> TabId {
        let tab = self.create(page, String::new());
        let id = tab.id;
        self.tabs.insert(self.active + 1, tab);
        if activate {
            self.active += 1;
        }
        id
    }

    /// Wie `open`, merkt sich aber den Tab, zu dem es beim Schliessen zurueckgeht.
    pub fn open_from(&mut self, opener: TabId, page: Page, activate: bool) -> TabId {
        let id = self.open(page, activate);
        if let Some(tab) = self.get_mut(id) {
            tab.opener = Some(opener);
        }
        id
    }

    pub fn close(&mut self, id: TabId) -> CloseResult {
        let Some(index) = self.index(id) else {
            return CloseResult::NotFound;
        };
        if self.tabs.len() == 1 {
            return CloseResult::LastClosed;
        }
        let was_active = index == self.active;
        let tab = self.tabs.remove(index);
        let opener = tab.opener.filter(|_| was_active);
        self.closed.push((tab.page, tab.title));
        if index < self.active || self.active == self.tabs.len() {
            self.active -= 1;
        }
        if let Some(opener) = opener {
            self.activate(opener);
        }
        CloseResult::Closed
    }

    pub fn reopen(&mut self) -> Option<TabId> {
        let (page, title) = self.closed.pop()?;
        let id = self.open(page, true);
        self.tabs[self.active].title = title;
        Some(id)
    }

    pub fn activate(&mut self, id: TabId) {
        if let Some(index) = self.index(id) {
            self.active = index;
        }
    }

    pub fn next(&mut self) {
        self.active = (self.active + 1) % self.tabs.len();
    }

    pub fn previous(&mut self) {
        self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
    }

    fn index(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    fn create(&mut self, page: Page, title: String) -> Tab {
        let id = TabId(self.next_id);
        self.next_id += 1;
        Tab {
            id,
            page,
            title,
            loaded: false,
            crashed: false,
            opener: None,
        }
    }

    pub fn active(&self) -> &Tab {
        &self.tabs[self.active]
    }
    pub fn get_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    pub fn iter(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn web(name: &str) -> Page {
        Page::Web(format!("https://{name}.example/"))
    }

    /// Drei Tabs A, B, C mit aktivem B.
    fn abc() -> (TabList, [TabId; 3]) {
        let mut t = TabList::restore(Session {
            pages: ["a", "b", "c"].map(|n| (web(n), n.to_string())).to_vec(),
            active: 1,
        });
        let ids: Vec<TabId> = t.iter().map(|t| t.id).collect();
        t.activate(ids[1]);
        (t, ids.try_into().unwrap())
    }

    #[test]
    fn new_has_one_active_start_page() {
        let t = TabList::new();
        assert_eq!(t.iter().count(), 1);
        assert_eq!(t.active().page, Page::Internal(InternalPage::Start));
    }

    #[test]
    fn open_inserts_right_of_active() {
        let (mut t, [a, b, c]) = abc();
        let d = t.open(web("d"), false);
        assert_eq!(t.iter().map(|t| t.id).collect::<Vec<_>>(), [a, b, d, c]);
        assert_eq!(t.active().id, b);
        let e = t.open(web("e"), true);
        assert_eq!(t.active().id, e);
    }

    #[test]
    fn closing_active_selects_right_then_left() {
        let (mut t, [a, b, c]) = abc();
        assert_eq!(t.close(b), CloseResult::Closed);
        assert_eq!(t.active().id, c);
        t.close(c);
        assert_eq!(t.active().id, a);
    }

    #[test]
    fn closing_a_tab_to_the_left_keeps_the_active_one() {
        let (mut t, [a, b, _]) = abc();
        t.close(a);
        assert_eq!(t.active().id, b);
    }

    #[test]
    fn closing_a_popup_returns_to_its_opener() {
        let (mut t, [a, b, c]) = abc();
        let popup = t.open_from(b, web("login"), true);
        t.close(popup);
        assert_eq!(t.active().id, b);
        // Gibt es den Ursprung nicht mehr, gilt die normale Regel.
        let popup = t.open_from(b, web("login"), true);
        t.close(b);
        t.close(popup);
        assert_eq!(t.active().id, c);
        // Ein Pop-up im Hintergrund holt niemanden nach vorn.
        let popup = t.open_from(a, web("login"), false);
        t.close(popup);
        assert_eq!(t.active().id, c);
    }

    #[test]
    fn closing_last_returns_last_closed() {
        let mut t = TabList::new();
        let id = t.active().id;
        assert_eq!(t.close(id), CloseResult::LastClosed);
    }

    #[test]
    fn closing_unknown_id_returns_not_found() {
        let (mut t, [_, b, _]) = abc();
        assert_eq!(t.close(TabId(999)), CloseResult::NotFound);
        assert_eq!(t.active().id, b);
        assert_eq!(t.iter().count(), 3);
    }

    #[test]
    fn next_and_previous_wrap_around() {
        let (mut t, [a, _, c]) = abc();
        t.next();
        assert_eq!(t.active().id, c);
        t.next();
        assert_eq!(t.active().id, a);
        t.previous();
        assert_eq!(t.active().id, c);
    }

    #[test]
    fn reopen_restores_page_and_is_none_when_empty() {
        let (mut t, [_, b, _]) = abc();
        assert_eq!(t.reopen(), None);
        t.close(b);
        let id = t.reopen().unwrap();
        assert_ne!(id, b, "IDs werden nie wiederverwendet");
        assert_eq!(t.active().id, id);
        assert_eq!(t.active().page, web("b"));
        assert_eq!(t.active().title, "b");
        assert_eq!(t.reopen(), None);
    }

    #[test]
    fn restore_keeps_order_and_marks_all_unloaded() {
        let session = Session {
            pages: vec![(web("a"), "A".into()), (web("b"), "B".into())],
            active: 1,
        };
        let t = TabList::restore(session.clone());
        assert!(t.iter().all(|t| !t.loaded));
        assert_eq!(t.session(), session);
    }

    #[test]
    fn restore_with_empty_or_invalid_active_is_safe() {
        let t = TabList::restore(Session {
            pages: vec![],
            active: 4,
        });
        assert_eq!(t.active().page, Page::Internal(InternalPage::Start));
        let t = TabList::restore(Session {
            pages: vec![(web("a"), "A".into()), (web("b"), "B".into())],
            active: 9,
        });
        assert_eq!(t.active().page, web("b"));
    }
}
