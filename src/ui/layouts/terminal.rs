//! A text mode look: framed boxes and a bar of keys, as in ncurses programs.

use gpui::{Context, Div, FontWeight, IntoElement, Stateful, canvas, div, prelude::*, px, rgb};

use super::{Action, Display};
use crate::ui::frame::drag_handle;
use crate::ui::view::{PlayerView, paint_meter};

impl PlayerView {
    pub(super) fn terminal(
        &mut self,
        display: Display,
        own_frame: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let muted = self.theme().muted;
        let list_title = if self.eq_panel.open {
            "Equalizer"
        } else if self.search.is_some() {
            "Radio"
        } else {
            "Playlist"
        };

        let now = div()
            .flex()
            .flex_col()
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .truncate()
                    .child(display.title),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap_2()
                    .text_color(rgb(muted))
                    .child(div().truncate().child(display.headline))
                    .child(display.time),
            )
            .when_some(display.progress, |now, progress| {
                now.child(self.seek_slider(progress, cx))
            })
            .when_some(self.theme().gradient, |now, gradient| {
                now.child(self.volume_meter(gradient))
            });
        let spectrum = div().h(px(68.)).child(self.spectrum_bars(8));
        let [first, second, third] = self.frame_colors();
        let list = self.list(cx);
        // The buttons sit in the top line of the first box, which serves as
        // title bar without the one of the system.
        let background = rgb(self.theme().background);
        let now = self
            .frame("Subraum", first, now)
            .when(own_frame, |top| {
                top.child(
                    drag_handle(div())
                        .absolute()
                        .top_0()
                        .left_0()
                        // Stays clear of the buttons.
                        .right(px(120.))
                        .h(px(16.)),
                )
            })
            .child(
                self.corner_buttons(own_frame, cx)
                    .absolute()
                    .top_0()
                    .right(px(10.))
                    .h(px(16.))
                    .bg(background),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .text_xs()
            .child(now)
            .child(self.frame("Spectrum", second, spectrum))
            .child(
                self.frame(list_title, third, list.h_full())
                    .flex_1()
                    .min_h_0(),
            )
            .child(self.key_bar(display.playing, cx))
    }

    fn volume_meter(&self, gradient: [u32; 3]) -> Div {
        let fraction = f32::from(self.engine.volume()) / 100.0;
        let theme = self.theme();
        let off = theme.surface;
        div()
            .flex()
            .items_center()
            .gap_2()
            .text_color(rgb(theme.muted))
            .child("vol")
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        paint_meter(bounds, fraction, gradient, off, window);
                    },
                )
                .flex_1()
                .h(px(12.)),
            )
    }

    fn frame_colors(&self) -> [u32; 3] {
        let theme = self.theme();
        theme.boxes.unwrap_or([theme.panels[0]; 3])
    }

    /// A box with its title set into the top line.
    fn frame(&self, title: &'static str, line: u32, content: impl IntoElement) -> Div {
        let theme = self.theme();
        let heading = theme.panels[1];
        let rounded = theme.boxes.is_some();
        div()
            .relative()
            .flex()
            .flex_col()
            .pt(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .border_1()
                    .border_color(rgb(line))
                    .when(rounded, |frame| frame.rounded_lg())
                    .px_2()
                    // Clears the title, which reaches into the box.
                    .pt(px(12.))
                    .pb_1()
                    .child(content),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left(px(10.))
                    .px_1()
                    .bg(rgb(theme.background))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(heading))
                    .child(title),
            )
    }

    /// Playback and volume on the first line, everything else on the second.
    fn key_bar(&self, playing: bool, cx: &mut Context<Self>) -> Div {
        let row = || div().flex().gap_2();
        let playback = row()
            .child(self.key(
                "play",
                "Spc",
                if playing { "Pause" } else { "Play " },
                cx,
                Self::play_pause,
            ))
            .child(self.key("stop", "s", "Stop", cx, Self::stop))
            .child(self.key("prev", "p", "Prev", cx, Self::previous))
            .child(self.key("next", "n", "Next", cx, Self::next))
            .child(div().flex_1())
            .child(self.key("quieter", "-", "", cx, Self::quieter))
            .child(div().child(format!("{}%", self.engine.volume())))
            .child(self.key("louder", "+", "", cx, Self::louder));
        let functions = row()
            .child(self.key("open", "^O", "Open", cx, Self::open))
            .child(self.key("radio", "/", "Radio", cx, Self::find_station))
            .child(self.key("eq", "e", "EQ", cx, Self::toggle_equalizer))
            .child(self.key("size", "m", "Mini", cx, Self::next_size))
            .child(self.key("theme", "t", "Theme", cx, Self::next_theme));
        let modes = row()
            .child(self.key("shuffle", "z", "Shuffle", cx, Self::toggle_shuffle))
            .child(self.key("repeat", "r", "Repeat", cx, Self::cycle_repeat))
            .child(self.key("save", "^S", "Save", cx, Self::save_playlist));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(playback)
            .child(functions)
            .child(modes)
    }

    /// The key that triggers an action, followed by its name.
    fn key(
        &self,
        id: &'static str,
        key: &'static str,
        name: &'static str,
        cx: &mut Context<Self>,
        action: Action,
    ) -> Stateful<Div> {
        let theme = self.theme();
        self.button(id, "", cx, action)
            .flex()
            .child(div().px_0p5().child(key))
            .when(!name.is_empty(), |button| {
                button.child(
                    div()
                        .px_0p5()
                        .bg(rgb(theme.panels[2]))
                        .text_color(rgb(theme.on_accent))
                        .child(name),
                )
            })
    }
}
