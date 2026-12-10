//! Xbox-style toast and the achievements list, drawn into a 32-bit DIB: shapes in Rust
//! (antialiased), text with GDI, then the alpha mask is applied (premultiplied for UpdateLayeredWindow).
//! Colors, gradients, fonts and corner radii come from the active theme (see theme.rs).
use crate::data::LIST;
use crate::icons::Icon;
use crate::settings::Side;
use crate::state::Progress;
use crate::theme::{Color, Fill, Font, Theme};
use crate::win::*;
use std::ffi::c_void;

pub struct Canvas {
    pub dc: HANDLE,
    bmp: HANDLE,
    old: HANDLE,
    bits: *mut u32,
    pub w: i32,
    pub h: i32,
    mask: Vec<u8>,
}

/// A GDI font selected into the canvas; restores the previous font when dropped.
struct Selected {
    dc: HANDLE,
    font: HANDLE,
    old: HANDLE,
}

impl Drop for Selected {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.font);
        }
    }
}

/// Coverage of a rounded rectangle, for `paint`.
fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> impl Fn(f32, f32) -> f32 {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    move |px, py| {
        let qx = (px - (x + w / 2.0)).abs() - (w / 2.0 - r);
        let qy = (py - (y + h / 2.0)).abs() - (h / 2.0 - r);
        let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
        0.5 - d
    }
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Option<Canvas> {
        if w <= 0 || h <= 0 || w > 4096 || h > 4096 { return None; }
        let count = (w as usize).checked_mul(h as usize)?;
        let mut mask = Vec::new();
        mask.try_reserve_exact(count).ok()?;
        mask.resize(count, 0);
        unsafe {
            let bi = BITMAPINFOHEADER { size: 40, width: w, height: -h, planes: 1, bit_count: 32, compression: 0,
                size_image: 0, xppm: 0, yppm: 0, clr_used: 0, clr_important: 0 };
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() { crate::runtime::log("GDI CreateCompatibleDC failed"); return None; }
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(dc, &bi, 0, &mut bits, std::ptr::null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                crate::runtime::log("GDI CreateDIBSection failed");
                if !bmp.is_null() { DeleteObject(bmp); }
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp);
            if old.is_null() || old as isize == -1 {
                crate::runtime::log("GDI SelectObject failed");
                DeleteObject(bmp); DeleteDC(dc); return None;
            }
            SetBkMode(dc, 1); // TRANSPARENT
            std::ptr::write_bytes(bits as *mut u32, 0, count);
            Some(Canvas { dc, bmp, old, bits: bits as *mut u32, w, h, mask })
        }
    }

    fn px(&mut self) -> &mut [u32] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize) }
    }

    /// Paints coverage `cov(x, y)` in 0..=1 (centre of pixel) with `color(x, y)`, composited
    /// over what is there (source-over): the color's alpha decides how much shows through.
    fn paint(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, color: impl Fn(f32, f32) -> Color, cov: impl Fn(f32, f32) -> f32) {
        let (w, h) = (self.w, self.h);
        let xs = (x0.floor() as i32).max(0);
        let xe = (x1.ceil() as i32).min(w);
        let ys = (y0.floor() as i32).max(0);
        let ye = (y1.ceil() as i32).min(h);
        for y in ys..ye {
            for x in xs..xe {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let k = cov(fx, fy).clamp(0.0, 1.0);
                if k <= 0.0 {
                    continue;
                }
                let c = color(fx, fy);
                let s = k * c.a as f32 / 255.0;
                if s <= 0.0 {
                    continue;
                }
                let i = (y * w + x) as usize;
                let p = self.px()[i];
                let under = self.mask[i] as f32 / 255.0;
                let out = s + under * (1.0 - s);
                let (new, old) = (s / out, under * (1.0 - s) / out);
                let mix = |o: u32, n: u8| ((n as f32 * new + o as f32 * old + 0.5) as u32).min(255);
                let r = mix((p >> 16) & 255, c.r);
                let g = mix((p >> 8) & 255, c.g);
                let b = mix(p & 255, c.b);
                self.px()[i] = (r << 16) | (g << 8) | b;
                self.mask[i] = (out * 255.0 + 0.5) as u8;
            }
        }
    }

    pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Color) {
        self.paint(x, y, x + w, y + h, |_, _| c, rounded(x, y, w, h, r));
    }

    /// A rounded rectangle filled with a solid color or a gradient laid over it.
    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, f: &Fill) {
        self.paint(x, y, x + w, y + h, f.sampler(x, y, w, h), rounded(x, y, w, h, r));
    }

    fn disc(&mut self, cx: f32, cy: f32, r: f32, color: impl Fn(f32, f32) -> Color) {
        self.paint(cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0, color, |px, py| {
            r + 0.5 - ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
        });
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        self.disc(cx, cy, r, |_, _| c);
    }

    /// A ring of outer radius `r`; the inside stays as it was.
    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Color) {
        let inner = r - width;
        self.paint(cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0, |_, _| c, |px, py| {
            let d = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt();
            (r + 0.5 - d).min(d - inner + 0.5)
        });
    }

    /// A trophy: cup with handles, stem and base, inside a circle of radius `r`.
    pub fn trophy(&mut self, cx: f32, cy: f32, r: f32, fg: Color) {
        for side in [-1.0, 1.0] {
            self.ring(cx + side * 0.36 * r, cy - 0.22 * r, 0.2 * r, 0.1 * r, fg);
        }
        self.rrect(cx - 0.36 * r, cy - 0.5 * r, 0.72 * r, 0.62 * r, 0.3 * r, fg);
        self.rrect(cx - 0.36 * r, cy - 0.5 * r, 0.72 * r, 0.2 * r, 0.0, fg);
        self.rrect(cx - 0.07 * r, cy + 0.05 * r, 0.14 * r, 0.3 * r, 0.0, fg);
        self.rrect(cx - 0.3 * r, cy + 0.32 * r, 0.6 * r, 0.14 * r, 0.04 * r, fg);
    }

    /// A check mark drawn as two thick strokes.
    pub fn check(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        let t = 0.13 * r;
        let seg = |s: &mut Canvas, ax: f32, ay: f32, bx: f32, by: f32| {
            s.paint(ax.min(bx) - t, ay.min(by) - t, ax.max(bx) + t, ay.max(by) + t, |_, _| c, |px, py| {
                let (dx, dy) = (bx - ax, by - ay);
                let k = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                t + 0.5 - ((px - ax - k * dx).powi(2) + (py - ay - k * dy).powi(2)).sqrt()
            });
        };
        seg(self, cx - 0.45 * r, cy + 0.0 * r, cx - 0.12 * r, cy + 0.33 * r);
        seg(self, cx - 0.12 * r, cy + 0.33 * r, cx + 0.48 * r, cy - 0.3 * r);
    }

    /// An icon scaled into a `size` square with rounded corners (area-averaged); `tint` turns it
    /// gray and multiplies it by the tint (for locked achievements).
    pub fn image(&mut self, icon: &Icon, x: f32, y: f32, size: f32, r: f32, tint: Option<Color>) {
        if icon.w == 0 || icon.h == 0 || icon.w.checked_mul(icon.h) != Some(icon.px.len()) { return; }
        let n = size.round().max(1.0) as usize;
        let (x0, y0) = (x.round() as i32, y.round() as i32);
        for ty in 0..n {
            for tx in 0..n {
                // source box of this target pixel
                let sx0 = tx * icon.w / n;
                let sx1 = ((tx + 1) * icon.w / n).max(sx0 + 1);
                let sy0 = ty * icon.h / n;
                let sy1 = ((ty + 1) * icon.h / n).max(sy0 + 1);
                let mut acc = [0f32; 4];
                for sy in sy0..sy1 {
                    for sx in sx0..sx1 {
                        let p = icon.px[sy * icon.w + sx];
                        let a = p[3] as f32;
                        for c in 0..3 {
                            acc[c] += p[c] as f32 * a;
                        }
                        acc[3] += a;
                    }
                }
                if acc[3] <= 0.0 {
                    continue;
                }
                let cnt = ((sx1 - sx0) * (sy1 - sy0)) as f32;
                let (mut b, mut g, mut rr) = (acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3]);
                if let Some(t) = tint {
                    let l = 0.3 * rr + 0.59 * g + 0.11 * b;
                    b = l * t.b as f32 / 255.0;
                    g = l * t.g as f32 / 255.0;
                    rr = l * t.r as f32 / 255.0;
                }
                let alpha = acc[3] / cnt / 255.0;
                // rounded-square coverage
                let (cx, cy) = (tx as f32 + 0.5 - n as f32 / 2.0, ty as f32 + 0.5 - n as f32 / 2.0);
                let half = n as f32 / 2.0 - r;
                let (qx, qy) = (cx.abs() - half, cy.abs() - half);
                let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                let k = (0.5 - d).clamp(0.0, 1.0) * alpha;
                let (px, py) = (x0 + tx as i32, y0 + ty as i32);
                if k > 0.0 && px >= 0 && py >= 0 && px < self.w && py < self.h {
                    let col = Color { r: rr as u8, g: g as u8, b: b as u8, a: 255 };
                    let fx = px as f32;
                    let fy = py as f32;
                    self.paint(fx, fy, fx + 1.0, fy + 1.0, |_, _| col, |_, _| k);
                }
            }
        }
    }

    /// Selects the first installed face of `font` (CJK text uses a CJK face) at `px` pixels.
    fn font(&mut self, s: &str, px: f32, font: &Font) -> Option<Selected> {
        let cjk = s.chars().any(|ch| matches!(ch as u32, 0x3000..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af));
        let faces: Vec<&str> = if cjk {
            use crate::locale::{self, Locale};
            let lang = if s.chars().any(|ch| matches!(ch as u32, 0xac00..=0xd7af)) { Locale::Ko }
                else if s.chars().any(|ch| matches!(ch as u32, 0x3040..=0x30ff)) { Locale::Ja }
                else if matches!(locale::active(), Locale::ZhCn | Locale::ZhTw | Locale::Ja) { locale::active() }
                else { locale::ui() };
            vec![match lang { Locale::ZhCn => "Microsoft YaHei UI", Locale::ZhTw => "Microsoft JhengHei UI", Locale::Ja => "Yu Gothic UI", Locale::Ko => "Malgun Gothic", _ => "Segoe UI" }]
        } else {
            let faces: Vec<&str> = font.faces().collect();
            if faces.is_empty() { vec!["Segoe UI"] } else { faces }
        };
        for (i, face) in faces.iter().enumerate() {
            unsafe {
                let name = wide(face);
                let f = CreateFontW(-(px.round() as i32), 0, 0, 0, font.weight as i32, 0, 0, 0, 1, 0, 0, 5, 0, name.as_ptr());
                if f.is_null() { continue; }
                let old = SelectObject(self.dc, f);
                if old.is_null() || old as isize == -1 { DeleteObject(f); continue; }
                let selected = Selected { dc: self.dc, font: f, old };
                // GDI substitutes missing faces silently: keep this one only if it is the face asked for.
                let mut got = [0u16; 64];
                let n = GetTextFaceW(self.dc, got.len() as i32, got.as_mut_ptr()).clamp(0, got.len() as i32) as usize;
                let got = String::from_utf16_lossy(&got[..n]);
                if i + 1 == faces.len() || got.trim_end_matches('\0').eq_ignore_ascii_case(face) {
                    return Some(selected);
                }
            }
        }
        None
    }

    /// Text in a box; `fmt` is a DrawText format (DT_*). Text keeps the mask of what is under it;
    /// a translucent color is blended with what was there.
    pub fn text(&mut self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, font: &Font, c: Color, fmt: u32) {
        if s.is_empty() || c.a == 0 { return; }
        let s = if font.uppercase { s.to_uppercase() } else { s.to_owned() };
        let Some(_font) = self.font(&s, size * font.scale, font) else { return };
        let rect = RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 };
        let before = (c.a < 255).then(|| self.region(rect));
        unsafe {
            SetTextColor(self.dc, (c.b as u32) << 16 | (c.g as u32) << 8 | c.r as u32);
            let mut r = rect;
            let t = wide(&s);
            DrawTextW(self.dc, t.as_ptr(), (t.len()-1) as i32, &mut r, fmt | DT_NOPREFIX);
            GdiFlush(); // synchronize GDI writes before CPU pixel access
        }
        if let Some(before) = before {
            let a = c.a as u32;
            for (i, old) in self.indices(rect).zip(before) {
                let new = self.px()[i];
                let mix = |sh: u32| ((((new >> sh) & 255) * a + ((old >> sh) & 255) * (255 - a) + 127) / 255) << sh;
                self.px()[i] = mix(16) | mix(8) | mix(0);
            }
        }
    }

    /// Width of one line of text, in pixels.
    pub fn measure(&mut self, s: &str, size: f32, font: &Font) -> f32 {
        let s = if font.uppercase { s.to_uppercase() } else { s.to_owned() };
        let Some(_font) = self.font(&s, size * font.scale, font) else { return 0.0 };
        let mut r = RECT::default();
        let t = wide(&s);
        unsafe { DrawTextW(self.dc, t.as_ptr(), (t.len()-1) as i32, &mut r, DT_CALCRECT | DT_SINGLELINE | DT_NOPREFIX) };
        (r.right - r.left) as f32
    }

    /// Pixel indices of `r`, clipped to the canvas, row by row.
    fn indices(&self, r: RECT) -> impl Iterator<Item = usize> {
        let w = self.w;
        let (x0, x1) = (r.left.clamp(0, w), r.right.clamp(0, w));
        let (y0, y1) = (r.top.clamp(0, self.h), r.bottom.clamp(0, self.h));
        (y0..y1).flat_map(move |y| (x0..x1).map(move |x| (y * w + x) as usize))
    }

    fn region(&mut self, r: RECT) -> Vec<u32> {
        unsafe { GdiFlush() };
        let idx: Vec<usize> = self.indices(r).collect();
        let px = self.px();
        idx.into_iter().map(|i| px[i]).collect()
    }

    /// Premultiplies colours by the mask; call once, after all drawing.
    pub fn finish(&mut self) {
        unsafe { GdiFlush() };
        for i in 0..(self.w * self.h) as usize {
            let a = self.mask[i] as u32;
            let p = self.px()[i];
            let pm = |c: u32| (c * a + 127) / 255;
            self.px()[i] = a << 24 | pm((p >> 16) & 255) << 16 | pm((p >> 8) & 255) << 8 | pm(p & 255);
        }
    }

    /// Straight-alpha BGRA rows over a dark checker, for looking at a render outside the game.
    pub fn to_bmp(&mut self) -> Vec<u8> {
        let (w, h) = (self.w as usize, self.h as usize);
        let mut out = Vec::with_capacity(54 + w * h * 4);
        let size = (54 + w * h * 4) as u32;
        out.extend_from_slice(b"BM");
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0]);
        out.extend_from_slice(&(w as i32).to_le_bytes());
        out.extend_from_slice(&(-(h as i32)).to_le_bytes());
        out.extend_from_slice(&[1, 0, 32, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&[0; 20]);
        for y in 0..h {
            for x in 0..w {
                let p = self.px()[y * w + x];
                let a = (p >> 24) as f32 / 255.0;
                let bg = if (x / 16 + y / 16) % 2 == 0 { 90.0 } else { 140.0 };
                for sh in [0, 8, 16] {
                    out.push((((p >> sh) & 255) as f32 + bg * (1.0 - a)) as u8);
                }
                out.push(255);
            }
        }
        out
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}

pub const DT_CENTER: u32 = 0x1;
pub const DT_RIGHT: u32 = 0x2;
pub const DT_VCENTER: u32 = 0x4;
pub const DT_SINGLELINE: u32 = 0x20;
pub const DT_CALCRECT: u32 = 0x400;
pub const DT_NOPREFIX: u32 = 0x800;
pub const DT_END_ELLIPSIS: u32 = 0x8000;
const LINE: u32 = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;

// Compact edge-docked drawer; logical coordinates at 1080p.
pub const PANEL_W: f32 = 344.0;
pub const PANEL_H: f32 = 1080.0;
pub const TOAST_W: f32 = 420.0;
pub const TOAST_H: f32 = 92.0;
pub const PER_PAGE: usize = 12;
const WRAP: u32 = 0x10 | DT_END_ELLIPSIS;
const ROW_TOP: f32 = 136.0;
const ROW_H: f32 = 70.0;
const FOOTER_H: f32 = 46.0;

pub fn pages() -> usize { LIST.len().div_ceil(PER_PAGE) }

// Keep the full client height (within the existing DIB safety limit).
pub fn drawer_geometry(w: f32, h: f32) -> (f32, i32) {
    let height = h.clamp(1.0, 4096.0).round() as i32;
    let s = (height as f32 / PANEL_H).min(w.max(1.0) / PANEL_W);
    (s, height)
}

pub fn fit_scale(w: f32, h: f32, base_w: f32, base_h: f32) -> f32 {
    (h / 1080.0).min(w / 1920.0 * 1.35).min(2.0)
        .min((w - 16.0).max(1.0) / base_w)
        .min((h - 16.0).max(1.0) / base_h)
}

/// Compact toast: themed surface, original icon, no glow or decorative effects.
pub fn toast(id: usize, icon: Option<&Icon>, s: f32, theme: &Theme) -> Option<Canvas> {
    let (name, score, how) = crate::locale::entry(id);
    let (t, f) = (&theme.toast, &theme.fonts);
    let mut c = Canvas::new((TOAST_W*s).round() as i32, (TOAST_H*s).round() as i32)?;
    c.fill(0.0, 0.0, TOAST_W*s, TOAST_H*s, t.radius*s, &t.background);
    match icon {
        Some(i) => c.image(i, 14.0*s, 17.0*s, 58.0*s, t.icon_radius*s, None),
        None => { c.circle(43.0*s, 46.0*s, 24.0*s, t.accent); c.trophy(43.0*s, 46.0*s, 21.0*s, t.on_accent); }
    }
    c.text(crate::locale::text(crate::locale::Word::Unlocked), 84.0*s, 9.0*s, 252.0*s, 19.0*s, 12.0*s, &f.label, t.label, LINE);
    let points = format!("{score} G");
    if t.score_background.a > 0 {
        // A pill hugging the score, right-aligned where the plain score would end.
        let (pad, ph) = (9.0*s, 21.0*s);
        let pw = c.measure(&points, 13.0*s, &f.strong) + 2.0*pad;
        let px = 406.0*s - pw;
        c.rrect(px, 8.0*s, pw, ph, ph/2.0, t.score_background);
        c.text(&points, px, 8.0*s, pw, ph, 13.0*s, &f.strong, t.score, LINE | DT_CENTER);
    } else {
        c.text(&points, 341.0*s, 9.0*s, 65.0*s, 19.0*s, 13.0*s, &f.strong, t.score, LINE | DT_RIGHT);
    }
    c.text(&name, 84.0*s, 29.0*s, 322.0*s, 25.0*s, 19.0*s, &f.strong, t.title, LINE);
    c.text(&how, 84.0*s, 55.0*s, 322.0*s, 30.0*s, 12.0*s, &f.body, t.text, WRAP);
    c.finish();
    Some(c)
}

/// Full-height sidebar, no floating container or card backgrounds. `side` is the window edge
/// it is docked to; the edge line runs along the other, inner side.
pub fn list(p: &Progress, icons: &[Option<Icon>], page: usize, s: f32, height: i32, side: Side, theme: &Theme) -> Option<Canvas> {
    if !s.is_finite() || s <= 0.0 { return None; }
    let page = page.min(pages().saturating_sub(1));
    let mut c = Canvas::new((PANEL_W*s).round().max(1.0) as i32, height)?;
    let h = height as f32 / s;
    let (t, f) = (&theme.panel, &theme.fonts);
    c.fill(0.0, 0.0, PANEL_W*s, height as f32, 0.0, &t.background);
    // The background as it is at each pixel, for cutouts that must match it exactly.
    let backdrop = t.background.sampler(0.0, 0.0, PANEL_W*s, height as f32);
    let edge_x = match side { Side::Left => (PANEL_W-1.0)*s, Side::Right => 0.0 };
    c.rrect(edge_x, 0.0, s, height as f32, 0.0, t.edge);
    let (n, score) = p.unlocked();
    c.text(crate::locale::text(crate::locale::Word::Title), 16.0*s, 12.0*s, 312.0*s, 39.0*s, 23.0*s, &f.title, t.title, LINE);
    c.ring(29.0*s, 71.0*s, 13.0*s, 2.0*s, t.accent);
    c.text("G", 17.0*s, 59.0*s, 24.0*s, 24.0*s, 13.0*s, &f.strong, t.text, LINE | DT_CENTER);
    c.text(&format!("{score} / {}", crate::data::total_score()), 49.0*s, 59.0*s, 112.0*s, 24.0*s, 15.0*s, &f.strong, t.text, LINE);
    c.ring(186.0*s, 71.0*s, 13.0*s, 2.0*s, t.accent);
    c.trophy(186.0*s, 71.0*s, 14.0*s, t.text);
    c.text(&format!("{n} / {}", LIST.len()), 206.0*s, 59.0*s, 122.0*s, 24.0*s, 15.0*s, &f.strong, t.text, LINE);
    c.rrect(16.0*s, 94.0*s, 312.0*s, 3.0*s, 1.5*s, t.track);
    if n > 0 { c.rrect(16.0*s, 94.0*s, 312.0*s*n as f32/LIST.len() as f32, 3.0*s, 1.5*s, t.accent); }
    c.text(crate::locale::text(crate::locale::Word::All), 16.0*s, 106.0*s, 312.0*s, 23.0*s, 13.0*s, &f.label, t.label, LINE);
    for slot in 0..PER_PAGE {
        let i = page * PER_PAGE + slot;
        if i >= LIST.len() { break; }
        let (name, pts, how) = crate::locale::entry(i);
        let e = p.items[i];
        let done = e.unlocked_at != 0;
        let y = ROW_TOP + slot as f32 * ROW_H;
        let (ix, iy, sz) = (16.0*s, (y+8.0)*s, 34.0*s);
        if let Some(Some(icon)) = icons.get(i) { c.image(icon, ix, iy, sz, t.icon_radius*s, (!done).then_some(t.locked_icon)); }
        else if done { c.trophy(ix+sz/2.0, iy+sz/2.0, 15.0*s, t.text); }
        else { c.text("—", ix, iy, sz, sz, 13.0*s, &f.strong, t.muted, LINE | DT_CENTER); }
        if done {
            c.disc(47.0*s, (y+40.0)*s, 7.0*s, |x, y| backdrop(x, y).opaque());
            c.circle(47.0*s, (y+40.0)*s, 6.0*s, t.accent);
            c.check(47.0*s, (y+40.0)*s, 6.0*s, t.on_accent);
        }
        c.text(&name, 62.0*s, (y+4.0)*s, 210.0*s, 21.0*s, 14.0*s, &f.strong, t.text, LINE);
        c.text(&format!("{pts} G"), 275.0*s, (y+4.0)*s, 53.0*s, 21.0*s, 13.0*s, &f.body, if done { t.accent_text } else { t.muted }, LINE | DT_RIGHT);
        c.text(&how, 62.0*s, (y+26.0)*s, 266.0*s, 27.0*s, 12.0*s, &f.body, t.muted, WRAP);
        let pct = if done { 100 } else { e.pct.min(100) };
        let bar_w = if pct > 0 && !done { 220.0 } else { 266.0 };
        c.rrect(62.0*s, (y+59.0)*s, bar_w*s, 2.0*s, 1.0*s, t.track);
        if pct > 0 { c.rrect(62.0*s, (y+59.0)*s, bar_w*s*pct as f32/100.0, 2.0*s, 1.0*s, t.accent); }
        if pct > 0 && !done { c.text(&format!("{pct}%"), 284.0*s, (y+53.0)*s, 44.0*s, 14.0*s, 11.0*s, &f.body, t.muted, LINE | DT_RIGHT); }
    }
    let fy = h - FOOTER_H;
    c.rrect(16.0*s, fy*s, 312.0*s, s, 0.0, t.divider);
    c.text(&format!("{} / {}", page+1, pages()), 16.0*s, (fy+9.0)*s, 312.0*s, 26.0*s, 14.0*s, &f.strong, t.text, LINE | DT_CENTER);
    c.finish();
    Some(c)
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test]
    fn drawer_covers_all_achievements_and_fits_client() {
        assert_eq!(pages(), 5);
        assert_eq!(LIST.len() - (pages()-1)*PER_PAGE, 6);
        assert!(ROW_TOP + PER_PAGE as f32 * ROW_H <= PANEL_H-FOOTER_H);
        for (w,h) in [(640.0,360.0),(1280.0,720.0),(1920.0,1080.0),(3840.0,2160.0),(600.0,1000.0),(300.0,1080.0),(7680.0,4320.0)] {
            let (s, height) = drawer_geometry(w,h);
            assert!(s>0.0 && (PANEL_W*s).round() <= w && height as f32 <= h);
            assert_eq!(height, h.min(4096.0) as i32);
            assert!(ROW_TOP+PER_PAGE as f32*ROW_H <= height as f32/s-FOOTER_H+0.01);
            let ts = fit_scale(w,h,TOAST_W,TOAST_H);
            assert!(ts>0.0 && TOAST_W*ts <= w-15.0 && TOAST_H*ts <= h-15.0);
        }
    }

    /// The premultiplied pixel a fill sampler predicts.
    fn premultiplied(c: Color) -> [u32; 4] {
        let pm = |v: u8| (v as u32 * c.a as u32 + 127) / 255;
        [c.a as u32, pm(c.r), pm(c.g), pm(c.b)]
    }

    fn channels(p: u32) -> [u32; 4] {
        [p >> 24, (p >> 16) & 255, (p >> 8) & 255, p & 255]
    }

    #[test]
    fn translucent_text_blends_with_the_surface() {
        let font = crate::theme::Font { face: "Segoe UI".into(), weight: 700, scale: 1.0, uppercase: false };
        let brightest = |alpha: u8| {
            let mut c = Canvas::new(48, 32).expect("canvas");
            c.rrect(0.0, 0.0, 48.0, 32.0, 0.0, Color { r: 0, g: 0, b: 0, a: 255 });
            c.text("HI", 0.0, 0.0, 48.0, 32.0, 26.0, &font, Color { r: 255, g: 255, b: 255, a: alpha }, LINE | DT_CENTER);
            c.px().iter().map(|p| (p >> 8) & 255).max().unwrap()
        };
        assert!(brightest(255) >= 250);
        assert!((120..=136).contains(&brightest(128)), "{}", brightest(128));
        assert_eq!(brightest(0), 0);
    }

    #[test]
    fn themed_surfaces_use_the_theme_backgrounds() {
        let classic = Theme::parse(include_str!("../themes/classic.ini")).theme;
        let mut p = Progress::new();
        p.apply(1, 100, 5);
        p.apply(2, 40, 5);
        for theme in [Theme::builtin(), classic] {
            let at = theme.panel.background.sampler(0.0, 0.0, 344.0, 1080.0);
            let background = |c: &mut Canvas, x: usize, y: usize| {
                let (want, got) = (premultiplied(at(x as f32 + 0.5, y as f32 + 0.5)), channels(c.px()[y * 344 + x]));
                want.iter().zip(got).all(|(a, b)| a.abs_diff(b) <= 1)
            };
            for side in [Side::Left, Side::Right] {
                let mut c = list(&p, &[], 0, 1.0, 1080, side, &theme).expect("drawer canvas");
                assert_eq!((c.w, c.h), (344, 1080));
                // Margins left of the content: background only.
                for (x, y) in [(4, 4), (6, 540), (4, 1075)] {
                    assert!(background(&mut c, x, y), "{}: drawer ({x},{y})", theme.name);
                }
                // The edge line is on the inner side: away from the window edge.
                let (inner, outer) = if side == Side::Left { (343, 0) } else { (0, 343) };
                assert!(!background(&mut c, inner, 540) && background(&mut c, outer, 540), "{}: {side:?} edge", theme.name);
            }
            let mut t = toast(0, None, 1.0, &theme).expect("toast canvas");
            assert_eq!((t.w, t.h), (420, 92));
            let at = theme.toast.background.sampler(0.0, 0.0, 420.0, 92.0);
            let (want, got) = (premultiplied(at(200.5, 3.5)), channels(t.px()[3 * 420 + 200]));
            assert!(want.iter().zip(got).all(|(a, b)| a.abs_diff(b) <= 1), "{}: toast {got:?} != {want:?}", theme.name);
        }
    }
}
