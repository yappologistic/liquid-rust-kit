//! Colours are non-premultiplied sRGB with components in `0..=1`.

/// A colour in sRGB. All parts go from 0 to 1, and the alpha is not multiplied into the
/// others.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    /// Nothing at all.
    pub const TRANSPARENT: Color = Color::rgba(0.0, 0.0, 0.0, 0.0);
    /// Pure black.
    pub const BLACK: Color = Color::rgb(0.0, 0.0, 0.0);
    /// Pure white.
    pub const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);

    /// An opaque colour from red, green and blue, each from 0 to 1. See also [`Color::hex`].
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Color { r, g, b, a: 1.0 }
    }
    /// A colour from red, green, blue and alpha, each from 0 to 1.
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Color { r, g, b, a }
    }
    /// `0xRRGGBB`
    pub const fn hex(v: u32) -> Self {
        Color::rgb(((v >> 16) & 255) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0)
    }
    /// White with this alpha, for light on dark.
    pub const fn white(a: f32) -> Self {
        Color::rgba(1.0, 1.0, 1.0, a)
    }
    /// Black with this alpha, for shadows and lines.
    pub const fn black(a: f32) -> Self {
        Color::rgba(0.0, 0.0, 0.0, a)
    }
    /// An opaque grey, from 0 for black to 1 for white.
    pub const fn gray(v: f32) -> Self {
        Color::rgb(v, v, v)
    }
    /// Replaces the alpha.
    pub const fn alpha(self, a: f32) -> Self {
        Color { a, ..self }
    }
    /// Multiplies the alpha.
    pub fn fade(self, k: f32) -> Self {
        Color { a: self.a * k, ..self }
    }
    /// A blend of both: `self` at `t = 0`, `o` at `t = 1`.
    pub fn mix(self, o: Color, t: f32) -> Self {
        let l = |a: f32, b: f32| a + (b - a) * t;
        Color::rgba(l(self.r, o.r), l(self.g, o.g), l(self.b, o.b), l(self.a, o.a))
    }
    /// Whether it is nearly the same colour, whatever the alpha.
    pub(crate) fn resembles(self, o: Color) -> bool {
        [self.r - o.r, self.g - o.g, self.b - o.b].iter().all(|d| d.abs() < 0.15)
    }
    /// Mixes in white. The alpha stays.
    pub fn lighten(self, t: f32) -> Self {
        self.mix(Color::WHITE.alpha(self.a), t)
    }
    /// Mixes in black. The alpha stays.
    pub fn darken(self, t: f32) -> Self {
        self.mix(Color::BLACK.alpha(self.a), t)
    }
    /// Composites `self` over an opaque `bg`.
    pub fn over(self, bg: Color) -> Self {
        bg.mix(self.alpha(1.0), self.a).alpha(self.a + bg.a * (1.0 - self.a))
    }
    /// Relative luminance as defined by WCAG.
    pub fn luminance(self) -> f32 {
        let f = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(self.r) + 0.7152 * f(self.g) + 0.0722 * f(self.b)
    }
    /// WCAG contrast ratio, from 1 to 21.
    pub fn contrast(self, o: Color) -> f32 {
        let (a, b) = (self.luminance(), o.luminance());
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }
    /// White or near-black, for what is drawn on this colour. White wherever that can be
    /// made out, as platform controls do. Small text may need more: see
    /// [`legible_on`](Self::legible_on).
    pub fn on_color(self) -> Color {
        if self.contrast(Color::WHITE) < 3.0 { Color::rgb(0.07, 0.07, 0.08) } else { Color::WHITE }
    }
    /// This colour, as much darker or lighter as it takes to have a [`contrast`](Self::contrast)
    /// of at least `ratio` with `other`. WCAG asks for 4.5 for text, and for 3 for icons,
    /// outlines and the bars of charts.
    ///
    /// ```
    /// # use liquid_render::Color;
    /// let green = Color::hex(0x34C759);
    /// assert!(green.contrast(Color::WHITE) < 2.5);
    /// assert!(green.legible_on(Color::WHITE, 4.5).contrast(Color::WHITE) >= 4.5);
    /// assert_eq!(green.legible_on(Color::BLACK, 4.5), green);
    /// ```
    pub fn legible_on(self, other: Color, ratio: f32) -> Color {
        if self.contrast(other) >= ratio {
            return self;
        }
        let end = if other.contrast(Color::BLACK) > other.contrast(Color::WHITE) { Color::BLACK } else { Color::WHITE };
        // Halves the way that is left until the difference can no longer be seen.
        let (mut near, mut far) = (0.0, 1.0);
        while far - near > 0.004 {
            let t = (near + far) / 2.0;
            let enough = self.mix(end.alpha(self.a), t).contrast(other) >= ratio;
            *if enough { &mut far } else { &mut near } = t;
        }
        self.mix(end.alpha(self.a), far)
    }
    /// Hue in degrees, saturation and value in `0..=1`.
    pub fn from_hsv(h: f32, s: f32, v: f32) -> Self {
        let h = h.rem_euclid(360.0) / 60.0;
        let c = v * s;
        let x = c * (1.0 - (h % 2.0 - 1.0).abs());
        let (r, g, b) = match h as u32 {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        let m = v - c;
        Color::rgb(r + m, g + m, b + m)
    }
    /// Hue in degrees, saturation and value in `0..=1`.
    pub fn to_hsv(self) -> (f32, f32, f32) {
        let max = self.r.max(self.g).max(self.b);
        let min = self.r.min(self.g).min(self.b);
        let d = max - min;
        let h = if d <= 0.0 {
            0.0
        } else if max == self.r {
            60.0 * ((self.g - self.b) / d).rem_euclid(6.0)
        } else if max == self.g {
            60.0 * ((self.b - self.r) / d + 2.0)
        } else {
            60.0 * ((self.r - self.g) / d + 4.0)
        };
        (h, if max <= 0.0 { 0.0 } else { d / max }, max)
    }
    /// Parses `#RGB`, `#RRGGBB` or `#RRGGBBAA`; the `#` is optional.
    pub fn parse_hex(s: &str) -> Option<Self> {
        let s = s.trim().trim_start_matches('#');
        if !s.is_ascii() {
            return None;
        }
        let n = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
        match s.len() {
            3 => {
                let d = |i: usize| u8::from_str_radix(&s[i..i + 1], 16).ok().map(|v| v as f32 / 15.0);
                Some(Color::rgb(d(0)?, d(1)?, d(2)?))
            }
            6 => Some(Color::rgb(n(0)?, n(2)?, n(4)?)),
            8 => Some(Color::rgba(n(0)?, n(2)?, n(4)?, n(6)?)),
            _ => None,
        }
    }
    /// Formats as `#RRGGBB`, ignoring alpha.
    pub fn to_hex(self) -> String {
        let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02X}{:02X}{:02X}", b(self.r), b(self.g), b(self.b))
    }
    /// Red, green, blue and alpha.
    pub fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}
