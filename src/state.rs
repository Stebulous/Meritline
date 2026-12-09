//! Progress kept per achievement id (1..=54): percent and unlock time, saved to a text file.
use std::path::PathBuf;

pub const COUNT: usize = crate::data::LIST.len();

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Entry {
    pub pct: u8,
    pub unlocked_at: u64, // unix seconds, 0 if not unlocked
}

#[derive(Clone)]
pub struct Progress {
    pub items: [Entry; COUNT],
}

impl Progress {
    pub fn new() -> Self {
        Progress { items: [Entry::default(); COUNT] }
    }

    /// Applies one update from the game; true when it newly unlocks the achievement.
    pub fn apply(&mut self, id: u32, pct: u32, now: u64) -> bool {
        let Some(e) = (id as usize).checked_sub(1).and_then(|i| self.items.get_mut(i)) else { return false };
        let pct = pct.min(100) as u8;
        if pct > e.pct {
            e.pct = pct;
        }
        if pct == 100 && e.unlocked_at == 0 {
            e.unlocked_at = now.max(1);
            return true;
        }
        false
    }

    pub fn unlocked(&self) -> (usize, u32) {
        let mut n = 0;
        let mut score = 0;
        for (e, a) in self.items.iter().zip(crate::data::LIST.iter()) {
            if e.unlocked_at != 0 {
                n += 1;
                score += a.1;
            }
        }
        (n, score)
    }

    pub fn to_text(&self) -> String {
        let mut s = String::from("# id percent unlocked_unix\n");
        for (i, e) in self.items.iter().enumerate() {
            if e.pct > 0 || e.unlocked_at != 0 {
                s += &format!("{} {} {}\n", i + 1, e.pct, e.unlocked_at);
            }
        }
        s
    }

    pub fn from_text(t: &str) -> Self {
        let mut p = Progress::new();
        for line in t.lines().filter(|l| !l.starts_with('#')) {
            let v: Vec<u64> = line.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if let [id, pct, at] = v[..] {
                if let Some(e) = (id as usize).checked_sub(1).and_then(|i| p.items.get_mut(i)) {
                    e.pct = pct.min(100) as u8;
                    e.unlocked_at = at;
                }
            }
        }
        p
    }
}

pub fn dir() -> PathBuf {
    if let Ok(d) = std::env::var("VICTORY_ACH_DIR") {
        return PathBuf::from(d); // tests outside the game
    }
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into());
    PathBuf::from(base).join("victory").join("Achievements")
}

pub fn file() -> PathBuf {
    dir().join("progress.txt")
}

/// The (id, percent) pairs of an XSAPI achievement update body:
/// {"action":"progressUpdate",...,"achievements":[{"id":"1","percentComplete":100}]}
pub fn parse_update(body: &str) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let compact: String = body.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    if !compact.contains("\"action\":\"progressUpdate\"") { return out; }
    let Some((_, tail)) = compact.split_once("\"achievements\":[") else { return out; };
    let Some((array, _)) = tail.split_once(']') else { return out; };
    for part in array.split('}') {
        let Some((_, object)) = part.split_once('{') else { continue; };
        let id = object.split(',').find_map(|f| f.strip_prefix("\"id\":").and_then(number_field));
        let pct = object.split(',').find_map(|f| f.strip_prefix("\"percentComplete\":").and_then(number_field));
        if let (Some(id), Some(pct)) = (id, pct) {
            if (1..=COUNT as u32).contains(&id) && pct <= 100 { out.push((id, pct)); }
        }
    }
    out
}

fn number_field(s: &str) -> Option<u32> {
    let s = if s.starts_with('"') { s.strip_prefix('"')?.strip_suffix('"')? } else { s };
    if s.is_empty() || !s.bytes().all(|c| c.is_ascii_digit()) { return None; }
    s.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_body_the_game_sent() {
        let b = r#"{"action":"progressUpdate","serviceConfigId":"00000000-0000-0000-0000-00007952987a","titleId":2035456122,"userId":"2533274790395905","achievements":[{"id":"34","percentComplete":74}]}"#;
        assert_eq!(parse_update(b), vec![(34, 74)]);
        let two = r#"{"action":"progressUpdate","achievements":[{"id":"1","percentComplete":100},{"id": "50", "percentComplete": 3}]}"#;
        assert_eq!(parse_update(two), vec![(1, 100), (50, 3)]);
        assert!(parse_update(r#"{"id":"1","percentComplete":100}"#).is_empty());
    }

    #[test]
    fn rejects_cross_object_and_invalid_progress() {
        assert!(parse_update(r#"{"action":"progressUpdate","achievements":[{"id":"1"},{"percentComplete":100}]}"#).is_empty());
        assert!(parse_update(r#"{"action":"progressUpdate","achievements":[{"id":"1","percentComplete":101},{"id":"55","percentComplete":100}]}"#).is_empty());
        assert_eq!(parse_update(r#"{"action":"progressUpdate","achievements":[{"percentComplete":25,"id":"2"}]}"#),vec![(2,25)]);
    }

    #[test]
    fn unlocks_once_keeps_the_highest_percent_and_survives_the_file() {
        let mut p = Progress::new();
        assert!(!p.apply(34, 73, 5));
        assert!(!p.apply(34, 10, 6));
        assert_eq!(p.items[33].pct, 73);
        assert!(p.apply(50, 100, 7));
        assert!(!p.apply(50, 100, 8));
        assert!(!p.apply(0, 100, 8) && !p.apply(55, 100, 8));
        let q = Progress::from_text(&p.to_text());
        assert_eq!(q.items, p.items);
        assert_eq!(q.unlocked(), (1, 5));
        assert_eq!(crate::data::total_score(), 1000);
    }
}
