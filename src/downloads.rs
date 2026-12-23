//! Freie Dateinamen fuer Downloads.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

/// Freier Pfad in `dir`. Uebernimmt aus `name` nur den Dateinamen und
/// ueberschreibt weder vorhandene Dateien noch laufende Downloads.
pub fn free_path(dir: &Path, name: &str, reserved: &HashSet<PathBuf>) -> PathBuf {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name = match name {
        "" | "." | ".." => "download",
        name => name,
    };
    let (stem, extension) = match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() => (stem, format!(".{extension}")),
        _ => (name, String::new()),
    };
    // Windows unterscheidet bei Dateinamen nicht zwischen Gross und Klein.
    let key = |p: &Path| p.to_string_lossy().to_lowercase();
    let reserved: HashSet<String> = reserved.iter().map(|p| key(p)).collect();
    std::iter::once(dir.join(name))
        .chain((1u64..).map(|n| dir.join(format!("{stem} ({n}){extension}"))))
        .find(|p| !p.exists() && !reserved.contains(&key(p)))
        .expect("die Zaehlung endet nie")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(dir: &Path, name: &str, reserved: &[&str]) -> String {
        let reserved = reserved.iter().map(|n| dir.join(n)).collect();
        let path = free_path(dir, name, &reserved);
        assert_eq!(path.parent(), Some(dir));
        path.file_name().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn numbers_existing_and_reserved_names() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        assert_eq!(name(d, "a.pdf", &[]), "a.pdf");
        std::fs::write(d.join("a.pdf"), "x").unwrap();
        assert_eq!(name(d, "a.pdf", &[]), "a (1).pdf");
        assert_eq!(name(d, "a.pdf", &["a (1).pdf"]), "a (2).pdf");
        assert_eq!(name(d, "b.tar.gz", &["b.tar.gz"]), "b.tar (1).gz");
        assert_eq!(name(d, "B.pdf", &["b.pdf"]), "B (1).pdf");
    }

    #[test]
    fn never_leaves_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(name(dir.path(), r"..\..\x.exe", &[]), "x.exe");
        assert_eq!(name(dir.path(), "C:/Windows/x.exe", &[]), "x.exe");
        assert_eq!(name(dir.path(), "", &[]), "download");
        assert_eq!(name(dir.path(), "..", &[]), "download");
    }
}
