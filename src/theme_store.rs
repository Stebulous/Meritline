//! Theme files on disk, in the data folder:
//! - `themes\*.ini`: the theme files. Import a theme by copying its file here.
//! - `theme.txt`: the name (file name without .ini) of the active theme; no file means the
//!   built-in theme. The theme hotkey writes it, and people can also edit it by hand.
//!
//! The active file reloads when it changes, so a theme can be edited while the game runs.
use crate::theme::{Theme, MAX_BYTES};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const EXTENSION: &str = "ini";
const MAX_THEMES: usize = 64;

pub fn folder(data: &Path) -> PathBuf {
    data.join("themes")
}

fn selection_file(data: &Path) -> PathBuf {
    data.join("theme.txt")
}

/// A theme file's text: at most `MAX_BYTES`, invalid UTF-8 replaced.
pub fn read(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "larger than 64 KiB"));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn theme_files(data: &Path) -> Vec<(String, PathBuf)> {
    let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(folder(data)).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let path = e.path();
            if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION)) { return None; }
            Some((path.file_stem()?.to_str()?.to_owned(), path))
        })
        .collect();
    found.sort_by_key(|(name, _)| name.to_lowercase());
    found.truncate(MAX_THEMES);
    found
}

/// Names of the theme files, sorted the way the hotkey cycles through them.
pub fn available(data: &Path) -> Vec<String> {
    theme_files(data).into_iter().map(|(name, _)| name).collect()
}

fn find(data: &Path, name: &str) -> Option<PathBuf> {
    theme_files(data).into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, p)| p)
}

fn selected(data: &Path) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(selection_file(data)).ok()?.take(1024).read_to_string(&mut text).ok()?;
    let name = text.trim_start_matches('\u{feff}').lines().next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// The selection and the selected file's modification time and size: when this changes, reload.
type Stamp = (Option<String>, Option<(SystemTime, u64)>);

/// The active theme, kept in step with the files.
pub struct Themes {
    data: PathBuf,
    theme: Theme,
    /// The theme file's name; `None` for the built-in theme.
    name: Option<String>,
    stamp: Stamp,
}

impl Themes {
    pub fn open(data: &Path) -> Themes {
        let mut themes = Themes { data: data.to_owned(), theme: Theme::builtin(), name: None, stamp: (None, None) };
        themes.reload();
        themes
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// The active theme file's name, or `None` for the built-in theme.
    pub fn name(&self) -> Option<&str> {
        self.name.as_deref()
    }

    fn stamp(&self) -> Stamp {
        let selection = selected(&self.data);
        let file = selection.as_deref().and_then(|n| find(&self.data, n)).and_then(|p| std::fs::metadata(p).ok())
            .map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()));
        (selection, file)
    }

    /// Reloads when the selection or the selected file changed; true if it did.
    pub fn refresh(&mut self) -> bool {
        if self.stamp() == self.stamp {
            return false;
        }
        self.reload();
        true
    }

    fn reload(&mut self) {
        self.stamp = self.stamp();
        let loaded = self.stamp.0.as_deref().and_then(|name| {
            let Some(path) = find(&self.data, name) else {
                crate::runtime::log(&format!("theme: \"{name}\" is not in {}; using the built-in theme", folder(&self.data).display()));
                return None;
            };
            match read(&path) {
                Ok(text) => {
                    let parsed = Theme::parse(&text);
                    for w in parsed.warnings.iter().take(20) {
                        crate::runtime::log(&format!("theme {name}: {w}"));
                    }
                    Some((parsed.theme, name.to_owned(), path))
                }
                Err(e) => {
                    crate::runtime::log(&format!("theme: cannot read {}: {e}; using the built-in theme", path.display()));
                    None
                }
            }
        });
        match loaded {
            Some((theme, name, path)) => {
                crate::runtime::log(&format!("theme: {} from {}", theme.name, path.display()));
                (self.theme, self.name) = (theme, Some(name));
            }
            None => {
                self.theme = Theme::builtin();
                self.name = None;
                crate::runtime::log(&format!("theme: {} (built-in)", self.theme.name));
            }
        }
    }

    /// Activates the next theme: the built-in one, then each theme file in name order.
    pub fn select_next(&mut self) -> io::Result<()> {
        let names = available(&self.data);
        let current = self.name.as_deref().and_then(|n| names.iter().position(|x| x.eq_ignore_ascii_case(n)));
        let next = match current {
            None => names.first(),
            Some(i) => names.get(i + 1),
        };
        let file = selection_file(&self.data);
        match next {
            Some(name) => std::fs::write(&file, format!("{name}\n"))?,
            None => match std::fs::remove_file(&file) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            },
        }
        self.reload();
        Ok(())
    }

    /// Writes the active theme, with every key, to a new file in the themes folder.
    pub fn export(&self) -> io::Result<PathBuf> {
        export(&self.data, &self.theme)
    }
}

/// Writes `theme` to `themes\<name>.ini`, or `<name>-2.ini` and so on: never over a file.
pub fn export(data: &Path, theme: &Theme) -> io::Result<PathBuf> {
    let dir = folder(data);
    std::fs::create_dir_all(&dir)?;
    let stem = file_stem(&theme.name);
    for n in 1..100 {
        let path = dir.join(if n == 1 { format!("{stem}.{EXTENSION}") } else { format!("{stem}-{n}.{EXTENSION}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                f.write_all(theme.to_ini().as_bytes())?;
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::new(io::ErrorKind::AlreadyExists, "too many exported copies"))
}

/// A file name for a theme name: lowercase letters and digits joined by '-'.
fn file_stem(name: &str) -> String {
    let mut stem = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            stem.push(c);
        } else if !stem.is_empty() && !stem.ends_with('-') {
            stem.push('-');
        }
    }
    let mut stem: String = stem.trim_end_matches('-').chars().take(40).collect();
    while stem.ends_with('-') {
        stem.pop();
    }
    let reserved = ["con", "prn", "aux", "nul"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    match stem.as_str() {
        "" => "theme".into(),
        _ if reserved => format!("{stem}-theme"),
        _ => stem,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(name: &str) -> TempDir {
            let p = std::env::temp_dir().join(format!("meritline-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(folder(&p)).unwrap();
            TempDir(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn file_stems() {
        assert_eq!(file_stem("Dusk"), "dusk");
        assert_eq!(file_stem("  Neon / Dusk*  v2 "), "neon-dusk-v2");
        assert_eq!(file_stem("暗い夜"), "暗い夜");
        assert_eq!(file_stem("***"), "theme");
        assert_eq!(file_stem("CON"), "con-theme");
        assert_eq!(file_stem("com1"), "com1-theme");
        assert_eq!(file_stem("computer"), "computer");
        assert_eq!(file_stem(&"a".repeat(60)).len(), 40);
    }

    #[test]
    fn select_cycle_reload_and_export() {
        let tmp = TempDir::new("themes");
        let data = &tmp.0;
        let mut themes = Themes::open(data);
        assert_eq!((themes.name(), themes.theme()), (None, &Theme::builtin()));

        // Export never overwrites; exported files are complete and import cleanly.
        let first = themes.export().unwrap();
        let second = themes.export().unwrap();
        assert_eq!(first.file_name().unwrap(), "dusk.ini");
        assert_eq!(second.file_name().unwrap(), "dusk-2.ini");
        let parsed = Theme::parse(&read(&first).unwrap());
        assert!(parsed.warnings.is_empty() && parsed.missing.is_empty());
        assert_eq!(&parsed.theme, themes.theme());

        std::fs::write(folder(data).join("Classic.INI"), include_str!("../themes/classic.ini")).unwrap();
        std::fs::write(folder(data).join("notes.txt"), "not a theme").unwrap();
        assert_eq!(available(data), ["Classic", "dusk", "dusk-2"]);

        // Cycle: built-in -> Classic -> dusk -> dusk-2 -> built-in.
        themes.select_next().unwrap();
        assert_eq!((themes.name(), themes.theme().name.as_str()), (Some("Classic"), "Classic"));
        assert_eq!(selected(data).as_deref(), Some("Classic"));
        assert!(!themes.refresh());
        for expected in [Some("dusk"), Some("dusk-2"), None] {
            themes.select_next().unwrap();
            assert_eq!(themes.name(), expected);
        }
        assert!(!selection_file(data).exists());

        // Editing the selection or the active file reloads it.
        std::fs::write(selection_file(data), "\u{feff}dusk-2\r\n").unwrap();
        assert!(themes.refresh());
        assert_eq!(themes.name(), Some("dusk-2"));
        std::fs::write(folder(data).join("dusk-2.ini"), "[theme]\nname = Edited\n[panel]\naccent = #ff0000\n").unwrap();
        assert!(themes.refresh());
        assert_eq!(themes.theme().name, "Edited");
        assert_eq!(themes.theme().panel.accent, crate::theme::Color::parse("#f00").unwrap());

        // A selected file that disappears, or an unknown selection, falls back to the built-in theme.
        std::fs::remove_file(folder(data).join("dusk-2.ini")).unwrap();
        assert!(themes.refresh());
        assert_eq!((themes.name(), themes.theme()), (None, &Theme::builtin()));
        std::fs::write(selection_file(data), "missing").unwrap();
        assert!(themes.refresh());
        assert_eq!(themes.name(), None);
        // From an unknown selection, the next theme is the first file.
        themes.select_next().unwrap();
        assert_eq!(themes.name(), Some("Classic"));
    }

    #[test]
    fn oversized_files_are_not_read() {
        let tmp = TempDir::new("oversized");
        let path = folder(&tmp.0).join("big.ini");
        std::fs::write(&path, vec![b'#'; MAX_BYTES + 1]).unwrap();
        assert!(read(&path).is_err());
        std::fs::write(&path, vec![b'#'; MAX_BYTES]).unwrap();
        assert!(read(&path).is_ok());
    }
}
