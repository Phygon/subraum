//! Colours and layout, read from TOML files.
//!
//! The built-in themes are in `themes/`. Further ones are loaded from
//! `themes/` in the configuration directory.

use std::fs;

use gpui::Styled;
use serde::{Deserialize, Deserializer, de::Error};
use subraum::store;

const BUILT_IN: [&str; 11] = [
    include_str!("../../themes/modern-dark.toml"),
    include_str!("../../themes/light.toml"),
    include_str!("../../themes/gruvbox.toml"),
    include_str!("../../themes/nord.toml"),
    include_str!("../../themes/console.toml"),
    include_str!("../../themes/nemesis.toml"),
    include_str!("../../themes/commander.toml"),
    include_str!("../../themes/terminal.toml"),
    include_str!("../../themes/phosphor.toml"),
    include_str!("../../themes/amber.toml"),
    include_str!("../../themes/btop.toml"),
];

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    Modern,
    Console,
    Terminal,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub name: String,
    pub layout: Layout,
    pub font: Option<String>,
    #[serde(deserialize_with = "color")]
    pub background: u32,
    #[serde(deserialize_with = "color")]
    pub text: u32,
    #[serde(deserialize_with = "color")]
    pub muted: u32,
    #[serde(deserialize_with = "color")]
    pub accent: u32,
    /// Text on top of the accent and panel colours.
    #[serde(deserialize_with = "color")]
    pub on_accent: u32,
    #[serde(deserialize_with = "color")]
    pub surface: u32,
    /// The top segments of the spectrum.
    #[serde(deserialize_with = "color")]
    pub spectrum_high: u32,
    #[serde(deserialize_with = "colors")]
    pub panels: [u32; 4],
    /// Text mode: rounds the frames and colours them, one per box.
    #[serde(default, deserialize_with = "optional_colors")]
    pub boxes: Option<[u32; 3]>,
    /// Draws the spectrum as dots.
    #[serde(default)]
    pub dots: bool,
    /// From quiet to loud, for spectrum, progress and volume.
    #[serde(default, deserialize_with = "optional_colors")]
    pub gradient: Option<[u32; 3]>,
}

/// The colour at `position` (0 to 1) of a gradient.
pub fn blend(gradient: [u32; 3], position: f32) -> u32 {
    let position = position.clamp(0.0, 1.0) * 2.0;
    let (from, to, part) = if position < 1.0 {
        (gradient[0], gradient[1], position)
    } else {
        (gradient[1], gradient[2], position - 1.0)
    };
    [16, 8, 0].into_iter().fold(0, |color, shift| {
        let channel = |c: u32| ((c >> shift) & 0xff) as f32;
        let mixed = channel(from) + (channel(to) - channel(from)) * part;
        color | ((mixed.round() as u32) << shift)
    })
}

impl Theme {
    /// Rounds the corners of a row or button, except in text mode.
    pub fn corners<E: Styled>(&self, element: E) -> E {
        if self.layout == Layout::Terminal {
            element
        } else {
            element.rounded_md()
        }
    }
}

fn parse_color(text: &str) -> Option<u32> {
    let hex = text.strip_prefix('#').filter(|hex| hex.len() == 6)?;
    u32::from_str_radix(hex, 16).ok()
}

fn color<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    let text = String::deserialize(deserializer)?;
    parse_color(&text).ok_or_else(|| D::Error::custom(format!("not a #rrggbb colour: {text}")))
}

fn optional_colors<'de, D: Deserializer<'de>, const N: usize>(
    deserializer: D,
) -> Result<Option<[u32; N]>, D::Error>
where
    [String; N]: Deserialize<'de>,
{
    colors(deserializer).map(Some)
}

fn colors<'de, D: Deserializer<'de>, const N: usize>(deserializer: D) -> Result<[u32; N], D::Error>
where
    [String; N]: Deserialize<'de>,
{
    let texts = <[String; N]>::deserialize(deserializer)?;
    let mut colors = [0; N];
    for (color, text) in colors.iter_mut().zip(texts) {
        *color = parse_color(&text)
            .ok_or_else(|| D::Error::custom(format!("not a #rrggbb colour: {text}")))?;
    }
    Ok(colors)
}

/// The built-in themes followed by the user's, and what went wrong.
///
/// A user theme replaces a built-in one of the same name.
pub fn load() -> (Vec<Theme>, Option<String>) {
    let mut themes: Vec<Theme> = BUILT_IN
        .iter()
        .map(|text| toml::from_str(text).expect("built-in theme is valid"))
        .collect();
    let mut problem = None;

    let entries = store::path("themes")
        .ok()
        .and_then(|d| fs::read_dir(d).ok());
    let mut files: Vec<_> = entries
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "toml"))
        .collect();
    files.sort();
    for file in files {
        let parsed = fs::read_to_string(&file)
            .map_err(|e| e.to_string())
            .and_then(|text| toml::from_str::<Theme>(&text).map_err(|e| e.message().to_owned()));
        match parsed {
            Ok(theme) => match themes.iter_mut().find(|t| t.name == theme.name) {
                Some(existing) => *existing = theme,
                None => themes.push(theme),
            },
            Err(error) => problem = Some(format!("Theme {}: {error}", file.display())),
        }
    }
    (themes, problem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_themes_are_valid() {
        for text in BUILT_IN {
            toml::from_str::<Theme>(text).unwrap();
        }
    }

    #[test]
    fn blends_a_gradient() {
        let gradient = [0x000000, 0x804020, 0xffffff];
        assert_eq!(blend(gradient, 0.0), 0x000000);
        assert_eq!(blend(gradient, 0.25), 0x402010);
        assert_eq!(blend(gradient, 0.5), 0x804020);
        assert_eq!(blend(gradient, 1.0), 0xffffff);
    }

    #[test]
    fn rejects_bad_colors() {
        assert_eq!(parse_color("#ff914d"), Some(0xff914d));
        assert_eq!(parse_color("ff914d"), None);
        assert_eq!(parse_color("#fff"), None);
    }
}
