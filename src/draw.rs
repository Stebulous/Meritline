//! Xbox-style toast and the achievements list, drawn into a 32-bit DIB: shapes in Rust
//! (antialiased), text with GDI, then the alpha mask is applied (premultiplied for UpdateLayeredWindow).
use crate::data::LIST;
use crate::icons::Icon;
use crate::state::Progress;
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

pub type Rgb = (u8, u8, u8);
const GREEN: Rgb = (0x16, 0x85, 0x2e);
const GREEN_LIGHT: Rgb = (0x86, 0xe0, 0x62);
const PANEL: Rgb = (0x17, 0x1a, 0x1e);
const CARD: Rgb = (0x24, 0x28, 0x2c);
const WHITE: Rgb = (0xff, 0xff, 0xff);
const GREY: Rgb = (0xb5, 0xba, 0xc2);
const DARK_GREY: Rgb = (0x43, 0x49, 0x4f);
const BORDER: Rgb = (0x40, 0x46, 0x4b);
const EARNED: Rgb = (0x21, 0x30, 0x26);
const EARNED_EDGE: Rgb = (0x42, 0x65, 0x42);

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

    /// Paints with coverage `cov(x, y)` in 0..=1 (centre of pixel), colour `c`, opacity `a`.
    fn paint(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, c: Rgb, a: u8, cov: impl Fn(f32, f32) -> f32) {
        let (w, h) = (self.w, self.h);
        let xs = (x0.floor() as i32).max(0);
        let xe = (x1.ceil() as i32).min(w);
        let ys = (y0.floor() as i32).max(0);
        let ye = (y1.ceil() as i32).min(h);
        for y in ys..ye {
            for x in xs..xe {
                let k = cov(x as f32 + 0.5, y as f32 + 0.5).clamp(0.0, 1.0);
                if k <= 0.0 {
                    continue;
                }
                let i = (y * w + x) as usize;
                let p = self.px()[i];
                let mix = |old: u32, new: u8| (old as f32 + (new as f32 - old as f32) * k) as u32;
                let r = mix((p >> 16) & 255, c.0);
                let g = mix((p >> 8) & 255, c.1);
                let b = mix(p & 255, c.2);
                self.px()[i] = (r << 16) | (g << 8) | b;
                let m = &mut self.mask[i];
                *m = (*m as f32 + (a as f32 - *m as f32).max(0.0) * k) as u8;
            }
        }
    }

    pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgb, a: u8) {
        let r = r.min(w / 2.0).min(h / 2.0);
        self.paint(x, y, x + w, y + h, c, a, |px, py| {
            let qx = (px - (x + w / 2.0)).abs() - (w / 2.0 - r);
            let qy = (py - (y + h / 2.0)).abs() - (h / 2.0 - r);
            let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
            0.5 - d
        });
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Rgb, a: u8) {
        self.paint(cx - r - 1.0, cy - r - 1.0, cx + r + 1.0, cy + r + 1.0, c, a, |px, py| {
            r + 0.5 - ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
        });
    }

    /// A trophy: cup with handles, stem and base, inside a circle of radius `r`.
    pub fn trophy(&mut self, cx: f32, cy: f32, r: f32, fg: Rgb, bg: Rgb) {
        for side in [-1.0, 1.0] {
            self.circle(cx + side * 0.36 * r, cy - 0.22 * r, 0.2 * r, fg, 255);
            self.circle(cx + side * 0.36 * r, cy - 0.22 * r, 0.1 * r, bg, 255);
        }
        self.rrect(cx - 0.36 * r, cy - 0.5 * r, 0.72 * r, 0.62 * r, 0.3 * r, fg, 255);
        self.rrect(cx - 0.36 * r, cy - 0.5 * r, 0.72 * r, 0.2 * r, 0.0, fg, 255);
        self.rrect(cx - 0.07 * r, cy + 0.05 * r, 0.14 * r, 0.3 * r, 0.0, fg, 255);
        self.rrect(cx - 0.3 * r, cy + 0.32 * r, 0.6 * r, 0.14 * r, 0.04 * r, fg, 255);
    }

    /// A check mark drawn as two thick strokes.
    pub fn check(&mut self, cx: f32, cy: f32, r: f32, c: Rgb) {
        let t = 0.13 * r;
        let seg = |s: &mut Canvas, ax: f32, ay: f32, bx: f32, by: f32| {
            s.paint(ax.min(bx) - t, ay.min(by) - t, ax.max(bx) + t, ay.max(by) + t, c, 255, |px, py| {
                let (dx, dy) = (bx - ax, by - ay);
                let k = (((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                t + 0.5 - ((px - ax - k * dx).powi(2) + (py - ay - k * dy).powi(2)).sqrt()
            });
        };
        seg(self, cx - 0.45 * r, cy + 0.0 * r, cx - 0.12 * r, cy + 0.33 * r);
        seg(self, cx - 0.12 * r, cy + 0.33 * r, cx + 0.48 * r, cy - 0.3 * r);
    }

    /// An icon scaled into a `size` square with rounded corners (area-averaged); `dim` greys and darkens it.
    pub fn image(&mut self, icon: &Icon, x: f32, y: f32, size: f32, r: f32, dim: bool) {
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
                if dim {
                    let l = 0.3 * rr + 0.59 * g + 0.11 * b;
                    b = l * 0.60;
                    g = l * 0.60;
                    rr = l * 0.60;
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
                    let col = (rr as u8, g as u8, b as u8);
                    let fx = px as f32;
                    let fy = py as f32;
                    self.paint(fx, fy, fx + 1.0, fy + 1.0, col, 255, |_, _| k);
                }
            }
        }
    }

    /// Text in a box; `fmt` is a DrawText format (DT_*). Text keeps the mask of what is under it.
    pub fn text(&mut self, s: &str, x: f32, y: f32, w: f32, h: f32, size: f32, bold: bool, c: Rgb, fmt: u32) {
        if s.is_empty() { return; }
        unsafe {
            let cjk = s.chars().any(|ch| matches!(ch as u32, 0x3000..=0x30ff | 0x3400..=0x9fff | 0xac00..=0xd7af));
            let lang = if cjk {
                if s.chars().any(|ch| matches!(ch as u32,0xac00..=0xd7af)) { crate::locale::Locale::Ko }
                else if s.chars().any(|ch| matches!(ch as u32,0x3040..=0x30ff)) { crate::locale::Locale::Ja }
                else if matches!(crate::locale::active(),crate::locale::Locale::ZhCn|crate::locale::Locale::ZhTw|crate::locale::Locale::Ja) { crate::locale::active() }
                else { crate::locale::ui() }
            } else { crate::locale::Locale::Unknown };
            let face = wide(match lang { crate::locale::Locale::ZhCn=>"Microsoft YaHei UI", crate::locale::Locale::ZhTw=>"Microsoft JhengHei UI", crate::locale::Locale::Ja=>"Yu Gothic UI", crate::locale::Locale::Ko=>"Malgun Gothic", _=>"Segoe UI" });
            let f = CreateFontW(-(size.round() as i32), 0, 0, 0, if bold { 600 } else { 400 }, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
            if f.is_null() { return; }
            let old = SelectObject(self.dc, f);
            if old.is_null() || old as isize == -1 { DeleteObject(f); return; }
            SetTextColor(self.dc, (c.2 as u32) << 16 | (c.1 as u32) << 8 | c.0 as u32);
            let mut r = RECT { left: x as i32, top: y as i32, right: (x + w) as i32, bottom: (y + h) as i32 };
            let t = wide(s);
            DrawTextW(self.dc, t.as_ptr(), (t.len()-1) as i32, &mut r, fmt | DT_NOPREFIX);
            GdiFlush(); // synchronize GDI writes before CPU pixel access
            SelectObject(self.dc, old);
            DeleteObject(f);
        }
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
const ROW_TOP: f32 = 182.0;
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

/// Compact toast, flat dark surface, original icon and no glow or decorative effects.
pub fn toast(id: usize, icon: Option<&Icon>, s: f32) -> Option<Canvas> {
    toast_with_preview(id,icon,s,false)
}
pub fn toast_with_preview(id: usize, icon: Option<&Icon>, s: f32, preview:bool) -> Option<Canvas> {
    let (name, score, how) = crate::locale::entry(id);
    let mut c = Canvas::new((TOAST_W*s).round() as i32, (TOAST_H*s).round() as i32)?;
    c.rrect(0.0, 0.0, TOAST_W*s, TOAST_H*s, 8.0*s, (29,30,31), 247);
    match icon {
        Some(i) => c.image(i, 14.0*s, 17.0*s, 58.0*s, 5.0*s, false),
        None => { c.circle(43.0*s, 46.0*s, 24.0*s, GREEN, 255); c.trophy(43.0*s, 46.0*s, 21.0*s, WHITE, GREEN); }
    }
    c.text(if preview {crate::settings::tr("Notification preview","Notificação de teste")}else{crate::locale::text(crate::locale::Word::Unlocked)}, 84.0*s, 9.0*s, 252.0*s, 19.0*s, 12.0*s, false, GREY, LINE);
    c.text(&format!("{score} G"), 341.0*s, 9.0*s, 65.0*s, 19.0*s, 13.0*s, true, GREEN_LIGHT, LINE | DT_RIGHT);
    c.text(&name, 84.0*s, 29.0*s, 322.0*s, 25.0*s, 19.0*s, true, WHITE, LINE);
    c.text(&how, 84.0*s, 55.0*s, 322.0*s, 30.0*s, 12.0*s, false, GREY, WRAP);
    c.finish();
    Some(c)
}

/// Full-height flat sidebar, no floating container or card backgrounds.
pub fn list(p: &Progress, icons: &[Option<Icon>], page: usize, s: f32, height: i32) -> Option<Canvas> {
    list_with_hint(p,icons,page,s,height,true,&crate::settings::Preferences::default())
}
pub fn list_with_hint(p: &Progress, icons: &[Option<Icon>], page: usize, s: f32, height: i32, controller_hint:bool,prefs:&crate::settings::Preferences) -> Option<Canvas> {
    if !s.is_finite() || s <= 0.0 { return None; }
    let page = page.min(pages().saturating_sub(1));
    let mut c = Canvas::new((PANEL_W*s).round().max(1.0) as i32, height)?;
    let h = height as f32 / s;
    let bg = (26, 27, 28);
    let line = (55, 57, 58);
    let accent = (82, 174, 99);
    c.rrect(0.0, 0.0, PANEL_W*s, height as f32, 0.0, bg, 247);
    c.rrect((PANEL_W-1.0)*s, 0.0, s, height as f32, 0.0, line, 255);
    let (n, score) = p.unlocked();
    navigation(&mut c,s,controller_hint,prefs,false);
    c.text(crate::locale::text(crate::locale::Word::Title), 16.0*s, 62.0*s, 312.0*s, 31.0*s, 23.0*s, true, WHITE, LINE);
    c.circle(29.0*s, 117.0*s, 13.0*s, accent, 255);
    c.circle(29.0*s, 117.0*s, 11.0*s, bg, 255);
    c.text("G", 17.0*s, 105.0*s, 24.0*s, 24.0*s, 13.0*s, true, WHITE, LINE | DT_CENTER);
    c.text(&format!("{score} / {}", crate::data::total_score()), 49.0*s, 105.0*s, 112.0*s, 24.0*s, 15.0*s, true, WHITE, LINE);
    c.circle(186.0*s, 117.0*s, 13.0*s, accent, 255);
    c.circle(186.0*s, 117.0*s, 11.0*s, bg, 255);
    c.trophy(186.0*s, 117.0*s, 14.0*s, WHITE, bg);
    c.text(&format!("{n} / {}", LIST.len()), 206.0*s, 105.0*s, 122.0*s, 24.0*s, 15.0*s, true, WHITE, LINE);
    c.rrect(16.0*s, 140.0*s, 312.0*s, 3.0*s, 1.5*s, line, 255);
    if n > 0 { c.rrect(16.0*s, 140.0*s, 312.0*s*n as f32/LIST.len() as f32, 3.0*s, 1.5*s, accent, 255); }
    c.text(crate::locale::text(crate::locale::Word::All), 16.0*s, 152.0*s, 312.0*s, 23.0*s, 13.0*s, false, GREY, LINE);
    for slot in 0..PER_PAGE {
        let i = page * PER_PAGE + slot;
        if i >= LIST.len() { break; }
        let (name, pts, how) = crate::locale::entry(i);
        let e = p.items[i];
        let done = e.unlocked_at != 0;
        let y = ROW_TOP + slot as f32 * ROW_H;
        let (ix, iy, sz) = (16.0*s, (y+8.0)*s, 34.0*s);
        if let Some(Some(icon)) = icons.get(i) { c.image(icon, ix, iy, sz, 4.0*s, !done); }
        else if done { c.trophy(ix+sz/2.0, iy+sz/2.0, 15.0*s, WHITE, bg); }
        else { c.text("—", ix, iy, sz, sz, 13.0*s, true, GREY, LINE | DT_CENTER); }
        if done {
            c.circle(47.0*s, (y+40.0)*s, 7.0*s, bg, 255);
            c.circle(47.0*s, (y+40.0)*s, 6.0*s, accent, 255);
            c.check(47.0*s, (y+40.0)*s, 6.0*s, WHITE);
        }
        c.text(&name, 62.0*s, (y+4.0)*s, 210.0*s, 21.0*s, 14.0*s, true, WHITE, LINE);
        c.text(&format!("{pts} G"), 275.0*s, (y+4.0)*s, 53.0*s, 21.0*s, 13.0*s, false, if done { accent } else { GREY }, LINE | DT_RIGHT);
        c.text(&how, 62.0*s, (y+26.0)*s, 266.0*s, 27.0*s, 12.0*s, false, GREY, WRAP);
        let pct = if done { 100 } else { e.pct.min(100) };
        let bar_w = if pct > 0 && !done { 220.0 } else { 266.0 };
        c.rrect(62.0*s, (y+59.0)*s, bar_w*s, 2.0*s, 1.0*s, line, 255);
        if pct > 0 { c.rrect(62.0*s, (y+59.0)*s, bar_w*s*pct as f32/100.0, 2.0*s, 1.0*s, accent, 255); }
        if pct > 0 && !done { c.text(&format!("{pct}%"), 284.0*s, (y+53.0)*s, 44.0*s, 14.0*s, 11.0*s, false, GREY, LINE | DT_RIGHT); }
    }
    let fy = h - FOOTER_H;
    c.rrect(16.0*s, fy*s, 312.0*s, s, 0.0, line, 255);
    c.text(&format!("{} / {}", page+1, pages()), 16.0*s, (fy+9.0)*s, 312.0*s, 26.0*s, 14.0*s, true, WHITE, LINE | DT_CENTER);
    c.finish();
    Some(c)
}


/// Monochrome gear; no font or external image dependency.
fn gear(c:&mut Canvas,x:f32,y:f32,s:f32,bg:Rgb,fg:Rgb) {
    for i in 0..8 { let a=i as f32*std::f32::consts::TAU/8.0; c.circle(x+a.cos()*8.0*s,y+a.sin()*8.0*s,2.5*s,fg,255); }
    c.circle(x,y,8.7*s,fg,255); c.circle(x,y,6.0*s,bg,255); c.circle(x,y,3.5*s,fg,255); c.circle(x,y,2.0*s,bg,255);
}
fn button_label(mask:u16,ps:bool)->String {
    use crate::settings as cfg;
    if !ps{return cfg::controller_name(mask);}
    if mask==0{return cfg::controller_name(mask);}
    [(cfg::GUIDE,"PS"),(0x100,"L1"),(0x200,"R1"),(0x10,"Options"),(0x20,"Share"),(0x40,"L3"),(0x80,"R3"),(1,"D-Pad ↑"),(2,"D-Pad ↓"),(4,"D-Pad ←"),(8,"D-Pad →"),(0x1000,"×"),(0x2000,"○"),(0x4000,"□"),(0x8000,"△")].into_iter().filter_map(|(bit,name)|(mask&bit!=0).then_some(name)).collect::<Vec<_>>().join(" + ")
}
fn pad_tokens(mask:u16,ps:bool)->Vec<String>{
    let prefix=if ps{"ps_"}else{"xb_"};
    [(0x400,"Guide"),(0x100,"LB"),(0x200,"RB"),(0x10,"Menu"),(0x20,"View"),(0x40,"LS"),(0x80,"RS"),(1,"D-Up"),(2,"D-Down"),(4,"D-Left"),(8,"D-Right"),(0x1000,"A"),(0x2000,"B"),(0x4000,"X"),(0x8000,"Y")].into_iter().filter_map(|(bit,name)|(mask&bit!=0).then(||format!("{prefix}{name}"))).collect()
}
fn key_tokens(code:usize)->Vec<String>{crate::settings::shortcut_name(code).split(" + ").map(|x|format!("pc_{x}")).collect()}
fn prompt_width(tokens:&[String],label:&str)->f32 {
    if !tokens.is_empty()&&tokens.len()<=4&&tokens.iter().all(|x|crate::prompts::get(x).is_some()) { tokens.len() as f32*25.0+(tokens.len()-1) as f32*3.0 }
    else {(label.chars().count() as f32*5.5+8.0).clamp(24.0,112.0)}
}
fn prompt(c:&mut Canvas,x:f32,y:f32,s:f32,tokens:&[String],label:&str,w:f32){
    if !tokens.is_empty()&&tokens.len()<=4&&tokens.iter().all(|x|crate::prompts::get(x).is_some()){
        for (i,k) in tokens.iter().enumerate(){if let Some(icon)=crate::prompts::get(k){c.image(icon,(x+i as f32*28.0)*s,y*s,25.0*s,0.0,false);}}
    }else{
        c.rrect(x*s,(y+2.0)*s,w*s,21.0*s,3.0*s,(49,50,51),255);
        c.text(label,(x+2.0)*s,(y+2.0)*s,(w-4.0)*s,21.0*s,if label.len()>18{9.0*s}else{11.0*s},true,WHITE,LINE|DT_CENTER);
    }
}
fn nav_items(p:&crate::settings::Preferences,controller:bool)->(Vec<String>,String,Vec<String>,String){
    if controller {(pad_tokens(p.achievements_pad,p.ps_prompts),button_label(p.achievements_pad,p.ps_prompts),pad_tokens(p.settings_pad,p.ps_prompts),button_label(p.settings_pad,p.ps_prompts))}
    else {(key_tokens(p.achievements_key),crate::settings::shortcut_name(p.achievements_key),key_tokens(p.settings_key),crate::settings::shortcut_name(p.settings_key))}
}
pub fn nav_target(p:&crate::settings::Preferences,controller:bool,x:f32,y:f32)->Option<bool>{
    if !(8.0..40.0).contains(&y){return None;}
    let (l,ll,r,rl)=nav_items(p,controller);let lw=prompt_width(&l,&ll);let rw=prompt_width(&r,&rl);
    let split=16.0+lw+5.0+42.0+2.5;let end=16.0+lw+5.0+42.0+5.0+42.0+5.0+rw;
    if x>=16.0&&x<split{Some(false)}else if x>=split&&x<=end{Some(true)}else{None}
}
fn navigation(c:&mut Canvas,s:f32,controller:bool,p:&crate::settings::Preferences,settings:bool){
    let (l,ll,r,rl)=nav_items(p,controller);let lw=prompt_width(&l,&ll);let rw=prompt_width(&r,&rl);
    prompt(c,16.0,10.0,s,&l,&ll,lw);
    let start=16.0+lw+5.0;
    for (i,active) in [!settings,settings].into_iter().enumerate(){
        let x=start+i as f32*47.0;let bg=if active{(235,235,235)}else{(43,44,45)};let fg=if active{(28,29,30)}else{GREY};
        c.rrect(x*s,10.0*s,42.0*s,25.0*s,0.0,(72,73,74),255);
        c.rrect((x+1.0)*s,11.0*s,40.0*s,23.0*s,0.0,bg,255);
        if i==0{c.trophy((x+21.0)*s,22.5*s,17.0*s,fg,bg);}else{gear(c,(x+21.0)*s,22.5*s,0.8*s,bg,fg);}
    }
    prompt(c,start+94.0,10.0,s,&r,&rl,rw);
}
pub fn preferences(p:&crate::settings::Preferences,page:usize,selected:usize,s:f32,height:i32,saved:bool,capture:Option<Option<usize>>,pad_capture:Option<u16>,capture_error:bool,capture_settings:usize,controller_hint:bool,_gate_installed:bool)->Option<Canvas>{
    use crate::settings::{self as cfg,tr};
    let mut c=Canvas::new((PANEL_W*s).round().max(1.0) as i32,height)?;
    let h=height as f32/s; let bg=(26,27,28); let line=(55,57,58); let highlight=(38,40,41);
    c.rrect(0.0,0.0,PANEL_W*s,height as f32,0.0,bg,247);
    c.rrect((PANEL_W-1.0)*s,0.0,s,height as f32,0.0,line,255);
    navigation(&mut c,s,controller_hint,p,true);
    c.text(cfg::title(page),16.0*s,62.0*s,312.0*s,31.0*s,23.0*s,true,WHITE,LINE);
    c.rrect(16.0*s,108.0*s,312.0*s,s,0.0,line,255);
    if page==cfg::ROOT {
        let descriptions=[tr("Controller and keyboard shortcuts","Controle e atalhos do teclado"),tr("Unlock alerts and sounds","Avisos e sons de conquistas"),tr("Scale and opacity","Escala e opacidade"),tr("Automatic game pause","Pausa automática do jogo"),tr("Preferences only","Somente preferências")];
        let symbols=["⌨","♪","▣","◇","↺"];
        for i in 0..cfg::page_rows(page) {
            let y=cfg::row_top(page,i);
            if i==selected {c.rrect(8.0*s,y*s,328.0*s,62.0*s,2.0*s,highlight,255);c.rrect(8.0*s,(y+8.0)*s,2.0*s,46.0*s,0.0,WHITE,255);}
            let name=if i<4 {cfg::title(i+1)} else {tr("Restore defaults","Restaurar padrões")};
            c.text(symbols[i],16.0*s,(y+13.0)*s,30.0*s,32.0*s,20.0*s,false,GREY,LINE|DT_CENTER);
            c.text(name,57.0*s,(y+8.0)*s,236.0*s,24.0*s,16.0*s,true,WHITE,LINE);
            c.text(descriptions[i],57.0*s,(y+32.0)*s,240.0*s,20.0*s,12.0*s,false,GREY,LINE);
            if i<4 {c.text("›",302.0*s,(y+12.0)*s,26.0*s,32.0*s,23.0*s,false,GREY,LINE|DT_CENTER);}
            c.rrect(16.0*s,(y+62.0)*s,312.0*s,s,0.0,line,255);
        }
    } else {
        let on=|v:bool| if v {tr("On","Sim")}else{tr("Off","Não")};
        let reset=(tr("Restore defaults","Restaurar padrões"),String::new(),tr("This category only","Apenas esta categoria"));
        let entries:Vec<(&str,String,&str)>=match page {
            1=>vec![
                (tr("Controller","Controle"),button_label(p.controller,p.ps_prompts),""),
                (tr("Keyboard","Teclado"),cfg::shortcut_name(p.shortcut),""),
                (tr("Controller","Controle"),button_label(p.achievements_pad,p.ps_prompts),""),
                (tr("Keyboard","Teclado"),cfg::shortcut_name(p.achievements_key),""),
                (tr("Controller","Controle"),button_label(p.settings_pad,p.ps_prompts),""),
                (tr("Keyboard","Teclado"),cfg::shortcut_name(p.settings_key),""),
                (tr("Controller icons","Ícones do controle"),if p.ps_prompts{"PS".into()}else{"Xbox".into()},tr("PlayStation uses mapped XInput","PlayStation usa XInput emulado")),
                (if p.controller==0{tr("Restore Xbox Guide","Restaurar Xbox Guide")}else{tr("Disable controller shortcut","Desativar atalho do controle")},String::new(),tr("Keyboard access stays available","O atalho do teclado permanece ativo")),reset],
            2=>vec![(tr("Unlock notifications","Notificações"),on(p.notifications).into(),tr("Show achievement alerts","Exibir avisos de conquistas")),(tr("Notification sound","Som de notificação"),on(p.sound).into(),tr("Play the achievement chime","Reproduzir som de conquista")),(tr("Volume","Volume"),format!("{}%",p.volume_pct()),tr("Notification audio","Áudio das notificações")),(tr("Test notification","Testar notificação"),String::new(),tr("Preview the current sound and alert","Prévia do aviso e som atuais")),reset],
            3=>vec![(tr("Interface scale","Escala da interface"),format!("{}%",p.scale_pct()),tr("Relative to the game window","Relativa à janela do jogo")),(tr("Panel opacity","Opacidade do painel"),format!("{}%",p.opacity_pct()),tr("Sidebar transparency","Transparência da barra lateral")),reset],
            _=>vec![(tr("Automatic pause","Pausa automática"),on(p.pause).into(),tr("Applies next time you open","Vale na próxima abertura")),reset]
        };
        for (i,(name,value,desc)) in entries.iter().enumerate(){
            let y=cfg::row_top(page,i);
            let binding=page==1&&i<6;
            if binding {
                // Three action groups, each with its controller and keyboard bindings.
                if i%2==0 {
                    let group=[tr("Open / close overlay","Abrir / fechar painel"),tr("Go to achievements","Acessar conquistas"),tr("Go to settings","Acessar configurações")][i/2];
                    c.text(group,16.0*s,(y-24.0)*s,312.0*s,22.0*s,14.0*s,true,WHITE,LINE);
                }
                if i==selected {c.rrect(8.0*s,y*s,328.0*s,36.0*s,2.0*s,highlight,255);c.rrect(8.0*s,(y+5.0)*s,2.0*s,26.0*s,0.0,WHITE,255);}
                c.text(name,22.0*s,(y+5.0)*s,103.0*s,26.0*s,13.0*s,false,GREY,LINE);
                let target=i/2==capture_settings;
                let capturing=target&&(if i%2==0{pad_capture.is_some()}else{capture.is_some()});
                let display=if !capturing{value.clone()}else if i%2==0 {match pad_capture{Some(0)=>tr("Press buttons...","Pressione os botões...").into(),Some(mask)=>button_label(mask,p.ps_prompts),None=>value.clone()}}else{match capture {Some(Some(code))=>cfg::shortcut_name(code),Some(None)=>tr("Press keys...","Pressione as teclas...").into(),None=>value.clone()}};
                // Controller/keycap artwork is reserved for the top navigation bar.
                // Keep bindings and live capture feedback as plain, right-aligned text.
                c.text(&display,126.0*s,(y+5.0)*s,174.0*s,26.0*s,if display.chars().count()>22{11.0*s}else{13.0*s},false,WHITE,LINE|DT_RIGHT);
                if !capturing{c.text("›",306.0*s,(y+5.0)*s,20.0*s,26.0*s,18.0*s,false,GREY,LINE|DT_CENTER);}
                if i%2==1{c.rrect(16.0*s,(y+38.0)*s,312.0*s,s,0.0,line,255);}
                continue;
            }
            if i==selected {c.rrect(8.0*s,y*s,328.0*s,62.0*s,2.0*s,highlight,255);c.rrect(8.0*s,(y+8.0)*s,2.0*s,46.0*s,0.0,WHITE,255);}
            c.text(name,16.0*s,(y+5.0)*s,if value.is_empty(){284.0*s}else{206.0*s},23.0*s,if name.chars().count()>30{12.0*s}else{15.0*s},true,WHITE,LINE);
            if value.is_empty() {
                c.text("›",302.0*s,(y+8.0)*s,26.0*s,32.0*s,23.0*s,false,GREY,LINE|DT_CENTER);
                c.text(desc,16.0*s,(y+31.0)*s,312.0*s,30.0*s,12.0*s,false,GREY,WRAP);
            } else {
                c.text("‹",230.0*s,(y+5.0)*s,20.0*s,23.0*s,18.0*s,false,GREY,LINE|DT_CENTER);
                c.text(value,250.0*s,(y+5.0)*s,55.0*s,23.0*s,14.0*s,false,WHITE,LINE|DT_CENTER);
                c.text("›",305.0*s,(y+5.0)*s,23.0*s,23.0*s,18.0*s,false,GREY,LINE|DT_CENTER);
                c.text(desc,16.0*s,(y+31.0)*s,312.0*s,30.0*s,12.0*s,false,GREY,WRAP);
            }
            c.rrect(16.0*s,(y+62.0)*s,312.0*s,s,0.0,line,255);
        }
        if page==1 {
            let hint=if capture_error {tr("Reserved input. Try another shortcut.","Comando reservado. Tente outro atalho.")}else if pad_capture.is_some(){if p.ps_prompts{tr("Release to save · Circle or Esc cancels","Solte para salvar · Círculo ou Esc cancela")}else{tr("Release to save · B or Esc cancels","Solte para salvar · B ou Esc cancela")}}else if capture.is_some(){tr("Release keys to save · Esc to cancel","Solte para salvar · Esc cancela")}else{tr("Select shortcut to change it","Selecione o atalho para alterá-lo")};
            c.text(hint,16.0*s,(cfg::rows_end(page)+10.0)*s,312.0*s,36.0*s,12.0*s,false,GREY,WRAP);
        }
    }
    if !saved {c.text(tr("Could not save preferences","Não foi possível salvar"),16.0*s,(h-37.0)*s,312.0*s,26.0*s,12.0*s,false,GREY,LINE|DT_CENTER);}
    c.finish();Some(c)
}

#[cfg(test)]
mod layout_tests {
    use super::*;
    #[test] fn navigation_hit_targets() {
        let p=crate::settings::Preferences::default();
        for controller in [true,false] {assert_eq!(nav_target(&p,controller,20.0,20.0),Some(false));assert_eq!(nav_target(&p,controller,130.0,20.0),Some(true));assert_eq!(nav_target(&p,controller,130.0,55.0),None);}
    }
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
}
