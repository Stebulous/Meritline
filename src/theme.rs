//! Themes: the colors, gradients, fonts and corner radii of the drawer and the unlock toast.
//! A theme is a plain-text INI file (see themes/dusk.ini), so themes can be shared as files.
//! Keys that a file leaves out keep the built-in theme's values, and each problem in a file
//! becomes a warning instead of an error.
use crate::ini::{self, slot, Slot, Value};

/// The built-in default theme, embedded from the repository's themes folder.
pub const BUILTIN: &str = include_str!("../themes/dusk.ini");

const HEADER: &str = "\
# Meritline theme
#
# Import: put this file in %LOCALAPPDATA%\\victory\\Achievements\\themes, then press
# Ctrl+Shift+F9 in game until the theme shows. Ctrl+Shift+Alt+E exports the active theme
# to the same folder. Saved changes to the active theme show while the game runs.
#
# Colors are #RRGGBB, or #RRGGBBAA where AA is the opacity (ff solid, 00 invisible).
# \"none\" hides an element. A background is one color, or two comma-separated colors for a
# gradient. gradient_angle is in degrees, as in CSS: 0 is bottom to top, 90 is left to right.
# Fonts: face lists installed fonts in order of preference, weight is 100 to 900 (400 regular,
# 700 bold), scale multiplies the size (0.5 to 2), and uppercase is yes or no.
# Radii are in pixels at 1080p. Keys that are not in the file keep the default theme's values.
";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const NONE: Color = Color { r: 0, g: 0, b: 0, a: 0 };

    pub fn opaque(self) -> Color {
        Color { a: 255, ..self }
    }

    /// `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` (alpha last, as in CSS) or `none`.
    pub fn parse(s: &str) -> Option<Color> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("none") {
            return Some(Color::NONE);
        }
        let digits: Vec<u8> = s.strip_prefix('#')?.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
        let v: Vec<u8> = match digits.len() {
            3 | 4 => digits.iter().map(|d| d * 17).collect(),
            6 | 8 => digits.chunks(2).map(|p| p[0] * 16 + p[1]).collect(),
            _ => return None,
        };
        Some(Color { r: v[0], g: v[1], b: v[2], a: v.get(3).copied().unwrap_or(255) })
    }

    pub fn to_hex(self) -> String {
        match self {
            Color::NONE => "none".into(),
            Color { r, g, b, a: 255 } => format!("#{r:02x}{g:02x}{b:02x}"),
            Color { r, g, b, a } => format!("#{r:02x}{g:02x}{b:02x}{a:02x}"),
        }
    }
}

/// A solid color (`from == to`) or a linear gradient from `from` to `to` in the direction
/// `angle`, in degrees as in CSS (0 bottom to top, 90 left to right).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fill {
    pub from: Color,
    pub to: Color,
    pub angle: f32,
}

impl Fill {
    /// The color at a point, with the fill laid over the box (x, y, w, h) as CSS lays a
    /// linear-gradient over an element. Gradients are dithered by pixel position, so a sampler
    /// gives the same pixels wherever it paints (cutouts match the background exactly).
    pub fn sampler(&self, x: f32, y: f32, w: f32, h: f32) -> impl Fn(f32, f32) -> Color {
        let Fill { from, to, angle } = *self;
        let (sin, cos) = angle.to_radians().sin_cos();
        let len = (w * sin).abs() + (h * cos).abs();
        let (cx, cy) = (x + w / 2.0, y + h / 2.0);
        move |px, py| {
            if from == to || len <= 0.0 {
                return from;
            }
            let t = (((px - cx) * sin - (py - cy) * cos) / len + 0.5).clamp(0.0, 1.0);
            mix(from, to, t, dither(px, py))
        }
    }
}

/// Interpolates with premultiplied alpha (as CSS gradients do), adding `dither` before rounding.
fn mix(a: Color, b: Color, t: f32, dither: f32) -> Color {
    let (wa, wb) = (a.a as f32 * (1.0 - t), b.a as f32 * t);
    let alpha = wa + wb;
    if alpha <= 0.0 {
        return Color::NONE;
    }
    let q = |v: f32| (v + dither).round().clamp(0.0, 255.0) as u8;
    let ch = |x: u8, y: u8| q((x as f32 * wa + y as f32 * wb) / alpha);
    Color { r: ch(a.r, b.r), g: ch(a.g, b.g), b: ch(a.b, b.b), a: q(alpha) }
}

/// Ordered (4x4 Bayer) dither offset in -0.5..0.5 for the pixel at (px, py).
fn dither(px: f32, py: f32) -> f32 {
    const M: [u8; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
    let (x, y) = ((px.floor() as i32 & 3) as usize, (py.floor() as i32 & 3) as usize);
    (M[y * 4 + x] as f32 + 0.5) / 16.0 - 0.5
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    /// Comma-separated faces in order of preference.
    pub face: String,
    pub weight: u16,
    pub scale: f32,
    pub uppercase: bool,
}

impl Font {
    pub fn faces(&self) -> impl Iterator<Item = &str> {
        self.face.split(',').map(str::trim).filter(|f| !f.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fonts {
    pub title: Font,
    pub label: Font,
    pub body: Font,
    pub strong: Font,
}

/// The achievements drawer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Panel {
    pub background: Fill,
    pub edge: Color,
    pub title: Color,
    pub label: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub on_accent: Color,
    pub track: Color,
    pub divider: Color,
    pub locked_icon: Color,
    pub icon_radius: f32,
}

/// The unlock notification.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Toast {
    pub background: Fill,
    pub radius: f32,
    pub title: Color,
    pub label: Color,
    pub text: Color,
    pub score: Color,
    pub score_background: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub icon_radius: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub author: String,
    pub fonts: Fonts,
    pub panel: Panel,
    pub toast: Toast,
}

/// A parsed theme file. `warnings` are ready to log; `missing` lists the keys that were not
/// in the file (and kept the base theme's values).
pub struct Parsed {
    pub theme: Theme,
    pub warnings: Vec<String>,
    pub missing: Vec<String>,
}

impl Theme {
    /// The default theme (themes/dusk.ini, built into the DLL).
    pub fn builtin() -> Theme {
        Theme::parse_over(blank(), BUILTIN).theme
    }

    /// A theme file over the default theme.
    pub fn parse(text: &str) -> Parsed {
        Theme::parse_over(Theme::builtin(), text)
    }

    pub fn parse_over(base: Theme, text: &str) -> Parsed {
        let mut theme = base;
        let ini::Report { warnings, missing } = ini::apply(text, slots(&mut theme));
        Parsed { theme, warnings, missing }
    }

    /// The complete theme as a theme file (every key, with comments): the export format.
    pub fn to_ini(&self) -> String {
        let mut copy = self.clone();
        ini::write(HEADER, slots(&mut copy), section_doc)
    }
}

/// The starting point for the built-in theme file, which sets every key.
fn blank() -> Theme {
    let font = Font { face: "Segoe UI".into(), weight: 400, scale: 1.0, uppercase: false };
    Theme {
        name: String::new(),
        author: String::new(),
        fonts: Fonts { title: font.clone(), label: font.clone(), body: font.clone(), strong: font },
        panel: Panel::default(),
        toast: Toast::default(),
    }
}

fn section_doc(section: &str) -> Option<&'static str> {
    Some(match section {
        "font.title" => "Drawer title",
        "font.label" => "Section heading and the toast's \"Achievement unlocked\" line",
        "font.body" => "Descriptions, list scores and percentages",
        "font.strong" => "Achievement names, counters, the toast's score and the page number",
        "panel" => "Achievements drawer",
        "toast" => "Unlock notification",
        _ => return None,
    })
}

fn font_slots<'a>(section: &'static str, f: &'a mut Font) -> [Slot<'a>; 4] {
    [
        slot(section, "face", "", Value::Faces(&mut f.face)),
        slot(section, "weight", "", Value::Weight(&mut f.weight)),
        slot(section, "scale", "", Value::Number(&mut f.scale, 0.5, 2.0)),
        slot(section, "uppercase", "", Value::Flag(&mut f.uppercase)),
    ]
}

/// Every key of the file format, in file order: the one list that parsing, exporting and
/// the completeness test share.
fn slots(t: &mut Theme) -> Vec<Slot<'_>> {
    use Value::{Color as C, Colors, Number, Text};
    const R: f32 = 64.0;
    let (fonts, p, q) = (&mut t.fonts, &mut t.panel, &mut t.toast);
    let mut v = vec![slot("theme", "name", "", Text(&mut t.name)), slot("theme", "author", "", Text(&mut t.author))];
    v.extend(font_slots("font.title", &mut fonts.title));
    v.extend(font_slots("font.label", &mut fonts.label));
    v.extend(font_slots("font.body", &mut fonts.body));
    v.extend(font_slots("font.strong", &mut fonts.strong));
    v.extend([
        slot("panel", "background", "", Colors(&mut p.background.from, &mut p.background.to)),
        slot("panel", "gradient_angle", "", Number(&mut p.background.angle, -360.0, 360.0)),
        slot("panel", "edge", "Line along the drawer's inner edge", C(&mut p.edge)),
        slot("panel", "title", "", C(&mut p.title)),
        slot("panel", "label", "Section heading", C(&mut p.label)),
        slot("panel", "text", "Names, counters and the page number", C(&mut p.text)),
        slot("panel", "muted", "Descriptions, scores of locked achievements and percentages", C(&mut p.muted)),
        slot("panel", "accent", "Progress, badge rings and unlock marks", C(&mut p.accent)),
        slot("panel", "accent_text", "Scores of unlocked achievements", C(&mut p.accent_text)),
        slot("panel", "on_accent", "Check marks drawn on the accent", C(&mut p.on_accent)),
        slot("panel", "track", "Empty part of progress bars", C(&mut p.track)),
        slot("panel", "divider", "Line above the page number", C(&mut p.divider)),
        slot("panel", "locked_icon", "Tint of the gray icons of locked achievements", C(&mut p.locked_icon)),
        slot("panel", "icon_radius", "", Number(&mut p.icon_radius, 0.0, R)),
        slot("toast", "background", "", Colors(&mut q.background.from, &mut q.background.to)),
        slot("toast", "gradient_angle", "", Number(&mut q.background.angle, -360.0, 360.0)),
        slot("toast", "radius", "", Number(&mut q.radius, 0.0, R)),
        slot("toast", "title", "Achievement name", C(&mut q.title)),
        slot("toast", "label", "\"Achievement unlocked\" line", C(&mut q.label)),
        slot("toast", "text", "Description", C(&mut q.text)),
        slot("toast", "score", "Gamerscore", C(&mut q.score)),
        slot("toast", "score_background", "Pill behind the gamerscore, or none for plain text", C(&mut q.score_background)),
        slot("toast", "accent", "Circle behind the trophy that replaces a missing icon", C(&mut q.accent)),
        slot("toast", "on_accent", "That trophy", C(&mut q.on_accent)),
        slot("toast", "icon_radius", "", Number(&mut q.icon_radius, 0.0, R)),
    ]);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn classic() -> Theme {
        let parsed = Theme::parse(include_str!("../themes/classic.ini"));
        assert_eq!(parsed.warnings, Vec::<String>::new());
        assert_eq!(parsed.missing, Vec::<String>::new());
        parsed.theme
    }

    #[test]
    fn shipped_themes_are_complete_and_clean() {
        let parsed = Theme::parse_over(blank(), BUILTIN);
        assert_eq!(parsed.warnings, Vec::<String>::new());
        assert_eq!(parsed.missing, Vec::<String>::new(), "the built-in theme must set every key");
        assert_eq!(parsed.theme.name, "Dusk");
        let classic = classic();
        assert_eq!(classic.name, "Classic");
        assert_ne!(classic, Theme::builtin());
    }

    #[test]
    fn export_round_trips() {
        for theme in [Theme::builtin(), classic()] {
            let text = theme.to_ini();
            // Over a different base, so a key the export left out would show up as a difference.
            let other = if theme.name == "Dusk" { classic() } else { Theme::builtin() };
            let parsed = Theme::parse_over(other, &text);
            assert_eq!(parsed.warnings, Vec::<String>::new());
            assert_eq!(parsed.missing, Vec::<String>::new());
            assert_eq!(parsed.theme, theme);
        }
    }

    #[test]
    fn colors() {
        let c = |r, g, b, a| Some(Color { r, g, b, a });
        assert_eq!(Color::parse("#abc"), c(0xaa, 0xbb, 0xcc, 255));
        assert_eq!(Color::parse("#abc8"), c(0xaa, 0xbb, 0xcc, 0x88));
        assert_eq!(Color::parse(" #A1B2C3 "), c(0xa1, 0xb2, 0xc3, 255));
        assert_eq!(Color::parse("#a1b2c3d4"), c(0xa1, 0xb2, 0xc3, 0xd4));
        assert_eq!(Color::parse("None"), Some(Color::NONE));
        for bad in ["", "#", "#12", "#12345", "#1234567", "#123456789", "123456", "#ggg", "#１２３", "red"] {
            assert_eq!(Color::parse(bad), None, "{bad:?}");
        }
        for hex in ["#a1b2c3", "#a1b2c3d4", "none", "#00000001"] {
            assert_eq!(Color::parse(hex).unwrap().to_hex(), hex);
        }
    }

    #[test]
    fn partial_files_inherit_and_problems_are_warnings() {
        let text = "\u{feff}; comment\r\n# comment\r\n[Panel]\r\naccent = #ff0000 ; red\r\nACCENT_TEXT = \"#00ff00\"\r\n\
            title = red\r\nbackground = #000\r\n[toast]\r\nradius = 99\r\nnonsense\r\n[font.title]\r\nweight = 650\r\n\
            uppercase = maybe\r\nface = A, B , ,C\r\n[nowhere]\r\nkey = 1\r\n[panel\r\n";
        let parsed = Theme::parse(text);
        let base = Theme::builtin();
        let t = &parsed.theme;
        assert_eq!(t.panel.accent, Color::parse("#f00").unwrap());
        assert_eq!(t.panel.accent_text, Color::parse("#0f0").unwrap());
        assert_eq!(t.panel.title, base.panel.title);
        assert_eq!(t.panel.background, Fill { from: Color::parse("#000").unwrap(), to: Color::parse("#000").unwrap(), angle: base.panel.background.angle });
        assert_eq!(t.toast.radius, base.toast.radius);
        assert_eq!(t.fonts.title.weight, 650);
        assert_eq!(t.fonts.title.uppercase, base.fonts.title.uppercase);
        assert_eq!(t.fonts.title.faces().collect::<Vec<_>>(), ["A", "B", "C"]);
        assert_eq!(t.toast, base.toast);
        assert_eq!(parsed.warnings, [
            "line 6: [panel] title: expected a color such as #RRGGBB, #RRGGBBAA or none",
            "line 9: [toast] radius: expected a number from 0 to 64",
            "line 10: expected key = value",
            "line 13: [font.title] uppercase: expected yes or no",
            "line 16: unknown key [nowhere] key",
            "line 17: expected [section]",
        ]);
        assert!(parsed.missing.contains(&"[toast] title".to_string()));
        assert!(!parsed.missing.contains(&"[panel] accent".to_string()));
    }

    #[test]
    fn last_valid_value_wins() {
        let parsed = Theme::parse("[panel]\naccent = #111\naccent = #222\naccent = bad\n");
        assert_eq!(parsed.theme.panel.accent, Color::parse("#222").unwrap());
        assert_eq!(parsed.warnings.len(), 3);
    }

    #[test]
    fn gradients_follow_css_angles() {
        let (a, b) = (Color::parse("#000000").unwrap(), Color::parse("#ffffff").unwrap());
        let at = |angle: f32, x: f32, y: f32| Fill { from: a, to: b, angle }.sampler(0.0, 0.0, 100.0, 50.0)(x, y);
        // 90 degrees: left to right; 180: top to bottom; 0: bottom to top. Dither stays within one level.
        let near = |c: Color, v: u8| c.r.abs_diff(v) <= 1 && c.a == 255;
        assert!(near(at(90.0, 0.0, 25.0), 0) && near(at(90.0, 100.0, 25.0), 255) && near(at(90.0, 50.0, 25.0), 128));
        assert!(near(at(180.0, 50.0, 0.0), 0) && near(at(180.0, 50.0, 50.0), 255));
        assert!(near(at(0.0, 50.0, 50.0), 0) && near(at(0.0, 50.0, 0.0), 255));
        // CSS: the corners in the gradient direction get exactly the end colors.
        assert!(near(at(45.0, 0.0, 50.0), 0) && near(at(45.0, 100.0, 0.0), 255));
        // Solid fills are not dithered.
        let solid = Fill { from: a, to: a, angle: 30.0 }.sampler(0.0, 0.0, 10.0, 10.0);
        assert!((0..10).all(|i| solid(i as f32 + 0.5, 3.5) == a));
        // Premultiplied: fading to transparent keeps the color instead of darkening it.
        let fade = Fill { from: b, to: Color::NONE, angle: 90.0 }.sampler(0.0, 0.0, 100.0, 10.0);
        let mid = fade(50.0, 5.0);
        assert!(mid.r >= 254 && mid.a.abs_diff(128) <= 1);
    }
}
