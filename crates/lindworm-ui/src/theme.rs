use lindworm_draw::Color;

macro_rules! theme {
    ($($(#[doc = $about:literal])* $name:ident,)+) => {
        /// The colors and shapes of a tool. See [`Theme::parse`] for making one.
        #[derive(Clone, PartialEq, Debug)]
        pub struct Theme {
            $($(#[doc = $about])* pub $name: Color,)+
            /// Radius of round corners.
            pub corner: f32,
            /// Space between panels.
            pub gap: f32,
        }

        impl Theme {
            /// The names of all colors, as they are in a theme file.
            pub const COLORS: &[&str] = &[$(stringify!($name),)+];

            /// The color with this name.
            pub fn color(&self, name: &str) -> Option<Color> {
                match name {
                    $(stringify!($name) => Some(self.$name),)+
                    _ => None,
                }
            }

            fn color_mut(&mut self, name: &str) -> Option<&mut Color> {
                match name {
                    $(stringify!($name) => Some(&mut self.$name),)+
                    _ => None,
                }
            }
        }
    };
}

theme! {
    /// Behind the panels.
    window,
    /// The bars at the top and bottom of the window, and behind tabs.
    bar,
    panel,
    raised,
    raised_hover,
    field,
    /// Between the sections of a panel.
    line,
    text,
    muted,
    faint,
    /// The accent while editing.
    accent,
    /// The accent while a game runs.
    live,
    /// The accent while looking at the past.
    past,
    good,
    warning,
    bad,
    code_keyword,
    code_type,
    code_function,
    code_text,
    code_number,
    code_comment,
}

/// The themes that come with the tools, by name.
pub const THEMES: [(&str, &str); 4] = [
    ("Graphite", include_str!("../themes/graphite.theme")),
    ("Viper", include_str!("../themes/viper.theme")),
    ("Ember", include_str!("../themes/ember.theme")),
    ("Paper", include_str!("../themes/paper.theme")),
];

impl Theme {
    /// Works out all colors from a few. A higher `contrast` moves them further
    /// apart, and 1 is normal.
    fn from_base(base: Color, accent: Color, contrast: f32) -> Theme {
        let is_dark = base.brightness() < 0.5;
        let (black, white) = (Color::hex(0), Color::hex(0xffffff));
        let ink = if is_dark { white } else { black };
        let raise = |amount: f32| base.mix(ink, amount * contrast);
        let sink = |amount: f32| base.mix(black, amount * contrast);
        let for_mode = |dark: u32, light: u32| Color::hex(if is_dark { dark } else { light });
        Theme {
            window: if is_dark { sink(0.46) } else { sink(0.14) },
            bar: if is_dark { sink(0.29) } else { sink(0.06) },
            panel: base,
            raised: raise(0.07),
            raised_hover: raise(0.13),
            field: if is_dark { sink(0.32) } else { base.mix(white, 0.75) },
            line: if is_dark { raise(0.055) } else { raise(0.1) },
            text: base.mix(ink, 0.89),
            muted: base.mix(ink, if is_dark { 0.58 } else { 0.66 }),
            faint: base.mix(ink, if is_dark { 0.36 } else { 0.45 }),
            accent,
            live: for_mode(0x4fd18b, 0x16834a),
            past: for_mode(0xf0b454, 0xa86400),
            good: for_mode(0x73d68a, 0x1c7f3c),
            warning: for_mode(0xe2bf6b, 0x946300),
            bad: for_mode(0xff7a70, 0xc23327),
            code_keyword: for_mode(0xc99bf0, 0x7a3fb0),
            code_type: for_mode(0x7cc7e8, 0x14698f),
            code_function: for_mode(0xf0d08a, 0x8a5a00),
            code_text: for_mode(0xa7d58b, 0x3f7a1d),
            code_number: for_mode(0xe59a72, 0xab4c17),
            code_comment: base.mix(ink, if is_dark { 0.42 } else { 0.5 }),
            corner: 4.0,
            gap: 1.0,
        }
    }

    /// Reads a theme file. Every line is `name = value`, and `#` at the start of
    /// a line makes it a comment.
    ///
    /// `base` and `accent` are needed, `contrast`, `corner` and `gap` are
    /// numbers, and any single color can be set by its name.
    ///
    /// ```
    /// use lindworm_ui::Theme;
    ///
    /// let theme = Theme::parse("base = 232323\naccent = 5a9dff\nbad = ff0000").unwrap();
    /// assert_eq!(theme.bad.to_hex(), 0xff0000);
    /// ```
    ///
    /// # Errors
    ///
    /// If something is missing or cannot be read. For a line that cannot be read,
    /// the message names it.
    pub fn parse(text: &str) -> Result<Theme, String> {
        let mut settings = Vec::new();
        for (number, line) in (1..).zip(text.lines()) {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (name, value) = line
                .split_once('=')
                .ok_or_else(|| format!("line {number}: expected `name = value`"))?;
            settings.push((number, name.trim(), value.trim()));
        }
        let find = |wanted: &str| settings.iter().find(|(_, name, _)| *name == wanted);
        let required = |wanted: &str| {
            let (number, _, value) = find(wanted).ok_or(format!("`{wanted}` is missing"))?;
            read_color(*number, value)
        };
        let size = |wanted: &str, normal: f32| match find(wanted) {
            Some((number, _, value)) => match value.parse::<f32>() {
                Ok(size) if (0.0..=20.0).contains(&size) => Ok(size),
                _ => Err(format!("line {number}: `{value}` is not a number from 0 to 20")),
            },
            None => Ok(normal),
        };
        let mut theme =
            Theme::from_base(required("base")?, required("accent")?, size("contrast", 1.0)?);
        theme.corner = size("corner", theme.corner)?;
        theme.gap = size("gap", theme.gap)?;
        for (number, name, value) in &settings {
            if ["base", "contrast", "corner", "gap"].contains(name) {
                continue;
            }
            let color = theme
                .color_mut(name)
                .ok_or_else(|| format!("line {number}: there is no color `{name}`"))?;
            *color = read_color(*number, value)?;
        }
        Ok(theme)
    }

    /// Readable on top of `background`.
    pub fn text_on(background: Color) -> Color {
        let ink = if background.brightness() > 0.5 { Color::hex(0) } else { Color::hex(0xffffff) };
        background.mix(ink, 0.88)
    }
}

impl Default for Theme {
    fn default() -> Theme {
        Theme::parse(THEMES[0].1).expect("the tests read every theme")
    }
}

fn read_color(line: usize, text: &str) -> Result<Color, String> {
    let digits = text.trim_start_matches('#');
    match u32::from_str_radix(digits, 16) {
        Ok(rgb) if digits.len() == 6 => Ok(Color::hex(rgb)),
        _ => Err(format!("line {line}: `{text}` is not a color like ff8800")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_theme_is_valid_and_readable() {
        for (name, text) in THEMES {
            let theme = Theme::parse(text).unwrap_or_else(|problem| panic!("{name}: {problem}"));
            for (color, on, least) in [
                (theme.text, theme.panel, 0.55),
                (theme.text, theme.field, 0.55),
                (theme.muted, theme.panel, 0.3),
                (theme.text, theme.raised_hover, 0.45),
            ] {
                let difference = (color.brightness() - on.brightness()).abs();
                assert!(
                    difference > least,
                    "{name}: only {difference} between {color:?} and {on:?}"
                );
            }
        }
    }

    #[test]
    fn mistakes_name_the_line() {
        let problem = |text: &str| Theme::parse(text).unwrap_err();
        assert_eq!(problem("base = 111111"), "`accent` is missing");
        assert_eq!(problem("base = red"), "line 1: `red` is not a color like ff8800");
        let start = "# mine\nbase = 111111\naccent = 222222\n";
        assert_eq!(problem(&format!("{start}panle = 333333")), "line 4: there is no color `panle`");
        assert_eq!(
            problem(&format!("{start}gap = wide")),
            "line 4: `wide` is not a number from 0 to 20"
        );
        assert_eq!(problem(&format!("{start}text")), "line 4: expected `name = value`");
    }
}
