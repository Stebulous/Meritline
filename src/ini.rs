//! The INI-style files that Meritline reads: theme files and settings.ini.
//! Each format is one list of slots (section, key, comment, value), which both parsing and
//! writing use, so a written file always holds every key. Keys that a file leaves out keep
//! their current values, and each problem in a file becomes a warning instead of an error.
use crate::theme::Color;
use std::fmt::Write as _;
use std::io::{self, Read};
use std::path::Path;

/// Files above this size are not read.
pub const MAX_BYTES: usize = 64 * 1024;

/// A file's text: at most `MAX_BYTES`, invalid UTF-8 replaced.
pub fn read(path: &Path) -> io::Result<String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "larger than 64 KiB"));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// An enum that a file names by one of a fixed set of words.
pub(crate) trait Choice: Copy + PartialEq + 'static {
    const NAMES: &'static [(&'static str, Self)];
}

/// A `Choice` behind a reference, so one `Value` variant serves every choice type.
pub(crate) trait Pick {
    fn pick(&mut self, s: &str) -> bool;
    fn name(&self) -> &'static str;
    fn names(&self) -> String;
}

impl<T: Choice> Pick for T {
    fn pick(&mut self, s: &str) -> bool {
        match T::NAMES.iter().find(|(n, _)| n.eq_ignore_ascii_case(s)) {
            Some(&(_, v)) => {
                *self = v;
                true
            }
            None => false,
        }
    }

    fn name(&self) -> &'static str {
        T::NAMES.iter().find(|(_, v)| v == self).map_or("", |(n, _)| n)
    }

    /// "a or b", "a, b or c".
    fn names(&self) -> String {
        let names: Vec<&str> = T::NAMES.iter().map(|(n, _)| *n).collect();
        match names.split_last() {
            Some((last, [])) => last.to_string(),
            Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
            None => String::new(),
        }
    }
}

pub(crate) enum Value<'a> {
    Text(&'a mut String),
    Faces(&'a mut String),
    Color(&'a mut Color),
    /// A fill's colors: one (solid) or two (gradient).
    Colors(&'a mut Color, &'a mut Color),
    Number(&'a mut f32, f32, f32),
    Weight(&'a mut u16),
    Flag(&'a mut bool),
    Choice(&'a mut dyn Pick),
}

impl Value<'_> {
    fn set(&mut self, s: &str) -> Result<(), String> {
        match self {
            Value::Text(t) => {
                if s.chars().count() > 64 || s.chars().any(char::is_control) {
                    return Err("expected at most 64 characters".into());
                }
                **t = s.to_owned();
            }
            Value::Faces(f) => {
                let faces: Vec<&str> = s.split(',').map(str::trim).filter(|x| !x.is_empty()).collect();
                if faces.is_empty() || faces.len() > 4 || faces.iter().any(|x| x.encode_utf16().count() > 31 || x.chars().any(char::is_control)) {
                    return Err("expected 1 to 4 comma-separated font names of up to 31 characters".into());
                }
                **f = faces.join(", ");
            }
            Value::Color(c) => **c = Color::parse(s).ok_or("expected a color such as #RRGGBB, #RRGGBBAA or none")?,
            Value::Colors(a, b) => match s.split(',').map(Color::parse).collect::<Option<Vec<_>>>().as_deref() {
                Some(&[c]) => (**a, **b) = (c, c),
                Some(&[c0, c1]) => (**a, **b) = (c0, c1),
                _ => return Err("expected a color, or two comma-separated colors for a gradient".into()),
            },
            Value::Number(v, lo, hi) => match s.parse::<f32>() {
                Ok(x) if x.is_finite() && (*lo..=*hi).contains(&x) => **v = x,
                _ => return Err(format!("expected a number from {lo} to {hi}")),
            },
            Value::Weight(w) => match s.parse::<u16>() {
                Ok(x) if (100..=900).contains(&x) => **w = x,
                _ => return Err("expected a weight from 100 to 900".into()),
            },
            Value::Flag(b) => {
                **b = match s.to_ascii_lowercase().as_str() {
                    "yes" | "true" | "on" | "1" => true,
                    "no" | "false" | "off" | "0" => false,
                    _ => return Err("expected yes or no".into()),
                }
            }
            Value::Choice(c) => {
                if !c.pick(s) {
                    return Err(format!("expected {}", c.names()));
                }
            }
        }
        Ok(())
    }

    fn get(&self) -> String {
        match self {
            Value::Text(s) | Value::Faces(s) => s.to_string(),
            Value::Color(c) => c.to_hex(),
            Value::Colors(a, b) if **a == **b => a.to_hex(),
            Value::Colors(a, b) => format!("{}, {}", a.to_hex(), b.to_hex()),
            Value::Number(x, ..) => format!("{x}"),
            Value::Weight(w) => w.to_string(),
            Value::Flag(f) => if **f { "yes" } else { "no" }.into(),
            Value::Choice(c) => c.name().into(),
        }
    }
}

pub(crate) struct Slot<'a> {
    pub section: &'static str,
    pub key: &'static str,
    /// A comment written above the key; empty for none.
    pub doc: &'static str,
    pub value: Value<'a>,
}

pub(crate) fn slot<'a>(section: &'static str, key: &'static str, doc: &'static str, value: Value<'a>) -> Slot<'a> {
    Slot { section, key, doc, value }
}

/// What reading a file found: problems by line, ready to log, and the keys that were not in it.
pub(crate) struct Report {
    pub warnings: Vec<String>,
    pub missing: Vec<String>,
}

/// Sets each slot from `text`. Comments start with `#` or `;` at the start of a line, or `;`
/// after a value. Sections and keys ignore case; a key set twice keeps its last valid value.
pub(crate) fn apply(text: &str, slots: Vec<Slot<'_>>) -> Report {
    struct Entry { line: usize, section: String, key: String, value: String, used: bool }
    let mut notes: Vec<(usize, String)> = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    let mut section = String::new();
    for (i, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        // `;` starts a comment anywhere; `#` only at the start of a line, since colors use it.
        let line = line.split(';').next().unwrap_or_default().trim();
        if let Some(rest) = line.strip_prefix('[') {
            match rest.strip_suffix(']') {
                Some(name) => section = name.trim().to_ascii_lowercase(),
                None => notes.push((i + 1, "expected [section]".into())),
            }
            continue;
        }
        match line.split_once('=') {
            Some((key, value)) => entries.push(Entry {
                line: i + 1,
                section: section.clone(),
                key: key.trim().to_ascii_lowercase(),
                value: unquote(value.trim()).to_owned(),
                used: false,
            }),
            None => notes.push((i + 1, "expected key = value".into())),
        }
    }
    let mut missing = Vec::new();
    for mut slot in slots {
        let mut seen = false;
        for e in entries.iter_mut().filter(|e| e.section == slot.section && e.key == slot.key) {
            if seen {
                notes.push((e.line, format!("[{}] {} is set more than once; the last valid value is used", e.section, e.key)));
            }
            seen = true;
            e.used = true;
            if let Err(why) = slot.value.set(&e.value) {
                notes.push((e.line, format!("[{}] {}: {why}", e.section, e.key)));
            }
        }
        if !seen {
            missing.push(format!("[{}] {}", slot.section, slot.key));
        }
    }
    for e in entries.iter().filter(|e| !e.used) {
        notes.push((e.line, format!("unknown key [{}] {}", e.section, e.key)));
    }
    notes.sort_by_key(|n| n.0);
    let warnings = notes.into_iter().map(|(line, note)| format!("line {line}: {note}")).collect();
    Report { warnings, missing }
}

/// The file for `slots`: `header`, then each section (with the comment `section_doc` gives it)
/// and each key with its comment.
pub(crate) fn write(header: &str, slots: Vec<Slot<'_>>, section_doc: fn(&str) -> Option<&'static str>) -> String {
    let mut out = String::from(header);
    let mut section = "";
    for slot in slots {
        if slot.section != section {
            section = slot.section;
            out.push('\n');
            if let Some(doc) = section_doc(section) {
                let _ = writeln!(out, "# {doc}");
            }
            let _ = writeln!(out, "[{section}]");
        }
        if !slot.doc.is_empty() {
            let _ = writeln!(out, "# {}", slot.doc);
        }
        let _ = writeln!(out, "{} = {}", slot.key, slot.value.get());
    }
    out
}

fn unquote(v: &str) -> &str {
    v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Size { Small, Medium, Large }
    impl Choice for Size {
        const NAMES: &'static [(&'static str, Size)] = &[("small", Size::Small), ("medium", Size::Medium), ("large", Size::Large)];
    }

    #[test]
    fn choices() {
        let mut size = Size::Small;
        let report = apply("[a]\nsize = LARGE\n", vec![slot("a", "size", "", Value::Choice(&mut size))]);
        assert!(report.warnings.is_empty());
        assert_eq!(size, Size::Large);
        let report = apply("[a]\nsize = huge\n", vec![slot("a", "size", "", Value::Choice(&mut size))]);
        assert_eq!(report.warnings, ["line 2: [a] size: expected small, medium or large"]);
        assert_eq!(size, Size::Large);
        assert_eq!(write("", vec![slot("a", "size", "Doc", Value::Choice(&mut size))], |_| None), "\n[a]\n# Doc\nsize = large\n");
    }

    #[test]
    fn oversized_files_are_not_read() {
        let path = std::env::temp_dir().join(format!("meritline-ini-{}.ini", std::process::id()));
        std::fs::write(&path, vec![b'#'; MAX_BYTES + 1]).unwrap();
        assert!(read(&path).is_err());
        std::fs::write(&path, vec![b'#'; MAX_BYTES]).unwrap();
        assert!(read(&path).is_ok());
        let _ = std::fs::remove_file(&path);
    }
}
