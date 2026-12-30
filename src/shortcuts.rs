//! Tastenkuerzel, die der Browser selbst behandelt.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    NewTab,
    CloseTab,
    ReopenTab,
    NextTab,
    PreviousTab,
    FocusAddress,
    Reload,
    Back,
    Forward,
    ToggleBookmark,
    History,
    Downloads,
}

/// `key` ist ein virtueller Tastencode von Windows.
pub fn shortcut(key: u32, ctrl: bool, shift: bool, alt: bool) -> Option<Shortcut> {
    use Shortcut::*;
    const TAB: u32 = 0x09;
    const LEFT: u32 = 0x25;
    const RIGHT: u32 = 0x27;
    const F5: u32 = 0x74;
    const D: u32 = 'D' as u32;
    const H: u32 = 'H' as u32;
    const J: u32 = 'J' as u32;
    const L: u32 = 'L' as u32;
    const R: u32 = 'R' as u32;
    const T: u32 = 'T' as u32;
    const W: u32 = 'W' as u32;
    // Strg+Alt ist AltGr und gehoert der Webseite.
    match (ctrl, shift, alt, key) {
        (true, false, false, T) => Some(NewTab),
        (true, false, false, W) => Some(CloseTab),
        (true, true, false, T) => Some(ReopenTab),
        (true, false, false, TAB) => Some(NextTab),
        (true, true, false, TAB) => Some(PreviousTab),
        (true, false, false, L) => Some(FocusAddress),
        (true, false, false, R) | (false, false, false, F5) => Some(Reload),
        (false, false, true, LEFT) => Some(Back),
        (false, false, true, RIGHT) => Some(Forward),
        (true, false, false, D) => Some(ToggleBookmark),
        (true, false, false, H) => Some(History),
        (true, false, false, J) => Some(Downloads),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Shortcut::*;

    const LEFT: u32 = 0x25;
    const RIGHT: u32 = 0x27;
    const TAB: u32 = 0x09;
    const F5: u32 = 0x74;

    #[test]
    fn every_documented_shortcut_works() {
        for (key, ctrl, shift, alt, expected) in [
            ('T' as u32, true, false, false, NewTab),
            ('W' as u32, true, false, false, CloseTab),
            ('T' as u32, true, true, false, ReopenTab),
            (TAB, true, false, false, NextTab),
            (TAB, true, true, false, PreviousTab),
            ('L' as u32, true, false, false, FocusAddress),
            ('R' as u32, true, false, false, Reload),
            (F5, false, false, false, Reload),
            (LEFT, false, false, true, Back),
            (RIGHT, false, false, true, Forward),
            ('D' as u32, true, false, false, ToggleBookmark),
            ('H' as u32, true, false, false, History),
            ('J' as u32, true, false, false, Downloads),
        ] {
            assert_eq!(shortcut(key, ctrl, shift, alt), Some(expected));
        }
    }

    #[test]
    fn leaves_everything_else_alone() {
        for (key, ctrl, shift, alt) in [
            ('T' as u32, true, false, true), // AltGr
            ('F' as u32, true, false, false),
            ('T' as u32, false, false, false),
            (LEFT, false, false, false),
            (LEFT, true, false, false),
            (F5, false, false, true),
        ] {
            assert_eq!(shortcut(key, ctrl, shift, alt), None);
        }
    }
}
