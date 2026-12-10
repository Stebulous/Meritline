//! In the game: hooks the title's libHttpClient import slots to read achievement updates,
//! keeps the progress file, and shows the toast and the list in topmost windows over the game.
use crate::draw::{self, Canvas};
use crate::settings::{Corner, Side};
use crate::state::{self, Progress};
use crate::win::*;
use std::ffi::{c_char, c_void, CStr};
use std::io::Write;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

// Import slot RVAs in game_scarlett_master.exe (libHttpClient.GDK.dll thunks), see iat-notes.txt.
const SLOT_SET_BODY_BYTES: usize = 0x6794070;
const SLOT_SET_BODY_STRING: usize = 0x6794078;
// Exports of libhttpclient.gdk.dll: both slots must lead into one libHttpClient image at these
// offsets, else this is another game or library build and nothing is touched.
const RVA_SET_BODY_BYTES: usize = 0x2d10;
const RVA_SET_BODY_STRING: usize = 0x5c00;

static TX: OnceLock<Mutex<Sender<(u32, u32)>>> = OnceLock::new();
static LOG: Mutex<Option<std::fs::File>> = Mutex::new(None);
static BODY_BYTES_CALLS: AtomicUsize = AtomicUsize::new(0);
static BODY_STRING_CALLS: AtomicUsize = AtomicUsize::new(0);
static PROGRESS_BODIES: AtomicUsize = AtomicUsize::new(0);
static VALID_EVENTS: AtomicUsize = AtomicUsize::new(0);
static UNPARSED_BODIES: AtomicUsize = AtomicUsize::new(0);
fn capture_stats() -> [usize; 5] {
    [&BODY_BYTES_CALLS, &BODY_STRING_CALLS, &PROGRESS_BODIES, &VALID_EVENTS, &UNPARSED_BODIES].map(|v| v.load(Ordering::Relaxed))
}
static PAUSE_BASE: AtomicUsize = AtomicUsize::new(0);
static ORIG_BYTES: AtomicUsize = AtomicUsize::new(0);
static ORIG_STRING: AtomicUsize = AtomicUsize::new(0);

pub fn log(line: &str) {
    if let Ok(mut g) = LOG.lock() {
        if let Some(f) = g.as_mut() {
            let _ = writeln!(f, "[{}] {line}", now());
            let _ = f.flush();
        }
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn on_body(b: &[u8]) {
    // Only achievement bodies are parsed; everything else passes untouched.
    if b.len() > 64 * 1024 || !b.windows(14).any(|w| w == b"progressUpdate") {
        return;
    }
    PROGRESS_BODIES.fetch_add(1, Ordering::Relaxed);
    let updates = std::str::from_utf8(b).map(state::parse_update).unwrap_or_default();
    if updates.is_empty() { UNPARSED_BODIES.fetch_add(1, Ordering::Relaxed); }
    if let Some(tx) = TX.get() {
        for u in updates {
            if tx.lock().is_ok_and(|t| t.send(u).is_ok()) {
                VALID_EVENTS.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

unsafe extern "system" fn set_body_bytes(call: *mut c_void, body: *const u8, size: u32) -> i32 {
    BODY_BYTES_CALLS.fetch_add(1, Ordering::Relaxed);
    if !body.is_null() && size <= 64 * 1024 {
        on_body(std::slice::from_raw_parts(body, size as usize));
    }
    let f: unsafe extern "system" fn(*mut c_void, *const u8, u32) -> i32 = std::mem::transmute(ORIG_BYTES.load(Ordering::Acquire));
    f(call, body, size)
}

unsafe extern "system" fn set_body_string(call: *mut c_void, body: *const c_char) -> i32 {
    BODY_STRING_CALLS.fetch_add(1, Ordering::Relaxed);
    if !body.is_null() {
        on_body(CStr::from_ptr(body).to_bytes());
    }
    let f: unsafe extern "system" fn(*mut c_void, *const c_char) -> i32 = std::mem::transmute(ORIG_STRING.load(Ordering::Acquire));
    f(call, body)
}

// Known loader aliases for the supported game. Never select an image by size alone.
const KNOWN_IMAGES: &[&str] = &[
    "larp-image-e95020b2fa4a721d.dll",
    "larp-image-b99f876b74d4a77f.dll",
];
#[derive(Debug)]
struct Image { name: String, base: usize, size: usize }
unsafe fn images() -> Vec<Image> {
    let mut mods = vec![std::ptr::null_mut::<c_void>(); 1024];
    let mut needed = 0u32;
    if K32EnumProcessModules(GetCurrentProcess(), mods.as_mut_ptr(), (mods.len() * 8) as u32, &mut needed) == 0 { return Vec::new(); }
    let mut out = Vec::new();
    for &m in &mods[..(needed as usize / 8).min(mods.len())] {
        let mut name = [0u16; 260];
        let n = K32GetModuleBaseNameW(GetCurrentProcess(), m, name.as_mut_ptr(), 260) as usize;
        let mut info = MODULEINFO { base: std::ptr::null_mut(), size: 0, entry: std::ptr::null_mut() };
        if n == 0 || K32GetModuleInformation(GetCurrentProcess(), m, &mut info, std::mem::size_of::<MODULEINFO>() as u32) == 0 { continue; }
        out.push(Image { name: String::from_utf16_lossy(&name[..n.min(name.len())]).to_ascii_lowercase(), base: info.base as usize, size: info.size as usize });
    }
    out
}
fn supported_name(name: &str) -> bool { KNOWN_IMAGES.contains(&name) }
unsafe fn find_image() -> Option<Image> {
    let mut matches = images().into_iter().filter(|i| supported_name(&i.name));
    let found = matches.next()?;
    if matches.next().is_some() { return None; }
    Some(found)
}

// Require the entire range to be committed, readable and within one region.
unsafe fn protection(a: usize, len: usize) -> Option<u32> {
    let mut mbi = [0usize; 6];
    if a < 0x10000 || len == 0 || VirtualQuery(a as *const c_void, &mut mbi, 48) == 0 { return None; }
    let (state, protect) = (mbi[4] as u32, (mbi[4] >> 32) as u32);
    if state != 0x1000 || protect & 0x101 != 0 || !matches!(protect & 0xff, 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80) { return None; }
    if a < mbi[0] || a.checked_add(len)? > mbi[0].checked_add(mbi[3])? { return None; }
    Some(protect)
}
unsafe fn read_slot(a: usize) -> Option<usize> {
    if a % std::mem::align_of::<AtomicUsize>() != 0 { return None; }
    protection(a, 8)?;
    Some((&*(a as *const AtomicUsize)).load(Ordering::Acquire))
}
unsafe fn executable(a: usize) -> bool { protection(a, 1).is_some_and(|p| matches!(p & 0xff, 0x20 | 0x40 | 0x80)) }
unsafe fn patch_if(slot: usize, expected: usize, hook: usize) -> bool {
    if read_slot(slot) != Some(expected) { return false; }
    let p = slot as *mut usize;
    let mut old = 0u32;
    if VirtualProtect(p.cast(), 8, 0x04, &mut old) == 0 { return false; }
    let success = (&*(p as *const AtomicUsize)).compare_exchange(expected, hook, Ordering::AcqRel, Ordering::Acquire).is_ok();
    let mut ignored = 0u32;
    if VirtualProtect(p.cast(), 8, old, &mut ignored) == 0 { log("warning: failed to restore slot protection"); }
    success
}
fn owner_label(mods: &[Image], ptr: usize) -> String {
    mods.iter().find(|m| ptr >= m.base && ptr - m.base < m.size).map(|m| format!("{}+{:#x}",m.name,ptr-m.base)).unwrap_or_else(|| format!("unmapped/other {ptr:#x}"))
}
unsafe fn install_hooks() {
    let wait_image = Instant::now();
    let image = loop {
        if let Some(b) = find_image() { break b; }
        if wait_image.elapsed() > Duration::from_secs(120) { log("supported image not found or ambiguous; hooks off"); return; }
        std::thread::sleep(Duration::from_millis(200));
    };
    log(&format!("supported image candidate: {} base={:#x} size={}",image.name,image.base,image.size));
    if image.name == KNOWN_IMAGES[1] && image.size != 184995840 { log("AMD mapped image size differs from verified observation; hooks off"); return; }
    if image.size < SLOT_SET_BODY_STRING + 8 { log("image too small; hooks off"); return; }
    let slot = image.base + SLOT_SET_BODY_BYTES;
    let other = image.base + SLOT_SET_BODY_STRING;
    let started = Instant::now();
    let mut last = None;
    let (bytes, string) = loop {
        let (Some(a), Some(b)) = (read_slot(slot), read_slot(other)) else { log("unreadable import slots; hooks off"); return; };
        let mods = images();
        if last != Some((a,b)) {
            log(&format!("IAT candidates: bytes={} string={}",owner_label(&mods,a),owner_label(&mods,b)));
            last = Some((a,b));
        }
        // The original build guard is retained: two known offsets into the same enumerated PE,
        // both executable. If exports are available, require them to match as well.
        if let (Some(base_a), Some(base_b)) = (a.checked_sub(RVA_SET_BODY_BYTES), b.checked_sub(RVA_SET_BODY_STRING)) {
            if base_a == base_b && executable(a) && executable(b) {
                if let Some(m) = mods.iter().find(|m| m.base == base_a && m.size > RVA_SET_BODY_STRING && m.base != image.base) {
                    if protection(m.base, 2).is_some() && (m.base as *const u16).read() == 0x5a4d {
                        let ea = GetProcAddress(m.base as HANDLE, b"HCHttpCallRequestSetRequestBodyBytes\0".as_ptr()) as usize;
                        let eb = GetProcAddress(m.base as HANDLE, b"HCHttpCallRequestSetRequestBodyString\0".as_ptr()) as usize;
                        if (ea != 0 && ea != a) || (eb != 0 && eb != b) { log("libHttpClient exports mismatch; hooks off"); return; }
                        log(&format!("libHttpClient pair validated: {} exports_available={}/{}",m.name,ea!=0,eb!=0));
                        break (a,b);
                    }
                }
            }
        }
        if started.elapsed() > Duration::from_secs(45) { log("libHttpClient pair not verified; hooks off (no changes to game)"); return; }
        std::thread::sleep(Duration::from_millis(250));
    };
    ORIG_BYTES.store(bytes, Ordering::Release);
    ORIG_STRING.store(string, Ordering::Release);
    let ha = set_body_bytes as *const () as usize;
    let hb = set_body_string as *const () as usize;
    if !patch_if(slot, bytes, ha) { log("first slot changed or patch failed; hooks off"); return; }
    if !patch_if(other, string, hb) { let ok = patch_if(slot, ha, bytes); log(&format!("second patch failed; rollback={ok}")); return; }
    log(&format!("hooks in place (image {})",image.name));
    // Only the exact mapped AMD build observed in the compatibility test.
    // No pause data is modified. The installer also checks the original game SHA256.
    if image.name == KNOWN_IMAGES[1] && image.size == 184995840 {
        PAUSE_BASE.store(image.base, Ordering::Release);
    }
}

#[cfg(test)]
mod image_tests {
    use super::*;
    #[test] fn exact_aliases_only() {
        assert!(supported_name("larp-image-b99f876b74d4a77f.dll"));
        assert!(supported_name("larp-image-e95020b2fa4a721d.dll"));
        assert!(!supported_name("larp-image-b99f876b74d4a77f-other.dll"));
        assert!(!supported_name("larp-image-2d3fbea0ca5034e7.dll"));
    }
}

// ---- windows over the game ----

static mut OURS: [usize; 2] = [0; 2];

unsafe extern "system" fn wndproc(h: HANDLE, m: u32, w: usize, l: isize) -> isize {
    DefWindowProcW(h, m, w, l)
}

unsafe extern "system" fn pick(h: HANDLE, best: isize) -> i32 {
    let best = &mut *(best as *mut (HANDLE, i64));
    let mut pid = 0;
    GetWindowThreadProcessId(h, &mut pid);
    if pid != GetCurrentProcessId() || IsWindowVisible(h) == 0 || (*std::ptr::addr_of!(OURS)).contains(&(h as usize)) {
        return 1;
    }
    let mut r = RECT::default();
    GetClientRect(h, &mut r);
    let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
    if area > best.1 {
        *best = (h, area);
    }
    1
}

fn game_window() -> HANDLE {
    let mut best: (HANDLE, i64) = (std::ptr::null_mut(), 0);
    unsafe { EnumWindows(pick, &mut best as *mut _ as isize) };
    best.0
}

/// Client rect of the game window in screen pixels.
fn client(h: HANDLE) -> Option<RECT> {
    unsafe {
        if h.is_null() || IsIconic(h) != 0 {
            return None;
        }
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        let mut p = POINT::default();
        ClientToScreen(h, &mut p);
        (r.bottom > 100).then(|| RECT { left: p.x, top: p.y, right: p.x + r.right, bottom: p.y + r.bottom })
    }
}

fn layer(win: HANDLE, c: &Canvas, x: i32, y: i32, alpha: u8) -> bool {
    if win.is_null() { return false; }
    unsafe {
        let blend = BLENDFUNCTION { op: 0, flags: 0, alpha, format: 1 };
        let pos = POINT { x, y };
        let size = SIZE { cx: c.w, cy: c.h };
        let src = POINT::default();
        if UpdateLayeredWindow(win, std::ptr::null_mut(), &pos, &size, c.dc, &src, 0, &blend, 2) == 0 { return false; }
        SetWindowPos(win, -1isize as HANDLE, 0, 0, 0, 0, 0x1 | 0x2 | 0x10 | 0x40) != 0
    }
}

fn new_window(class: &[u16]) -> HANDLE {
    // layered | transparent (clicks pass) | topmost | toolwindow | noactivate
    unsafe {
        CreateWindowExW(0x80000 | 0x20 | 0x8 | 0x80 | 0x0800_0000, class.as_ptr(), class.as_ptr(), 0x8000_0000,
            0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null_mut())
    }
}

/// An Xbox-like two-note chime (synthesised), as an in-memory WAV.
fn chime() -> Vec<u8> {
    let rate = 44100u32;
    let n = (rate as f32 * 1.1) as usize;
    let mut pcm = Vec::with_capacity(n * 2);
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let note = |start: f32, f: f32| {
            if t < start { return 0.0; }
            let u = t - start;
            let env = (u / 0.006).min(1.0) * (-u / 0.28).exp();
            env * ((std::f32::consts::TAU * f * u).sin() + 0.3 * (std::f32::consts::TAU * 2.0 * f * u).sin())
        };
        let v = 0.22 * (note(0.0, 987.8) + note(0.11, 1318.5));
        pcm.extend_from_slice(&((v.clamp(-1.0, 1.0) * 32000.0) as i16).to_le_bytes());
    }
    let mut w = Vec::new();
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * 2).to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    w.extend_from_slice(&pcm);
    w
}

// XInputGetStateEx (ordinal 100) uses the same XINPUT_STATE layout as
// XInputGetState and exposes the otherwise hidden Guide bit (0x0400).
// The extended entry point is undocumented; fall back to the public API.
const PAD_GUIDE: u16 = 0x0400;
type GetPadState = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;
struct Pad { get: Option<GetPadState>, guide_available: bool }

impl Pad {
    fn new() -> Pad {
        unsafe {
            let m = LoadLibraryW(wide("xinput1_4.dll").as_ptr());
            if m.is_null() {
                log("controller: XInput 1.4 unavailable; keyboard remains active");
                return Pad { get: None, guide_available: false };
            }
            // GetProcAddress accepts a low-word ordinal (high word zero).
            let extended = GetProcAddress(m, 100usize as *const u8);
            let guide_available = !extended.is_null();
            let f = if guide_available { extended } else { GetProcAddress(m, b"XInputGetState\0".as_ptr()) };
            log(if guide_available { "controller: XInputGetStateEx ordinal 100 available; Guide enabled" }
                else { "controller: Guide API unavailable; standard XInput / fallback chord" });
            Pad { get: (!f.is_null()).then(|| std::mem::transmute::<*mut c_void, GetPadState>(f)), guide_available }
        }
    }
    fn buttons(&self) -> [u16;4] {
        let Some(get) = self.get else { return [0;4] };
        let mut all = [0;4];
        for i in 0..4 {
            let mut state = XINPUT_STATE::default();
            if unsafe { get(i, &mut state) } == 0 {
                all[i as usize] = if self.guide_available { state.buttons } else { state.buttons & !PAD_GUIDE };
            }
        }
        all
    }
}

// Experimental native pause via the game's ordinary Escape binding. The state
// RVAs are documented in larp-amd commit 42f2cf5, mousehook.rs. Never write
// these flags or suspend game threads. ReadProcessMemory fails closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct PauseState { player: u64, user: u8, menu: u8, system: u8, frontend: u8, extra: u32 }
impl PauseState {
    fn running(self) -> bool { self.player != 0 && self.user == 0 && self.menu == 0 && self.system == 0 && self.frontend == 0 && self.extra == 0 }
    fn native_paused(self) -> bool { self.player != 0 && self.system == 0 && (self.user != 0 || self.menu != 0) }
}
fn read_game<const N: usize>(base: usize, offset: usize) -> Option<[u8; N]> {
    if base == 0 || offset.checked_add(N)? > 184995840 { return None; }
    let address = base.checked_add(offset)?;
    let mut out = [0u8; N];
    let mut count = 0usize;
    let ok = unsafe { ReadProcessMemory(GetCurrentProcess(), address as *const c_void, out.as_mut_ptr().cast(), N, &mut count) };
    (ok != 0 && count == N).then_some(out)
}
fn pause_state() -> Option<PauseState> {
    let base = PAUSE_BASE.load(Ordering::Acquire);
    let p = PauseState {
        player: u64::from_le_bytes(read_game::<8>(base, 0x0ab5_6e38)?),
        user: read_game::<1>(base, 0x0abb_e2e0)?[0],
        menu: read_game::<1>(base, 0x0abb_e2e1)?[0],
        system: read_game::<1>(base, 0x0744_6278)?[0],
        frontend: read_game::<1>(base, 0x0984_8c01)?[0],
        extra: u32::from_le_bytes(read_game::<4>(base, 0x0745_3ed0)?),
    };
    // Reject nonsensical values instead of guessing at a different build.
    (p.user <= 1 && p.menu <= 1 && p.system <= 1 && p.frontend <= 1).then_some(p)
}
fn game_focused(game: HANDLE) -> bool { !game.is_null() && unsafe { GetForegroundWindow() } == game }
fn escape_pulse(game: HANDLE, expected: PauseState) -> bool {
    // Ctrl+Shift+Escape would open Task Manager. Wait for the opening chord to
    // be released, and never send input if focus or native state has changed.
    let start = Instant::now();
    loop {
        if !game_focused(game) { return false; }
        let held = [0x10,0x11,0x12,0x5b,0x5c,0x1b].iter().any(|&k| unsafe { GetAsyncKeyState(k) } as u16 & 0x8000 != 0);
        if !held { break; }
        if start.elapsed() > Duration::from_millis(1500) { return false; }
        std::thread::sleep(Duration::from_millis(20));
    }
    if !game_focused(game) || pause_state() != Some(expected) { return false; }
    // Initialize the full union, including the unused bytes.
    let send = |flags| {
        let mut data = INPUTDATA { alignment_and_size: [0; 4] };
        data.key = KEYBDINPUT { vk: 0x1b, scan: 0, flags, time: 0, extra: 0 };
        let input = INPUT { kind: 1, data };
        (unsafe { SendInput(1, &input, std::mem::size_of::<INPUT>() as i32) }) == 1
    };
    if !send(0) { return false; }
    std::thread::sleep(Duration::from_millis(100));
    // Always release a key we pressed, even if focus was lost.
    if !send(2) { let _ = send(2); return false; }
    true
}
fn request_native_pause(game: HANDLE) -> Option<PauseState> {
    let Some(before) = pause_state() else { log("pause: unsupported or unreadable native state; no input sent"); return None; };
    if !before.running() { log("pause: existing menu/pause or no gameplay; no input sent"); return None; }
    if !escape_pulse(game,before) { log("pause: Escape request skipped/failed"); return None; }
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1200) && game_focused(game) {
        if let Some(p) = pause_state() {
            if p.player == before.player && p.native_paused() {
                log("pause: native pause confirmed; automatic resume armed");
                return Some(p);
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    log("pause: native pause not confirmed; no automatic resume");
    None
}
fn release_native_pause(game: HANDLE, owned: PauseState) {
    // B may have already resumed the native menu. Wait briefly, then only
    // send Escape if we still see the same pause and the game owns focus.
    std::thread::sleep(Duration::from_millis(180));
    if !game_focused(game) { log("pause: focus lost; resume manually"); return; }
    let Some(p) = pause_state() else { log("pause: state unavailable; resume manually"); return; };
    if p.running() { log("pause: already resumed"); return; }
    if p != owned || !p.native_paused() { log("pause: state changed; resume manually"); return; }
    if !escape_pulse(game,p) { log("pause: resume request skipped/failed; resume manually"); return; }
    let start=Instant::now();
    while start.elapsed() < Duration::from_millis(1200) && game_focused(game) {
        if pause_state().is_some_and(|p| p.running()) { log("pause: native resume confirmed"); return; }
        std::thread::sleep(Duration::from_millis(30));
    }
    log("pause: resume not confirmed; resume manually if needed");
}
#[cfg(test)]
mod native_pause_tests {
    use super::*;
    #[test] fn win64_input_layout() { assert_eq!(std::mem::size_of::<KEYBDINPUT>(),24); assert_eq!(std::mem::size_of::<INPUT>(),40); }
    #[test] fn no_resume_without_owned_native_pause() {
        let mut p=PauseState { player:1,user:0,menu:0,system:0,frontend:0,extra:0 };
        assert!(p.running()); assert!(!p.native_paused()); p.menu=1;
        assert!(!p.running()); assert!(p.native_paused()); p.system=1; assert!(!p.native_paused());
    }
}

const TOAST_IN: f32 = 0.18;
const TOAST_OUT: f32 = 0.22;

/// Top-left of a `w` x `h` toast in `area`, `margin` in from the edges of `corner`. The caller
/// checks that the toast fits in `area`.
fn toast_origin(area: RECT, w: i32, h: i32, margin: i32, corner: Corner) -> (i32, i32) {
    let right = matches!(corner, Corner::TopRight | Corner::BottomRight);
    let bottom = matches!(corner, Corner::BottomLeft | Corner::BottomRight);
    let x = if right { (area.right-w-margin).max(area.left) } else { (area.left+margin).min(area.right-w) };
    let y = if bottom { (area.bottom-h-margin).max(area.top) } else { (area.top+margin).min(area.bottom-h) };
    (x, y)
}

/// The client area that a toast uses: without the open drawer, if the toast still fits there.
fn toast_area(client: RECT, drawer_w: i32, side: Side, toast_w: i32) -> RECT {
    let mut area = client;
    match side {
        Side::Left => area.left += drawer_w,
        Side::Right => area.right -= drawer_w,
    }
    if area.right - area.left >= toast_w { area } else { client }
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    #[test]
    fn toasts_go_to_the_corner_and_avoid_the_open_drawer() {
        let r = RECT { left: 100, top: 50, right: 1700, bottom: 950 };
        assert_eq!(toast_origin(r, 420, 92, 24, Corner::TopRight), (1256, 74));
        assert_eq!(toast_origin(r, 420, 92, 24, Corner::TopLeft), (124, 74));
        assert_eq!(toast_origin(r, 420, 92, 24, Corner::BottomLeft), (124, 834));
        assert_eq!(toast_origin(r, 420, 92, 24, Corner::BottomRight), (1256, 834));
        // A margin larger than the room left keeps the toast inside the area.
        let small = RECT { left: 0, top: 0, right: 430, bottom: 100 };
        assert_eq!(toast_origin(small, 420, 92, 24, Corner::BottomRight), (0, 0));
        assert_eq!(toast_origin(small, 420, 92, 24, Corner::TopLeft), (10, 8));
        // The open drawer's side is left out, unless the toast would not fit next to it.
        assert_eq!(toast_area(r, 344, Side::Left, 420), RECT { left: 444, ..r });
        assert_eq!(toast_area(r, 344, Side::Right, 420), RECT { right: 1356, ..r });
        assert_eq!(toast_area(r, 1300, Side::Left, 420), r);
        assert_eq!(toast_area(r, 0, Side::Right, 420), r);
    }
}

fn ui(rx: Receiver<(u32, u32)>) {
    log("PORTABLE PREVIEW 0.12 NATIVE PAUSE TEST: startup");
    log("toast preview hotkey: Ctrl+Shift+Alt+T (visual/audio only; panel may be open)");
    log("theme hotkeys: Ctrl+Shift+F9 next theme, Ctrl+Shift+Alt+E export the active theme");
    let class = wide("VictoryAchievements");
    let wc = WNDCLASSW { style: 0, wndproc, cls_extra: 0, wnd_extra: 0, instance: unsafe { GetModuleHandleW(std::ptr::null()) },
        icon: std::ptr::null_mut(), cursor: std::ptr::null_mut(), background: std::ptr::null_mut(),
        menu_name: std::ptr::null(), class_name: class.as_ptr() };
    unsafe { RegisterClassW(&wc) };
    let toast_win = new_window(&class);
    let list_win = new_window(&class);
    unsafe { OURS = [toast_win as usize, list_win as usize] };
    log(&format!("overlay windows: toast={} list={}", !toast_win.is_null(), !list_win.is_null()));

    let path = state::file();
    let first_run = !path.exists();
    let mut progress = std::fs::read_to_string(&path).map(|t| Progress::from_text(&t)).unwrap_or_else(|_| Progress::new());
    let (n, score) = progress.unlocked();
    log(&format!("loaded {n} unlocked, {score} G{}", if first_run { " (first run: no prior local progress; origin of events not yet known)" } else { "" }));
    let mut save_pending = false;
    let mut save_retry = Instant::now();
    let sound = chime();
    let sound_w: Vec<u16> = sound.chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).collect();

    let icons = crate::icons::load_all(&state::dir().join("icons"));
    log(&format!("{} icons", icons.iter().filter(|i| i.is_some()).count()));
    let mut themes = crate::theme_store::Themes::open(&state::dir());
    let mut settings = crate::settings::SettingsFile::open(&state::dir());
    let pad = Pad::new();
    let mut game: HANDLE = std::ptr::null_mut();
    let mut last_find = Instant::now() - Duration::from_secs(10);
    let mut queue: std::collections::VecDeque<usize> = Default::default();
    let mut toast: Option<(Canvas, Instant, f32, f32)> = None; // canvas, start, scale, seconds held
    let mut list_open = false;
    let mut was_open = false;
    let mut owned_pause: Option<PauseState> = None;
    let mut pause_poll = Instant::now();
    // settings.ini [drawer] pause_game; the older opt-out file still turns the pause off.
    let pause_opt_out = state::dir().join("disable-native-pause.txt").exists();
    if pause_opt_out { log("pause: disable-native-pause.txt found; native pause off"); }
    log(&format!("pause: experimental native Escape mode enabled={}", settings.get().pause_game && !pause_opt_out));
    let mut list_page = 0usize;
    let mut list_dirty = false;
    let mut last_list_rect: Option<(i32,i32,i32,i32)> = None;
    let mut toast_last_frame: Option<(i32,i32,u8)> = None;
    let mut prev_keys = [false; 6];
    let mut prev_pad = [0u16;4];
    let mut last_locale = Instant::now() - Duration::from_secs(5);
    let mut last_ui_locale = Instant::now() - Duration::from_secs(1);
    let mut previous_ui_read = None;
    let mut previous_locale_read: Option<Option<(crate::locale::Locale,u32)>> = None;
    log("title language: reading native SettingsProfileSettings; no Windows/LARP fallback");
    let mut last_stats = Instant::now();
    let mut previous_stats = None;

    loop {
        unsafe {
            let mut m: MSG = std::mem::zeroed();
            while PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, 1) != 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
        if game.is_null() || last_find.elapsed() > Duration::from_secs(3) {
            game = game_window();
            last_find = Instant::now();
        }

        if last_locale.elapsed() >= Duration::from_secs(5) {
            last_locale=Instant::now();
            let reading = crate::profile_language::read_saved();
            if previous_locale_read != Some(reading) {
                previous_locale_read = Some(reading);
                match reading {
                    Some((l,h)) => log(&format!("native title language: {l:?} hash=0x{h:08x} (SettingsProfileSettings)")),
                    None => log("native title language: profile unavailable, ambiguous or unrecognized"),
                }
            }
            // A temporary read failure during a profile write does not erase the last known language.
            if let Some((l,_))=reading { if l != crate::locale::active() { crate::locale::set(l); list_dirty = true; } }
        }
        if last_ui_locale.elapsed() >= Duration::from_secs(1) {
            last_ui_locale=Instant::now();
            let l=crate::ui_language::read();
            if previous_ui_read != Some(l) {
                previous_ui_read=Some(l);
                log(&format!("LARP interface language: {l:?} (F10 setting / startup language)"));
                crate::locale::set_ui(l); list_dirty=true;
            }
            // The selected theme file, theme.txt or settings.ini changed on disk.
            if themes.refresh() { list_dirty = true; }
            if settings.refresh() { list_dirty = true; }
        }
        if last_stats.elapsed() >= Duration::from_secs(30) {
            last_stats = Instant::now();
            let stats = capture_stats();
            if previous_stats != Some(stats) {
                previous_stats = Some(stats);
                log(&format!("capture stats: bytes_calls={} string_calls={} progress_bodies={} valid_events={} unparsed_bodies={}", stats[0], stats[1], stats[2], stats[3], stats[4]));
            }
        }
        // updates from the game
        let mut changed = false;
        while let Ok((id, pct)) = rx.try_recv() {
            if !(1..=crate::state::COUNT as u32).contains(&id) {
                continue;
            }
            let before = progress.items.get(id as usize - 1).copied();
            let newly = progress.apply(id, pct, now());
            let updated = progress.items.get(id as usize - 1).copied() != before;
            changed |= updated;
            if updated { log(&format!("achievement event: id={id} percent={pct}")); }
            if newly {
                log(&format!("unlocked id={id}; first observed locally (new vs historical not distinguishable)"));
                queue.push_back(id as usize - 1);
            }
        }
        if changed { save_pending = true; list_dirty = true; }
        if save_pending && Instant::now() >= save_retry {
            let tmp = path.with_extension("tmp");
            let result = std::fs::create_dir_all(state::dir())
                .and_then(|_| std::fs::write(&tmp, progress.to_text()))
                .and_then(|_| std::fs::rename(&tmp, &path));
            match result {
                Ok(()) => { save_pending = false; log("progress saved"); }
                Err(e) => { log(&format!("progress save failed: {e}; retry in 5s")); save_retry = Instant::now() + Duration::from_secs(5); }
            }
        }

        let rect = client(game);
        let focused = !game.is_null() && unsafe { GetForegroundWindow() } == game;
        let rect_key = rect.map(|r| (r.left,r.top,r.right,r.bottom));
        if rect_key != last_list_rect { list_dirty = true; last_list_rect = rect_key; }

        if pause_poll.elapsed() >= Duration::from_millis(250) {
            pause_poll = Instant::now();
            if let Some(owned) = owned_pause {
                if !focused || pause_state().map_or(true, |p| p.player != owned.player || !p.native_paused()) {
                    owned_pause = None;
                    log("pause: ownership lost; no automatic resume");
                }
            }
        }
        // input: Guide / Ctrl+Shift+F8 / fallback LB+RB+d-pad down toggle; PgUp/PgDn or d-pad page;
        // Ctrl+Shift+Alt+T toast preview; Ctrl+Shift+F9 next theme; Ctrl+Shift+Alt+E theme export
        let key = |vk: i32| unsafe { GetAsyncKeyState(vk) } as u16 & 0x8000 != 0;
        let keys = [focused && key(0x11) && key(0x10) && key(0x77), focused && key(0x21), focused && key(0x22), focused && key(0x11) && key(0x10) && key(0x12) && key(0x54),
            focused && key(0x11) && key(0x10) && key(0x78), focused && key(0x11) && key(0x10) && key(0x12) && key(0x45)];
        let pressed = |i: usize| keys[i] && !prev_keys[i];
        let b = pad.buttons();
        // Test each controller separately: never synthesize a chord from two devices.
        let pad_down = |mask: u16| focused && (0..4).any(|i| b[i] & mask == mask && prev_pad[i] & mask != mask);
        let guide_pressed = settings.get().guide_button && pad.guide_available && pad_down(PAD_GUIDE);
        let fallback_pressed = pad_down(0x2 | 0x100 | 0x200);
        let toggle = guide_pressed || pressed(0) || fallback_pressed;
        if toggle {
            list_open = !list_open;
            let source = if guide_pressed { "Xbox Guide" } else if pressed(0) { "keyboard" } else { "fallback chord" };
            log(&format!("menu toggle: open={list_open} source={source}"));
            list_dirty = true;
        } else if list_open {
            // B closes; d-pad left/up = previous, right/down = next. One step per press.
            // The opening chord takes precedence over d-pad navigation.
            if pad_down(0x2000) {
                list_open=false; list_dirty=true; log("menu closed by controller B");
            } else if (pressed(1) || pad_down(0x4) || pad_down(0x1)) && list_page > 0 {
                list_page -= 1; list_dirty = true;
            } else if (pressed(2) || pad_down(0x8) || pad_down(0x2)) && list_page + 1 < draw::pages() {
                list_page += 1; list_dirty = true;
            }
        }
        // Replay the real toast locally without modifying achievement state.
        // Keep the same queue and rendering/audio path, even with the drawer open.
        // Ignore repeat presses while a real or preview toast is pending/visible.
        if pressed(3) {
            if rect.is_none() || toast.is_some() || !queue.is_empty() {
                log("toast preview skipped: game window unavailable or toast busy");
            } else {
                queue.push_back(0); // id 1: visual/audio preview only
                log("toast preview: id=1 (visual/audio only; progress unchanged)");
            }
        }
        if pressed(4) {
            match themes.select_next() {
                Ok(()) => list_dirty = true,
                Err(e) => log(&format!("theme: cannot change the selection: {e}")),
            }
        }
        if pressed(5) {
            match themes.export() {
                Ok(path) => log(&format!("theme exported: {}", path.display())),
                Err(e) => log(&format!("theme export failed: {e}")),
            }
        }
        prev_keys = keys;
        prev_pad = b;

        // list
        match (list_open && focused, rect) {
            (true, Some(r)) if list_dirty => {
                let (cw,ch) = ((r.right-r.left) as f32,(r.bottom-r.top) as f32);
                let (s, height) = draw::drawer_geometry(cw,ch);
                log(&format!("menu render begin: page={list_page} scale={s}"));
                let side = settings.get().side;
                if let Some(c) = draw::list(&progress, &icons, list_page, s, height, side, themes.theme()) {
                    log("menu render OK; presenting");
                    let x = match side { Side::Left => r.left, Side::Right => (r.right-c.w).max(r.left) };
                    let y = r.top;
                    let ok = layer(list_win, &c, x, y, 255);
                    log(&format!("menu present result={ok}"));
                    if !ok { list_open = false; unsafe { ShowWindow(list_win,0) }; }
                } else {
                    log("menu render unavailable; closed safely");
                    unsafe { ShowWindow(list_win,0) };
                    list_open = false;
                }
                list_dirty = false;
            }
            (true, Some(_)) => {}
            _ => {
                if list_open && !focused {
                    list_open = false;
                }
                unsafe { ShowWindow(list_win, 0) };
                list_dirty = true;
            }
        }

        // Only request pause after the drawer has been presented successfully.
        // Close/focus loss/render failure all pass through this transition.
        if list_open != was_open {
            let pause_enabled = settings.get().pause_game && !pause_opt_out;
            if list_open && pause_enabled && focused && rect.is_some() {
                owned_pause = request_native_pause(game);
            } else if !list_open {
                if let Some(owned) = owned_pause.take() { release_native_pause(game,owned); }
            }
            was_open = list_open;
        }
        // toast
        if toast.is_none() {
            if let (true, Some(id), Some(r)) = (focused, queue.front().copied(), rect) {
                queue.pop_front();
                let s = draw::fit_scale((r.right-r.left) as f32,(r.bottom-r.top) as f32,draw::TOAST_W,draw::TOAST_H);
                if let Some(c) = draw::toast(id, icons.get(id).and_then(|i| i.as_ref()), s, themes.theme()) {
                    log(&format!("toast queued: id={}",id+1));
                    toast = Some((c, Instant::now(), s, settings.get().seconds));
                    toast_last_frame = None;
                    if settings.get().sound { unsafe { PlaySoundW(sound_w.as_ptr(), std::ptr::null_mut(), 0x4 | 0x1 | 0x2) }; }
                } else { log("toast render unavailable; progress preserved"); }
            }
        }
        if let Some((c, t0, s, hold)) = &toast {
            let (t, hold) = (t0.elapsed().as_secs_f32(), *hold);
            let linear = if t < TOAST_IN { t / TOAST_IN } else if t < TOAST_IN + hold { 1.0 } else { 1.0 - (t - TOAST_IN - hold) / TOAST_OUT };
            let v = linear.clamp(0.0,1.0);
            let a = v*v*(3.0-2.0*v); // subtle opacity fade only
            match rect {
                Some(r) if focused && c.w <= r.right-r.left && c.h <= r.bottom-r.top && t < TOAST_IN + hold + TOAST_OUT => {
                    let margin = (24.0*s).round() as i32;
                    let (cw, ch) = ((r.right-r.left) as f32, (r.bottom-r.top) as f32);
                    let drawer_w = if list_open { (draw::PANEL_W*draw::drawer_geometry(cw,ch).0).round() as i32 } else { 0 };
                    let area = toast_area(r, drawer_w, settings.get().side, c.w);
                    let (x, y) = toast_origin(area, c.w, c.h, margin, settings.get().corner);
                    let frame = (x,y,((a*255.0) as u8).max(1));
                    // During the hold, don't upload the same unchanged bitmap at 60 FPS.
                    if toast_last_frame != Some(frame) {
                        if !layer(toast_win,c,frame.0,frame.1,frame.2) {
                            log("toast present failed"); unsafe { ShowWindow(toast_win,0) }; toast=None;
                        } else { toast_last_frame=Some(frame); }
                    }
                }
                _ => { unsafe { ShowWindow(toast_win,0) }; toast=None; toast_last_frame=None; }
            }
        }

        std::thread::sleep(Duration::from_millis(if toast.is_some() { 16 } else { 40 }));
    }
}

/// Feeds an update as if the game had sent it (for testing outside the game).
pub fn inject(id: u32, pct: u32) {
    if let Some(tx) = TX.get() {
        let _ = tx.lock().map(|t| t.send((id, pct)));
    }
}

pub fn start() {
    let dir = state::dir();
    let _ = std::fs::create_dir_all(&dir);
    *LOG.lock().unwrap() = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("achievements.log")).ok();
    let (tx, rx) = channel();
    let _ = TX.set(Mutex::new(tx));
    std::thread::spawn(|| unsafe { install_hooks() });
    std::thread::spawn(move || ui(rx));
}

#[no_mangle]
extern "system" fn DllMain(_h: *mut c_void, reason: u32, _r: *mut c_void) -> i32 {
    if reason == 1 {
        start();
    }
    1
}
