//! Options in settings.ini, in the data folder. When the file is not there, Meritline writes
//! it with every option at its default value, so people can see and edit each option.
//! Saved changes apply while the game runs; problems in the file become logged warnings.
use crate::ini::{self, slot, Choice, Pick, Slot, Value};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const HEADER: &str = "\
# Meritline settings
#
# Saved changes apply while the game runs. To restore the defaults, delete this file:
# Meritline writes a new one when the game starts.
";

/// The edge of the game window that the drawer is docked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side { Left, Right }

impl Choice for Side {
    const NAMES: &'static [(&'static str, Side)] = &[("left", Side::Left), ("right", Side::Right)];
}

/// The corner of the game window for the unlock notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner { TopLeft, TopRight, BottomLeft, BottomRight }

impl Choice for Corner {
    const NAMES: &'static [(&'static str, Corner)] = &[
        ("top-left", Corner::TopLeft),
        ("top-right", Corner::TopRight),
        ("bottom-left", Corner::BottomLeft),
        ("bottom-right", Corner::BottomRight),
    ];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub side: Side,
    /// Open the game's pause menu while the drawer is open (on builds that support it).
    pub pause_game: bool,
    pub corner: Corner,
    /// Seconds the notification stays on screen at full opacity.
    pub seconds: f32,
    pub sound: bool,
    /// The Xbox Guide button opens and closes the drawer.
    pub guide_button: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { side: Side::Left, pause_game: true, corner: Corner::TopRight, seconds: 4.5, sound: true, guide_button: true }
    }
}

/// Every option of the file, in file order.
fn slots(s: &mut Settings) -> Vec<Slot<'_>> {
    vec![
        slot("drawer", "side", "Edge of the game window for the drawer: left or right", Value::Choice(&mut s.side)),
        slot("drawer", "pause_game", "Pause the game while the drawer is open, on builds that support it: yes or no", Value::Flag(&mut s.pause_game)),
        slot("notification", "corner", "Corner of the game window: top-left, top-right, bottom-left or bottom-right", Value::Choice(&mut s.corner)),
        slot("notification", "seconds", "Seconds on screen, from 1 to 30", Value::Number(&mut s.seconds, 1.0, 30.0)),
        slot("notification", "sound", "Play a sound when an achievement unlocks: yes or no", Value::Flag(&mut s.sound)),
        slot("controller", "guide_button", "The Xbox Guide button opens the drawer: yes or no. LB + RB + D-pad Down always works", Value::Flag(&mut s.guide_button)),
    ]
}

fn section_doc(section: &str) -> Option<&'static str> {
    Some(match section {
        "drawer" => "Achievements drawer",
        "notification" => "Unlock notification",
        "controller" => "Xbox controller",
        _ => return None,
    })
}

impl Settings {
    /// A settings file over the defaults, with its warnings.
    pub fn parse(text: &str) -> (Settings, Vec<String>) {
        let mut settings = Settings::default();
        let report = ini::apply(text, slots(&mut settings));
        (settings, report.warnings)
    }

    /// The complete settings file, with comments.
    pub fn to_ini(&self) -> String {
        let mut copy = *self;
        ini::write(HEADER, slots(&mut copy), section_doc)
    }

    /// One line for the log.
    pub fn summary(&self) -> String {
        let yn = |b: bool| if b { "yes" } else { "no" };
        format!("drawer {} pause_game={} | notification {} {}s sound={} | guide_button={}",
            self.side.name(), yn(self.pause_game), self.corner.name(), self.seconds, yn(self.sound), yn(self.guide_button))
    }
}

pub fn file(data: &Path) -> PathBuf {
    data.join("settings.ini")
}

/// settings.ini's modification time and size: when this changes, reload.
fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    std::fs::metadata(path).ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len()))
}

/// The settings, kept in step with settings.ini.
pub struct SettingsFile {
    path: PathBuf,
    settings: Settings,
    stamp: Option<(SystemTime, u64)>,
}

impl SettingsFile {
    /// Reads settings.ini, after writing the defaults to it if it is not there.
    pub fn open(data: &Path) -> SettingsFile {
        let path = file(data);
        match write_defaults(data) {
            Ok(true) => crate::runtime::log(&format!("settings: wrote the defaults to {}", path.display())),
            Ok(false) => {}
            Err(e) => crate::runtime::log(&format!("settings: cannot write {}: {e}", path.display())),
        }
        let mut f = SettingsFile { path, settings: Settings::default(), stamp: None };
        f.reload();
        f
    }

    pub fn get(&self) -> &Settings {
        &self.settings
    }

    /// Reloads when settings.ini changed; true if the settings changed.
    pub fn refresh(&mut self) -> bool {
        if stamp(&self.path) == self.stamp {
            return false;
        }
        let before = self.settings;
        self.reload();
        self.settings != before
    }

    fn reload(&mut self) {
        self.stamp = stamp(&self.path);
        self.settings = match ini::read(&self.path) {
            Ok(text) => {
                let (settings, warnings) = Settings::parse(&text);
                for w in warnings.iter().take(20) {
                    crate::runtime::log(&format!("settings.ini: {w}"));
                }
                settings
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Settings::default(),
            Err(e) => {
                crate::runtime::log(&format!("settings: cannot read {}: {e}; using the defaults", self.path.display()));
                Settings::default()
            }
        };
        crate::runtime::log(&format!("settings: {}", self.settings.summary()));
    }
}

/// Writes the default settings file if there is none; true if it wrote one.
fn write_defaults(data: &Path) -> io::Result<bool> {
    std::fs::create_dir_all(data)?;
    match std::fs::OpenOptions::new().write(true).create_new(true).open(file(data)) {
        Ok(mut f) => f.write_all(Settings::default().to_ini().as_bytes()).map(|()| true),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_and_partial_files_inherit() {
        let text = Settings::default().to_ini();
        assert!(text.starts_with(HEADER));
        let (parsed, warnings) = Settings::parse(&text);
        assert_eq!((parsed, warnings), (Settings::default(), vec![]));
        let custom = Settings { side: Side::Right, pause_game: false, corner: Corner::BottomLeft, seconds: 8.0, sound: false, guide_button: false };
        assert_eq!(Settings::parse(&custom.to_ini()), (custom, vec![]));

        let (s, warnings) = Settings::parse("[Drawer]\nside = Right\n[notification]\nseconds = 0.2\ncorner = middle\nsound = off ; quiet\n");
        assert_eq!(s, Settings { side: Side::Right, sound: false, ..Settings::default() });
        assert_eq!(warnings, [
            "line 4: [notification] seconds: expected a number from 1 to 30",
            "line 5: [notification] corner: expected top-left, top-right, bottom-left or bottom-right",
        ]);
    }

    #[test]
    fn file_is_written_once_and_reloads_when_saved() {
        let data = std::env::temp_dir().join(format!("meritline-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let mut f = SettingsFile::open(&data);
        assert_eq!(f.get(), &Settings::default());
        assert_eq!(std::fs::read_to_string(file(&data)).unwrap(), Settings::default().to_ini());
        assert!(!f.refresh());

        // An edit applies; an edit that changes nothing reloads but reports no change.
        std::fs::write(file(&data), "[notification]\ncorner = bottom-right\n").unwrap();
        assert!(f.refresh());
        assert_eq!(f.get().corner, Corner::BottomRight);
        std::fs::write(file(&data), "[notification]\ncorner = bottom-right\n\n").unwrap();
        assert!(!f.refresh());

        // Opening again keeps the edited file; a deleted file means the defaults.
        assert_eq!(SettingsFile::open(&data).get().corner, Corner::BottomRight);
        std::fs::remove_file(file(&data)).unwrap();
        assert!(f.refresh());
        assert_eq!(f.get(), &Settings::default());
        let _ = std::fs::remove_dir_all(&data);
    }
}
