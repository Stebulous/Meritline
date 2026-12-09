//! Read-only lookup of the title's saved text language, verified by PT/EN/PT snapshots.
//! No OS locale, game-memory hooks, or LARP logs are used.
use crate::locale::Locale;
use std::{fs, io::Read, path::{Path, PathBuf}};

const LIMIT: usize = 128 * 1024;
const KEYS: [&str; 4] = ["$0x8c1c3948", "$0x6b34fe60", "$0x4b62d3b2", "$data"];

// Small bounded JSON navigator. Only unescaped literal keys/values are matched;
// other strings are skipped with escape handling. Never search arbitrary bytes for a hash.
fn ws(b: &[u8], p: &mut usize) {
    while b.get(*p).is_some_and(|c| matches!(*c, b' ' | b'\n' | b'\r' | b'\t')) { *p += 1; }
}
fn take(b: &[u8], p: &mut usize, c: u8) -> Option<()> {
    ws(b,p);
    if b.get(*p).copied()? != c { return None; }
    *p += 1; Some(())
}
fn string<'a>(b: &'a [u8], p: &mut usize) -> Option<&'a [u8]> {
    take(b,p,b'"')?;
    let start = *p;
    loop {
        match *b.get(*p)? {
            b'"' => { let end = *p; *p += 1; return Some(&b[start..end]); }
            b'\\' => {
                *p += 1;
                match *b.get(*p)? {
                    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => *p += 1,
                    b'u' => {
                        *p += 1;
                        if !b.get(*p..*p+4)?.iter().all(|c| c.is_ascii_hexdigit()) { return None; }
                        *p += 4;
                    }
                    _ => return None,
                }
            }
            0..=31 => return None,
            _ => *p += 1,
        }
    }
}
fn skip(b: &[u8], p: &mut usize, depth: usize) -> Option<()> {
    if depth > 64 { return None; }
    ws(b,p);
    match *b.get(*p)? {
        b'"' => { string(b,p)?; }
        c @ (b'{' | b'[') => {
            *p += 1;
            let end = if c == b'{' { b'}' } else { b']' };
            ws(b,p);
            if b.get(*p) == Some(&end) { *p += 1; return Some(()); }
            loop {
                if c == b'{' { string(b,p)?; take(b,p,b':')?; }
                skip(b,p,depth+1)?;
                ws(b,p);
                match *b.get(*p)? { x if x == end => { *p += 1; break; }, b',' => *p += 1, _ => return None }
            }
        }
        _ => {
            let start = *p;
            while b.get(*p).is_some_and(|c| !matches!(*c,b','|b'}'|b']'|b' '|b'\r'|b'\n'|b'\t')) { *p += 1; }
            let s = std::str::from_utf8(b.get(start..*p)?).ok()?;
            if !matches!(s,"true"|"false"|"null") && (!s.bytes().all(|c| matches!(c,b'0'..=b'9'|b'-'|b'+'|b'.'|b'e'|b'E')) || !s.parse::<f64>().is_ok_and(|x|x.is_finite())) { return None; }
        }
    }
    Some(())
}
fn field<'a>(b: &'a [u8], key: &str) -> Option<&'a [u8]> {
    let mut p = 0;
    take(b,&mut p,b'{')?;
    ws(b,&mut p);
    if b.get(p) == Some(&b'}') { return None; }
    let mut found = None;
    loop {
        let k = string(b,&mut p)?;
        take(b,&mut p,b':')?;
        ws(b,&mut p);
        let start = p;
        skip(b,&mut p,0)?;
        if k == key.as_bytes() {
            if found.is_some() { return None; }
            found = Some(&b[start..p]);
        }
        ws(b,&mut p);
        match *b.get(p)? { b'}' => { p += 1; break; }, b',' => p += 1, _ => return None }
    }
    ws(b,&mut p);
    if p != b.len() { return None; }
    found
}
fn hash_tag(tag: &[u8]) -> u32 {
    let mut h = 0u32;
    for &c in tag { h = h.wrapping_add(u32::from(c.to_ascii_lowercase())); h = h.wrapping_add(h << 10); h ^= h >> 6; }
    h = h.wrapping_add(h << 3); h ^= h >> 11; h.wrapping_add(h << 15)
}

fn profile_hash(b: &[u8]) -> Option<u32> {
    if b.len() > LIMIT || b.get(..4)? != b"ASAV" { return None; }
    if u32::from_le_bytes(b.get(4..8)?.try_into().ok()?) != 2 { return None; }
    let start = usize::try_from(u64::from_le_bytes(b.get(20..28)?.try_into().ok()?)).ok()?;
    let size = u32::from_le_bytes(b.get(28..32)?.try_into().ok()?) as usize;
    if start < 32 || size != b.len() || start >= size { return None; }
    let mut v = b.get(start..size)?;
    std::str::from_utf8(v).ok()?;
    for key in KEYS { v = field(v,key)?; }
    let mut p = 0;
    let raw = std::str::from_utf8(string(v,&mut p)?).ok()?;
    if p != v.len() { return None; }
    let digits = raw.strip_prefix("0x")?;
    if digits.len() != 8 || !digits.bytes().all(|c|c.is_ascii_hexdigit()) { return None; }
    u32::from_str_radix(digits,16).ok()
}
fn from_hash(h:u32)->Locale {
    crate::locale::TAGS.iter().find(|(_,tags)| tags.iter().any(|tag| hash_tag(tag.as_bytes())==h)).map(|(l,_)|*l).unwrap_or(Locale::Unknown)
}
pub fn from_profile(b:&[u8])->Option<Locale>{ profile_hash(b).map(from_hash) }

pub(crate) fn data_root() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("LARP_DATA_DIR") { if !p.is_empty() { return Some(PathBuf::from(p)); } }
    // Standard portable launcher: larp.exe in root or root/bin.
    let exe = std::env::current_exe().ok()?;
    let parent = exe.parent()?;
    let root = if parent.file_name()?.to_str()?.eq_ignore_ascii_case("bin") { parent.parent()? } else { parent };
    Some(root.join("data"))
}
fn dirs(p: &Path) -> Option<Vec<PathBuf>> {
    let mut out = Vec::new();
    for e in fs::read_dir(p).ok()? {
        let e = e.ok()?;
        if e.file_type().ok()?.is_dir() { out.push(e.path()); }
    }
    Some(out)
}
fn profile_file(data: &Path) -> Option<PathBuf> {
    let saves = data.join("7952987A").join("saves");
    let mut profiles = Vec::new();
    for user in dirs(&saves)? {
        for container in dirs(&user)? {
            for profile in dirs(&container)? {
                if profile.file_name()?.to_str()?.starts_with("SettingsProfileSettings~") { profiles.push(profile); }
            }
        }
    }
    // Multiple profiles: no way to establish the active one from these snapshots.
    if profiles.len() != 1 { return None; }
    let latest = dirs(&profiles[0])?.into_iter().filter_map(|p| {
        let version = p.file_name()?.to_str()?.strip_prefix('v')?.parse::<u64>().ok()?;
        Some((version,p))
    }).max_by_key(|(v,_)|*v)?.1;
    Some(latest.join("0"))
}

pub fn read_saved() -> Option<(Locale,u32)> {
    let path = profile_file(&data_root()?)?;
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take((LIMIT+1) as u64).read_to_end(&mut bytes).ok()?;
    let hash=profile_hash(&bytes)?;
    Some((from_hash(hash),hash))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(hash: &str) -> Vec<u8> {
        let json = format!(r#"{{"$0x8c1c3948":{{"other":[true,2.0,"escaped\"string"],"$0x6b34fe60":{{"$0x4b62d3b2":{{"$data":"{hash}"}}}}}}}}"#);
        let mut bytes = vec![0; 368];
        bytes[..4].copy_from_slice(b"ASAV");
        bytes[4..8].copy_from_slice(&2u32.to_le_bytes());
        bytes[20..28].copy_from_slice(&368u64.to_le_bytes());
        let size = (368+json.len()) as u32;
        bytes[28..32].copy_from_slice(&size.to_le_bytes());
        bytes.extend_from_slice(json.as_bytes()); bytes
    }
    #[test]
    fn observed_roundtrip() {
        assert_eq!(hash_tag(b"language"),0x4b62d3b2);
        assert_eq!(hash_tag(b"pt"),0xbcc4f740);
        assert_eq!(hash_tag(b"en"),0x08659ed8);
        for (h,l) in [("0xbcc4f740",Locale::Pt),("0x08659ed8",Locale::En),("0xbcc4f740",Locale::Pt),("0x12345678",Locale::Unknown)] {
            assert_eq!(from_profile(&fixture(h)),Some(l));
        }
    }
    #[test]
    fn candidate_language_hashes() {
        let mut seen = std::collections::HashMap::new();
        for &(l,tags) in crate::locale::TAGS {
            for tag in tags {
                let h=hash_tag(tag.as_bytes());
                if let Some(old)=seen.insert(h,l) { assert_eq!(old,l); }
                assert_eq!(from_profile(&fixture(&format!("0x{h:08x}"))),Some(l));
            }
        }
    }
    #[test]
    fn fails_closed() {
        let mut b = fixture("0xbcc4f740"); b.pop(); assert_eq!(from_profile(&b),None);
        assert_eq!(from_profile(b"0xbcc4f740"),None);
        assert_eq!(from_profile(&fixture("invalid")),None);
        assert_eq!(field(br#"{"a":1,"a":2}"#,"a"),None);
        assert_eq!(field(br#"{"other":{"a":"x"}}"#,"a"),None);
    }
}
