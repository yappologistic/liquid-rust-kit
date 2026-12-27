//! Colours, type and motion shared by all components, and the [`Env`] that carries
//! them down the element tree.

use std::cell::Cell;
use std::rc::Rc;

use crate::{Color, GlassStyle, Insets, LayoutDirection, TextStyle};

/// Light or dark.
#[allow(missing_docs)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Appearance {
    #[default]
    Light,
    Dark,
}

/// Colours named after their purpose. Pick these over fixed values so that an
/// interface works in light, dark and high-contrast modes.
#[allow(missing_docs)]
#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    /// Text and icons.
    pub label: Color,
    /// Text that matters less.
    pub secondary_label: Color,
    /// For what can be missed without harm, outlines and small icons. Too pale for text that
    /// has to be read.
    pub tertiary_label: Color,
    /// For what cannot be used now.
    pub quaternary_label: Color,
    /// Window background.
    pub background: Color,
    /// Grouped content on top of `background`, such as cards and list sections.
    pub surface: Color,
    /// Content on top of `surface`.
    pub raised: Color,
    /// Translucent fills for controls, from strongest to faintest.
    pub fill: Color,
    /// Tracks of progress bars and of segmented controls, and rows that are selected.
    pub secondary_fill: Color,
    /// Buttons, text fields and other controls at rest.
    pub tertiary_fill: Color,
    /// Thin lines between things.
    pub separator: Color,
    /// Prominent controls and what is selected.
    pub accent: Color,
    pub red: Color,
    pub orange: Color,
    pub yellow: Color,
    pub green: Color,
    pub mint: Color,
    pub teal: Color,
    pub cyan: Color,
    pub blue: Color,
    pub indigo: Color,
    pub purple: Color,
    pub pink: Color,
    pub brown: Color,
    pub gray: Color,
}

impl Colors {
    fn mix(&self, o: &Colors, t: f32) -> Self {
        let mix = |of: fn(&Colors) -> Color| of(self).mix(of(o), t);
        Colors {
            label: mix(|k| k.label),
            secondary_label: mix(|k| k.secondary_label),
            tertiary_label: mix(|k| k.tertiary_label),
            quaternary_label: mix(|k| k.quaternary_label),
            background: mix(|k| k.background),
            surface: mix(|k| k.surface),
            raised: mix(|k| k.raised),
            fill: mix(|k| k.fill),
            secondary_fill: mix(|k| k.secondary_fill),
            tertiary_fill: mix(|k| k.tertiary_fill),
            separator: mix(|k| k.separator),
            accent: mix(|k| k.accent),
            red: mix(|k| k.red),
            orange: mix(|k| k.orange),
            yellow: mix(|k| k.yellow),
            green: mix(|k| k.green),
            mint: mix(|k| k.mint),
            teal: mix(|k| k.teal),
            cyan: mix(|k| k.cyan),
            blue: mix(|k| k.blue),
            indigo: mix(|k| k.indigo),
            purple: mix(|k| k.purple),
            pink: mix(|k| k.pink),
            brown: mix(|k| k.brown),
            gray: mix(|k| k.gray),
        }
    }
}

/// The type scale.
#[allow(missing_docs)]
#[derive(Clone, Debug, PartialEq)]
pub struct Typography {
    pub large_title: TextStyle,
    pub title: TextStyle,
    pub title2: TextStyle,
    pub title3: TextStyle,
    pub headline: TextStyle,
    pub body: TextStyle,
    pub callout: TextStyle,
    pub subheadline: TextStyle,
    pub footnote: TextStyle,
    pub caption: TextStyle,
}

/// The colours, text styles and materials for the appearance that is on. View functions get it
/// from [`ViewCx`](crate::ViewCx), widgets from `cx.theme()`.
///
/// ```
/// # use liquid_rust::*;
/// fn warning<S: 'static>(message: &str, cx: &ViewCx) -> El<S> {
///     let k = &cx.theme.colors;
///     text(message).color(k.red).padding(12.0).background(k.surface, 12.0)
/// }
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    /// Light or dark.
    pub appearance: Appearance,
    /// Colours by their purpose.
    pub colors: Colors,
    /// Text styles by their purpose.
    pub typography: Typography,
    /// Everyday glass for bars, menus and controls.
    pub glass: GlassStyle,
    /// Glass for large panels such as sheets and sidebars.
    pub glass_panel: GlassStyle,
    /// Glass for use over photos and video.
    pub glass_clear: GlassStyle,
    /// Replaces movement with instant changes and fades.
    pub reduce_motion: bool,
    /// Replaces glass with solid surfaces.
    pub reduce_transparency: bool,
    /// Text and lines stand out more.
    pub increase_contrast: bool,
}

impl Theme {
    /// The usual theme for light or dark.
    pub fn new(appearance: Appearance) -> Self {
        match appearance {
            Appearance::Light => Self::light(),
            Appearance::Dark => Self::dark(),
        }
    }
    /// Whether text is light on a dark background.
    pub fn is_dark(&self) -> bool {
        self.appearance == Appearance::Dark
    }
    /// `c` for text: as much darker or lighter as it takes to read it on the backgrounds of
    /// this theme.
    ///
    /// ```
    /// # use liquid_rust::*;
    /// # fn view(cx: &ViewCx) -> impl View<()> {
    /// let k = &cx.theme.colors;
    /// text("Overdue").color(cx.theme.text_color(k.orange))
    /// # }
    /// ```
    pub fn text_color(&self, c: Color) -> Color {
        let k = &self.colors;
        c.legible_on(if self.is_dark() { k.raised } else { k.background }, self.text_contrast())
    }
    /// Behind text that a search has found, and the like.
    pub(crate) fn highlight(&self) -> Color {
        self.colors.yellow.alpha(if self.is_dark() { 0.36 } else { 0.5 })
    }
    /// `c` as the background of text, and the colour for that text. Many colours are too
    /// bright for white text and get a little darker, or dark text. What would be lost on the
    /// backgrounds of this theme, such as black in dark mode, gets lighter or darker.
    ///
    /// The tint of an [`Env`] has been through this already.
    pub fn fill_color(&self, c: Color) -> (Color, Color) {
        let k = &self.colors;
        // Bright colours are at home on white, and many brands have one.
        let least = if self.is_dark() { 3.0 } else { 1.4 };
        let lost = c.contrast(k.surface) < least;
        let c = match c.to_hsv().1 {
            // Black buttons in light mode are white ones in dark mode.
            grey if lost && grey < 0.12 => k.label.alpha(1.0),
            _ if lost => c.legible_on(k.surface, least),
            _ => c,
        };
        // White on a colour that has to stand out from black cannot have more contrast.
        let ink = if self.is_dark() && self.increase_contrast { Color::BLACK } else { c.on_color() };
        (c.legible_on(ink, self.text_contrast()), ink)
    }
    /// The colours of the series of a chart, starting with `tint`. They form a circle in which
    /// neighbours can be told apart, also by people who are colour-blind, and each has a
    /// contrast of 3 with a card. The tint takes the place of the colour most like it.
    pub(crate) fn series(&self, tint: Color) -> [Color; 6] {
        let k = &self.colors;
        let mut all = if self.is_dark() {
            [k.blue, k.orange, k.teal, k.pink, k.purple, k.green]
        } else {
            // The usual ones are too pale for thin lines on white, and orange gets muddy when
            // it is only made darker.
            [0x0866F0, 0xF06A00, 0x1598B4, 0xEA2A6C, 0x9540EA, 0x08A652].map(Color::hex)
        };
        let (hue, vivid, _) = tint.to_hsv();
        let apart = |c: &Color| {
            let d = (c.to_hsv().0 - hue).abs();
            d.min(360.0 - d)
        };
        // Greys have no hue and take the first place.
        let like =
            if vivid < 0.3 { None } else { (0..all.len()).min_by(|a, b| apart(&all[*a]).total_cmp(&apart(&all[*b]))) };
        all.rotate_left(like.unwrap_or(0));
        all[0] = tint;
        all.map(|c| self.mark_color(c))
    }
    /// `c` for the bars and lines of charts and other shapes that say something.
    pub(crate) fn mark_color(&self, c: Color) -> Color {
        c.legible_on(self.colors.surface, if self.increase_contrast { 4.5 } else { 3.0 })
    }
    /// Panel glass for something small. The shadow of a large panel would soil what is next
    /// to it.
    pub(crate) fn glass_bubble(&self) -> GlassStyle {
        let mut glass = self.glass_panel;
        (glass.shadow_blur, glass.shadow_y) = (12.0, 4.0);
        glass.shadow = glass.shadow.fade(0.75);
        glass
    }
    pub(crate) fn text_contrast(&self) -> f32 {
        if self.increase_contrast { 7.0 } else { 4.5 }
    }
    /// The usual theme for light.
    pub fn light() -> Self {
        let ink = |a| Color::rgba(0.09, 0.09, 0.11, a);
        let fill = |a| Color::rgba(0.45, 0.45, 0.50, a);
        Theme {
            appearance: Appearance::Light,
            colors: Colors {
                label: ink(0.93),
                secondary_label: ink(0.64),
                tertiary_label: ink(0.50),
                quaternary_label: ink(0.20),
                background: Color::hex(0xF3F3F7),
                surface: Color::hex(0xFFFFFF),
                raised: Color::hex(0xFFFFFF),
                fill: fill(0.24),
                secondary_fill: fill(0.17),
                tertiary_fill: fill(0.11),
                separator: ink(0.11),
                accent: Color::hex(0x0866F0),
                red: Color::hex(0xFF3B30),
                orange: Color::hex(0xFF9500),
                yellow: Color::hex(0xFFCC00),
                green: Color::hex(0x34C759),
                mint: Color::hex(0x00C7BE),
                teal: Color::hex(0x30B0C7),
                cyan: Color::hex(0x32ADE6),
                blue: Color::hex(0x0866F0),
                indigo: Color::hex(0x5856D6),
                purple: Color::hex(0xAF52DE),
                pink: Color::hex(0xFF2D55),
                brown: Color::hex(0xA2845E),
                gray: Color::hex(0x8E8E93),
            },
            typography: Typography::default(),
            glass: GlassStyle::LIGHT,
            glass_panel: GlassStyle {
                blur: 12.0,
                bezel: 18.0,
                adapt: 0.68,
                tint: Color::rgba(0.985, 0.985, 0.99, 0.70),
                shadow: Color::black(0.18),
                shadow_blur: 26.0,
                shadow_y: 10.0,
                ..GlassStyle::LIGHT
            },
            glass_clear: GlassStyle::CLEAR,
            reduce_motion: false,
            reduce_transparency: false,
            increase_contrast: false,
        }
    }
    /// The usual theme for dark.
    pub fn dark() -> Self {
        let ink = |a| Color::rgba(0.96, 0.96, 0.98, a);
        let fill = |a| Color::rgba(0.50, 0.50, 0.55, a);
        Theme {
            appearance: Appearance::Dark,
            colors: Colors {
                label: ink(0.95),
                secondary_label: ink(0.62),
                tertiary_label: ink(0.46),
                quaternary_label: ink(0.20),
                background: Color::hex(0x121214),
                surface: Color::hex(0x1D1D20),
                raised: Color::hex(0x2B2B2F),
                fill: fill(0.42),
                secondary_fill: fill(0.32),
                tertiary_fill: fill(0.22),
                separator: ink(0.13),
                accent: Color::hex(0x0A6DFF),
                red: Color::hex(0xFF453A),
                orange: Color::hex(0xFF9F0A),
                yellow: Color::hex(0xFFD60A),
                green: Color::hex(0x30D158),
                mint: Color::hex(0x63E6E2),
                teal: Color::hex(0x40C8E0),
                cyan: Color::hex(0x64D2FF),
                blue: Color::hex(0x0A6DFF),
                indigo: Color::hex(0x5E5CE6),
                purple: Color::hex(0xBF5AF2),
                pink: Color::hex(0xFF375F),
                brown: Color::hex(0xAC8E68),
                gray: Color::hex(0x8E8E93),
            },
            glass: GlassStyle::DARK,
            glass_panel: GlassStyle {
                blur: 12.0,
                bezel: 18.0,
                adapt: 0.7,
                tint: Color::rgba(0.15, 0.15, 0.165, 0.70),
                shadow: Color::black(0.42),
                shadow_blur: 26.0,
                shadow_y: 10.0,
                ..GlassStyle::DARK
            },
            ..Theme::light()
        }
    }
    /// Uses `c` for prominent controls and selection, in the shade that
    /// [`fill_color`](Self::fill_color) gives it.
    pub fn accent(mut self, c: Color) -> Self {
        self.colors.accent = self.fill_color(c).0;
        self
    }
    /// The same preferences in light or dark.
    pub fn with_appearance(&self, appearance: Appearance) -> Self {
        let same = |t: Self| {
            let mut t = Theme { reduce_motion: self.reduce_motion, ..t };
            if self.reduce_transparency {
                t = t.reduce_transparency();
            }
            if self.increase_contrast { t.increase_contrast() } else { t }
        };
        let t = same(Self::new(appearance));
        let usual = same(Self::new(self.appearance)).colors.accent == self.colors.accent;
        if usual { t } else { t.accent(self.colors.accent) }
    }
    /// On the way to `other`, from 0 to 1. The ink changes in the middle, so that nothing is
    /// grey on grey for longer than it has to be.
    pub(crate) fn between(&self, other: &Theme, t: f32) -> Self {
        let ink = ((t - 0.3) / 0.4).clamp(0.0, 1.0);
        Theme {
            colors: self.colors.mix(&other.colors, ink),
            glass: self.glass.mix(&other.glass, t),
            glass_panel: self.glass_panel.mix(&other.glass_panel, t),
            glass_clear: self.glass_clear.mix(&other.glass_clear, t),
            ..if t < 0.5 { self } else { other }.clone()
        }
    }
    /// Replaces glass with surfaces that hide what is behind them.
    pub fn reduce_transparency(mut self) -> Self {
        self.reduce_transparency = true;
        let solid = if self.is_dark() { Color::hex(0x2B2B2F) } else { Color::hex(0xFBFBFD) };
        for g in [&mut self.glass, &mut self.glass_panel, &mut self.glass_clear] {
            g.tint = solid.alpha(0.97);
            g.thickness = 0.0;
            g.dispersion = 0.0;
        }
        self
    }
    /// Makes text and lines stand out more. Comes after
    /// [`reduce_transparency`](Self::reduce_transparency), if both are wanted.
    pub fn increase_contrast(mut self) -> Self {
        self.increase_contrast = true;
        let dark = self.is_dark();
        let c = &mut self.colors;
        c.label = c.label.alpha(1.0);
        c.secondary_label = c.secondary_label.alpha(0.85);
        c.tertiary_label = c.tertiary_label.alpha(0.7);
        c.separator = c.separator.alpha(0.45);
        for g in [&mut self.glass, &mut self.glass_panel, &mut self.glass_clear] {
            g.tint = g.tint.alpha(g.tint.a.max(0.85));
            // Light on the rim would hide the dark line where everything is light.
            (g.edge, g.rim) = if dark { (-0.75, 0.0) } else { (0.75, 0.0) };
        }
        self.colors.accent = self.fill_color(self.colors.accent).0;
        self
    }
}

impl Default for Typography {
    fn default() -> Self {
        let t = |size, weight, line, tracking| TextStyle::new(size, weight).line_height(line).tracking(tracking);
        Typography {
            large_title: t(30.0, 700.0, 1.2, -0.3),
            title: t(24.0, 700.0, 1.22, -0.2),
            title2: t(19.0, 650.0, 1.25, -0.15),
            title3: t(16.0, 600.0, 1.3, -0.1),
            headline: t(14.0, 600.0, 1.35, -0.05),
            body: t(14.0, 400.0, 1.4, -0.05),
            callout: t(13.0, 400.0, 1.38, 0.0),
            subheadline: t(12.5, 400.0, 1.36, 0.0),
            footnote: t(12.0, 400.0, 1.35, 0.0),
            caption: t(11.0, 500.0, 1.3, 0.05),
        }
    }
}

/// How large controls are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ControlSize {
    /// 24 pixels high, for dense lists and toolbars.
    Small,
    /// 32 pixels high.
    #[default]
    Regular,
    /// 40 pixels high.
    Large,
    /// 50 pixels high, for the main action of a page.
    ExtraLarge,
}
impl ControlSize {
    /// Height of buttons, fields and similar controls.
    pub fn height(self) -> f32 {
        match self {
            ControlSize::Small => 24.0,
            ControlSize::Regular => 32.0,
            ControlSize::Large => 40.0,
            ControlSize::ExtraLarge => 50.0,
        }
    }
    /// Size of the text in them.
    pub fn font_size(self) -> f32 {
        match self {
            ControlSize::Small => 12.0,
            ControlSize::Regular => 13.5,
            ControlSize::Large => 15.0,
            ControlSize::ExtraLarge => 17.0,
        }
    }
    /// Size of the icons in them.
    pub fn icon_size(self) -> f32 {
        match self {
            ControlSize::Small => 13.0,
            ControlSize::Regular => 16.0,
            ControlSize::Large => 19.0,
            ControlSize::ExtraLarge => 22.0,
        }
    }
    /// Space at both ends of a labelled control.
    pub fn padding(self) -> f32 {
        match self {
            ControlSize::Small => 10.0,
            ControlSize::Regular => 14.0,
            ControlSize::Large => 18.0,
            ControlSize::ExtraLarge => 24.0,
        }
    }
}

/// Values that elements inherit from their ancestors.
#[derive(Clone, Debug)]
pub struct Env {
    /// Colours, text styles and materials.
    pub theme: Rc<Theme>,
    /// Colour of prominent controls, normally the accent colour. It is already in the shade
    /// that [`Theme::fill_color`] gives it, so text can be put on it. Lines and text of this
    /// colour need [`Theme::text_color`] to be seen in dark mode.
    pub tint: Color,
    /// Overrides the label colour of text and icons.
    pub foreground: Option<Color>,
    /// Overrides the default text style.
    pub font: Option<TextStyle>,
    /// How large controls are.
    pub size: ControlSize,
    /// Whether controls cannot be used.
    pub disabled: bool,
    /// Set inside glass containers. Controls use this to avoid stacking glass on glass.
    pub on_glass: bool,
    /// Beside others on the same small piece of glass.
    pub(crate) grouped: bool,
    /// Space at the edges that floating bars cover. Content may extend beneath them but
    /// should not come to rest there. See [`safe_area`](crate::safe_area()).
    pub safe_area: Insets,
    /// Which way the interface runs. Widgets rarely need it, because everything they say
    /// about left and right is mirrored for them. See [`View::direction`](crate::View::direction).
    pub direction: LayoutDirection,
    /// Among rows that belong together, every [`picker`](crate::picker()) is as wide as the
    /// widest. This is how wide that is so far, and whether there was a narrower one before it.
    pub(crate) pickers: Option<Rc<Cell<(f32, bool)>>>,
    /// Inside a row of a list.
    pub(crate) row: bool,
    /// Inside of something with a tooltip, which takes the place of one that a control would
    /// show by itself.
    pub(crate) explained: bool,
    /// In a sheet, where Enter presses the prominent button.
    pub(crate) sheet: bool,
    /// In a grid, where the arrow keys go on from what was clicked.
    pub(crate) grid: bool,
    /// Inside of what can be selected as a whole.
    pub(crate) area: Option<Rc<crate::widgets::selection_area::Area>>,
}
impl Env {
    /// What the outermost element inherits.
    pub fn new(theme: Rc<Theme>) -> Self {
        Env {
            tint: theme.colors.accent,
            theme,
            foreground: None,
            font: None,
            size: ControlSize::Regular,
            disabled: false,
            on_glass: false,
            grouped: false,
            safe_area: Insets::ZERO,
            direction: LayoutDirection::LeftToRight,
            pickers: None,
            row: false,
            explained: false,
            sheet: false,
            grid: false,
            area: None,
        }
    }
    pub(crate) fn set_appearance(&mut self, appearance: Appearance) {
        if self.theme.appearance != appearance {
            let theme = Rc::new(self.theme.with_appearance(appearance));
            if self.tint == self.theme.colors.accent {
                self.tint = theme.colors.accent;
            }
            self.theme = theme;
            self.foreground = None;
        }
    }
    /// The same with the theme for the other appearance, or one on the way to it.
    pub(crate) fn turned_to(&self, theme: Rc<Theme>) -> Self {
        let (old, new) = (&self.theme.colors, &theme.colors);
        // An ink that somebody has chosen stays if it can be seen there as well.
        let ink = |c: Color| {
            let stays = c != old.label && c.over(new.raised).contrast(new.raised) >= 1.5;
            if stays { c } else { new.label }
        };
        Env {
            tint: if self.tint == old.accent { new.accent } else { theme.fill_color(self.tint).0 },
            foreground: self.foreground.map(ink),
            theme: theme.clone(),
            ..self.clone()
        }
    }
    /// The colour for text: [`foreground`](Env::foreground), or that of the theme.
    pub fn label(&self) -> Color {
        self.foreground.unwrap_or(self.theme.colors.label)
    }
    /// The colour for text on a surface of its own. An ink that was meant for a colour behind
    /// it, such as white, is of no use on a white card.
    pub(crate) fn label_on(&self, surface: Color) -> Color {
        // Any other ink is somebody's choice, and orange text on white is no mistake.
        let least = if self.on_own_tint().is_some() { 4.5 } else { 1.5 };
        self.foreground.filter(|c| c.over(surface).contrast(surface) >= least).unwrap_or(self.theme.colors.label)
    }
    /// What stands on the tint takes this ink to be seen, as fills of the tint are lost there.
    pub(crate) fn on_own_tint(&self) -> Option<Color> {
        self.foreground.filter(|c| *c == self.on_tint())
    }
    /// The tint as the background of something chosen, and the colour for its text. On the tint
    /// itself both change places.
    pub(crate) fn tint_fill(&self) -> (Color, Color) {
        let (fill, ink) = self.theme.fill_color(self.tint);
        if self.on_own_tint().is_some() { (ink, fill.legible_on(ink, 4.5)) } else { (fill, ink) }
    }
    /// The tint for bars that fill up, carets and what marks selected text.
    pub(crate) fn tint_bar(&self) -> Color {
        self.on_own_tint().unwrap_or(self.tint)
    }
    /// The colour of text and marks on the tint.
    pub(crate) fn on_tint(&self) -> Color {
        self.theme.fill_color(self.tint).1
    }
    /// The tint for icons and text, which has to be lighter in dark mode than that of fills.
    pub(crate) fn tint_ink(&self) -> Color {
        self.on_own_tint().unwrap_or_else(|| self.theme.text_color(self.tint))
    }
    /// `c` for text and marks, also on the tint and on large glass, whatever is behind that.
    pub(crate) fn ink(&self, c: Color) -> Color {
        if self.on_own_tint().is_some() {
            return c.legible_on(self.theme.fill_color(self.tint).0, self.theme.text_contrast());
        }
        let c = self.theme.text_color(c);
        if !self.on_glass {
            return c;
        }
        // On what works against the glass the most.
        let hardest = self.theme.glass_panel.seen_over(if self.theme.is_dark() { Color::WHITE } else { Color::BLACK });
        c.legible_on(hardest, self.theme.text_contrast() * 1.1)
    }
    /// The colour of the ring around what has the keyboard focus.
    pub(crate) fn ring(&self) -> Color {
        if self.theme.is_dark() { self.theme.text_color(self.tint) } else { self.theme.mark_color(self.tint) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_colour_can_be_told_from_what_is_behind_it() {
        for base in [Theme::light(), Theme::dark()] {
            for more in [false, true] {
                let t = if more { base.clone().increase_contrast() } else { base.clone() };
                let k = &t.colors;
                let (text, mark) = if more { (7.0, 4.5) } else { (4.5, 3.0) };
                let behind = [k.background, k.surface, k.raised];
                for (i, c) in [
                    k.red,
                    k.orange,
                    k.yellow,
                    k.green,
                    k.mint,
                    k.teal,
                    k.cyan,
                    k.blue,
                    k.indigo,
                    k.purple,
                    k.pink,
                    k.brown,
                    k.gray,
                    Color::BLACK,
                    Color::WHITE,
                ]
                .into_iter()
                .enumerate()
                {
                    let what = format!("colour {i}, {:?}, more contrast: {more}", t.appearance);
                    let (fill, ink) = t.fill_color(c);
                    assert!(fill.contrast(ink) >= text, "{what}");
                    assert!(fill.contrast(k.surface) >= if t.is_dark() { 3.0 } else { 1.4 }, "{what}");
                    assert_eq!(t.fill_color(fill), (fill, ink), "{what}");
                    assert!(behind.iter().all(|b| t.text_color(c).contrast(*b) >= text), "{what}");
                    assert!(t.mark_color(c).contrast(k.surface) >= mark, "{what}");
                }
                for b in behind {
                    assert!(k.secondary_label.over(b).contrast(b) >= 4.5, "{:?} {b:?}", t.appearance);
                    assert!(k.tertiary_label.over(b).contrast(b) >= 3.0, "{:?} {b:?}", t.appearance);
                }
            }
        }
    }

    /// The colour as somebody sees it whose eyes lack one of the three kinds of cones, in
    /// OKLab. After Machado, Oliveira and Fernandes, 2009.
    fn seen(c: Color, eyes: [[f32; 3]; 3]) -> [f32; 3] {
        let linear = [c.r, c.g, c.b].map(|v| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) });
        let times = |m: [[f32; 3]; 3], v: [f32; 3]| m.map(|r| r[0] * v[0] + r[1] * v[1] + r[2] * v[2]);
        let cones = [[0.4122, 0.5363, 0.0514], [0.2119, 0.6807, 0.1074], [0.0883, 0.2817, 0.6300]];
        let lab = [[0.2105, 0.7936, -0.0041], [1.9780, -2.4286, 0.4506], [0.0259, 0.7828, -0.8087]];
        times(lab, times(cones, times(eyes, linear).map(|v| v.clamp(0.0, 1.0))).map(f32::cbrt))
    }

    #[test]
    fn the_series_of_a_chart_can_be_told_apart_by_everybody() {
        let eyes = [
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            [[0.152, 1.053, -0.205], [0.115, 0.786, 0.099], [-0.004, -0.048, 1.052]],
            [[0.367, 0.861, -0.228], [0.280, 0.673, 0.047], [-0.012, 0.043, 0.969]],
            [[1.256, -0.077, -0.179], [-0.078, 0.931, 0.148], [0.005, 0.691, 0.304]],
        ];
        for t in [Theme::light(), Theme::dark()] {
            let k = &t.colors;
            for tint in [k.accent, k.orange, k.teal, k.pink, k.purple, k.green, k.red, k.indigo, Color::BLACK] {
                let all = t.series(t.fill_color(tint).0);
                for (i, a) in all.into_iter().enumerate() {
                    assert!(a.contrast(k.surface) >= 2.99, "{i}, {:?}", t.appearance);
                    let next = all[(i + 1) % all.len()];
                    for eye in eyes {
                        let (a, b) = (seen(a, eye), seen(next, eye));
                        let apart = (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt();
                        assert!(apart > 0.08, "{apart} after {i} of {all:?}, {:?}", t.appearance);
                    }
                }
            }
        }
    }
}
