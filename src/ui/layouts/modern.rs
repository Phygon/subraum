//! Flat, a single column.

use gpui::{Context, Div, Stateful, div, prelude::*, rgb};

use super::{Action, Display};
use crate::ui::view::PlayerView;

impl PlayerView {
    pub(super) fn modern(
        &mut self,
        display: Display,
        own_frame: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = self.theme().clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .text_color(rgb(theme.accent))
                    .child(div().truncate().child(display.headline))
                    .gap_2()
                    .child(div().flex_1())
                    .child(display.time)
                    // Otherwise it is in the title bar.
                    .when(!own_frame, |row| row.child(self.corner_buttons(false, cx))),
            )
            .child(div().text_lg().truncate().child(display.title))
            .child(div().h_24().child(self.spectrum_bars(16)))
            .when_some(display.progress, |root, progress| {
                root.child(self.seek_slider(progress, cx))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.flat("prev", "Prev", cx, Self::previous))
                    .child(self.flat(
                        "play",
                        if display.playing { "Pause" } else { "Play" },
                        cx,
                        Self::play_pause,
                    ))
                    .child(self.flat("stop", "Stop", cx, Self::stop))
                    .child(self.flat("next", "Next", cx, Self::next))
                    .child(div().flex_1())
                    .child(self.flat("quieter", "−", cx, Self::quieter))
                    .child(div().text_sm().child(format!("{}%", self.engine.volume())))
                    .child(self.flat("louder", "+", cx, Self::louder)),
            )
            .child(self.modes(cx))
            .child(self.list(cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .text_color(rgb(theme.muted))
                    .child(
                        self.flat("open", "Open", cx, Self::open)
                            .text_color(rgb(theme.text)),
                    )
                    .child(
                        self.flat("save", "Save", cx, Self::save_playlist)
                            .text_color(rgb(theme.text)),
                    )
                    .child(
                        self.flat("radio", "Radio", cx, Self::find_station)
                            .text_color(rgb(theme.text)),
                    )
                    .child(
                        self.flat("eq", "EQ", cx, Self::toggle_equalizer)
                            .text_color(rgb(theme.text)),
                    )
                    .child(div().flex_1())
                    .child(self.button("theme", theme.name, cx, Self::toggle_themes)),
            )
    }

    fn flat(
        &self,
        id: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
        action: Action,
    ) -> Stateful<Div> {
        self.button(id, label, cx, action)
            .px_2()
            .py_1()
            .rounded_md()
            .text_sm()
            .bg(rgb(self.theme().surface))
    }
}
