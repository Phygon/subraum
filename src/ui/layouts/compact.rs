//! The small views: a mini player and a single line strip.

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};

use super::{Action, Display};
use crate::ui::frame::drag_handle;
use crate::ui::theme::Layout;
use crate::ui::view::PlayerView;

impl PlayerView {
    pub(super) fn mini(
        &mut self,
        display: Display,
        own_frame: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let console = self.theme().layout == Layout::Console;
        let theme = self.theme();
        let (accent, muted) = (theme.accent, theme.muted);
        let title = if console {
            display.title.to_uppercase()
        } else {
            display.title
        };
        let headline = if console {
            display.headline.to_uppercase()
        } else {
            display.headline
        };

        let content = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .justify_between()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().text_lg().truncate().child(title))
                    // Otherwise it is in the title bar.
                    .when(!own_frame, |row| row.child(self.corner_buttons(false, cx))),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap_2()
                    .text_xs()
                    .text_color(rgb(if console { muted } else { accent }))
                    .child(div().truncate().child(headline))
                    .child(display.time),
            )
            .child(div().h(px(38.)).child(self.spectrum_bars(8)))
            .when_some(display.progress, |content, progress| {
                content.child(self.seek_slider(progress, cx))
            })
            .child(
                self.transport(display.playing, cx)
                    .child(div().flex_1())
                    .child(self.compact_button("quieter", "−", 1, cx, Self::quieter))
                    .child(div().text_sm().child(format!("{}", self.engine.volume())))
                    .child(self.compact_button("louder", "+", 1, cx, Self::louder)),
            );

        div().size_full().flex().p_2().child(content)
    }

    pub(super) fn strip(
        &mut self,
        display: Display,
        own_frame: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let console = self.theme().layout == Layout::Console;
        // Without a title, say what is going on instead.
        let text = if display.title.is_empty() || !display.playing {
            format!("{}  {}", display.headline, display.title)
        } else {
            display.title
        };
        let text = if console { text.to_uppercase() } else { text };

        div()
            .size_full()
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .child(self.transport(display.playing, cx))
            // The title is the handle to move the window by.
            .child(drag_handle(div().flex_1().min_w_0()).child(div().truncate().child(text)))
            .child(div().text_xs().child(display.time))
            .child(div().w(px(96.)).h(px(28.)).child(self.spectrum_bars(6)))
            .child(self.corner_buttons(own_frame, cx))
    }

    /// Previous, play or pause, next.
    fn transport(&self, playing: bool, cx: &mut Context<Self>) -> Div {
        // Text mode sticks to ASCII.
        let (previous, toggle, next) = match (self.theme().layout, playing) {
            (Layout::Terminal, true) => ("<<", "||", ">>"),
            (Layout::Terminal, false) => ("<<", ">", ">>"),
            (_, true) => ("◀◀", "▮▮", "▶▶"),
            (_, false) => ("◀◀", "▶", "▶▶"),
        };
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(self.compact_button("prev", previous, 2, cx, Self::previous))
            .child(self.compact_button("play", toggle, 0, cx, Self::play_pause))
            .child(self.compact_button("next", next, 2, cx, Self::next))
    }

    /// `panel` picks the colour in the console theme.
    fn compact_button(
        &self,
        id: &'static str,
        label: &'static str,
        panel: usize,
        cx: &mut Context<Self>,
        action: Action,
    ) -> Stateful<Div> {
        let theme = self.theme();
        let button = self
            .button(id, label, cx, action)
            .min_w(px(30.))
            .flex()
            .justify_center()
            .px_1()
            .py_0p5()
            .text_sm()
            // Other fonts may draw these symbols as colour emoji.
            .font_family("DejaVu Sans Mono");
        match theme.layout {
            Layout::Console => button
                .rounded_full()
                .bg(rgb(theme.panels[panel]))
                .text_color(rgb(theme.on_accent)),
            Layout::Modern => button.rounded_md().bg(rgb(theme.surface)),
            Layout::Terminal => button
                .bg(rgb(theme.panels[2]))
                .text_color(rgb(theme.on_accent)),
        }
    }
}
