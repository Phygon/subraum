//! What a button does and which key does the same.

use gpui::{AnyView, App, AppContext, Context, IntoElement, Render, Window, div, prelude::*, rgb};

use super::theme::Theme;

/// The hint for the button with this id. Keep in step with the key bindings.
fn hint(id: &str) -> Option<&'static str> {
    Some(match id {
        "play" => "Play / pause (Space)",
        "stop" => "Stop (S)",
        "prev" => "Previous (P, ←)",
        "next" => "Next (N, →)",
        "quieter" => "Quieter (-)",
        "louder" => "Louder (+)",
        "open" => "Open files (Ctrl+O)",
        "save" => "Save playlist (Ctrl+S)",
        "radio" => "Station search (/, Ctrl+F)",
        "eq" => "Equalizer (E)",
        "size" | "size-corner" => "View size (M)",
        "frame" => "System title bar (F)",
        "minimize" => "Minimize",
        "close" => "Close (Ctrl+Q)",
        "theme" => "Themes (Ctrl+T, step with T and Shift+T)",
        "shuffle" => "Shuffle (Z)",
        "find" => "Search the playlist (J)",
        "record" => "Record web radio (Shift+R)",
        "repeat" => "Repeat off, all, one (R)",
        "star" => "Favourite (Ctrl+D)",
        "eq-power" => "Equalizer on / off (O)",
        "eq-preset" => "Next preset (R)",
        "eq-close" => "Close (E, Esc)",
        _ => return None,
    })
}

struct Tooltip {
    text: &'static str,
    theme: Theme,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        theme
            .corners(div())
            .px_2()
            .py_0p5()
            .border_1()
            .border_color(rgb(theme.muted))
            .bg(rgb(theme.background))
            .text_color(rgb(theme.text))
            .text_xs()
            .when_some(theme.font.clone(), |tip, font| tip.font_family(font))
            .child(self.text)
    }
}

/// Adds the hint for `id` to an element, if there is one.
pub fn with_hint<E: StatefulInteractiveElement>(element: E, id: &str, theme: &Theme) -> E {
    let Some(text) = hint(id) else {
        return element;
    };
    let theme = theme.clone();
    element.tooltip(move |_: &mut Window, cx: &mut App| -> AnyView {
        let theme = theme.clone();
        cx.new(|_| Tooltip { text, theme }).into()
    })
}
