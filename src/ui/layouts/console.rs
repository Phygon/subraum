//! Coloured blocks framing the content, with a sidebar.

use gpui::{Context, Div, Stateful, div, prelude::*, px, rgb};

use super::{Action, Display};
use crate::ui::frame::drag_handle;
use crate::ui::view::PlayerView;

const SIDEBAR: f32 = 76.0;

impl PlayerView {
    pub(super) fn console(
        &mut self,
        display: Display,
        own_frame: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = self.theme().clone();
        let [first, second, third, fourth] = theme.panels;

        // The bar that turns into the sidebar, with a rounded inner corner.
        let elbow = |color: u32, top: bool| {
            let cut = div()
                .absolute()
                .left(px(SIDEBAR))
                .right_0()
                .bg(rgb(theme.background));
            let cut = if top {
                cut.top(px(16.)).bottom_0().rounded_tl(px(20.))
            } else {
                cut.top_0().bottom(px(12.)).rounded_bl(px(20.))
            };
            let bar = div().relative().flex_1().bg(rgb(color)).child(cut);
            if top {
                bar.h(px(44.)).rounded_tl(px(32.))
            } else {
                bar.h(px(30.)).rounded_bl(px(24.))
            }
        };
        let segment =
            |color: u32, width: f32, height: f32| div().w(px(width)).h(px(height)).bg(rgb(color));

        let header = div()
            .flex_1()
            .flex()
            .items_start()
            .gap_1()
            .child(elbow(first, true))
            .child(segment(second, 40., 16.))
            .child(segment(third, 70., 16.).rounded_r(px(8.)))
            .child(
                div()
                    .text_2xl()
                    .line_height(px(22.))
                    .text_color(rgb(first))
                    .child("SUBRAUM"),
            );
        // The buttons are further blocks of the header, which serves as title
        // bar without the one of the system.
        let block = |button: Stateful<Div>, color: u32| {
            button
                .w(px(24.))
                .h(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .font_family("DejaVu Sans Mono")
                .text_xs()
                .bg(rgb(color))
                .text_color(rgb(theme.on_accent))
        };
        let size = block(self.size_button(cx), first);
        let top = div().flex().items_start().gap_1();
        let top = if own_frame {
            let [restore, minimize, close] = self.control_buttons(cx);
            top.child(drag_handle(header))
                .child(size)
                .child(block(restore, second))
                .child(block(minimize, third))
                .child(block(close, fourth).rounded_r(px(8.)))
        } else {
            top.child(header).child(size.rounded_r(px(8.)))
        };

        let sidebar = div()
            .w(px(SIDEBAR))
            .flex()
            .flex_col()
            .gap_1()
            .child(self.block("open", "OPEN", second, cx, Self::open))
            .child(self.block("save", "SAVE", first, cx, Self::save_playlist))
            .child(self.block("radio", "RADIO", third, cx, Self::find_station))
            .child(self.block("theme", "THEME", fourth, cx, Self::toggle_themes))
            .child(self.block("eq", "EQ", third, cx, Self::toggle_equalizer))
            .child(div().flex_1().bg(rgb(second)));

        let content = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .text_2xl()
                    .truncate()
                    .child(display.title.to_uppercase()),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap_2()
                    .text_sm()
                    .text_color(rgb(theme.muted))
                    .child(div().truncate().child(display.headline.to_uppercase()))
                    .child(display.time),
            )
            .child(div().h_24().child(self.spectrum_bars(16)))
            .when_some(display.progress, |root, progress| {
                root.child(self.seek_slider(progress, cx))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.pill("prev", "PREV", third, cx, Self::previous))
                    .child(self.pill(
                        "play",
                        if display.playing { "PAUSE" } else { "PLAY" },
                        first,
                        cx,
                        Self::play_pause,
                    ))
                    .child(self.pill("stop", "STOP", fourth, cx, Self::stop))
                    .child(self.pill("next", "NEXT", third, cx, Self::next))
                    .child(div().flex_1())
                    .child(self.pill("quieter", "−", second, cx, Self::quieter))
                    .child(div().text_sm().child(format!("{}", self.engine.volume())))
                    .child(self.pill("louder", "+", second, cx, Self::louder)),
            )
            .child(self.modes(cx))
            .child(self.list(cx));

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .child(top)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap_2()
                    .child(sidebar)
                    .child(content),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_1()
                    .child(elbow(second, false))
                    .child(segment(first, 50., 12.))
                    .child(segment(third, 90., 12.).rounded_r(px(6.))),
            )
    }

    /// A sidebar button.
    fn block(
        &self,
        id: &'static str,
        label: &'static str,
        color: u32,
        cx: &mut Context<Self>,
        action: Action,
    ) -> Stateful<Div> {
        self.button(id, label, cx, action)
            .h(px(52.))
            .flex()
            .items_end()
            .justify_end()
            .px_2()
            .py_1()
            .text_sm()
            .bg(rgb(color))
            .text_color(rgb(self.theme().on_accent))
    }

    fn pill(
        &self,
        id: &'static str,
        label: &'static str,
        color: u32,
        cx: &mut Context<Self>,
        action: Action,
    ) -> Stateful<Div> {
        self.button(id, label, cx, action)
            .px_2()
            .py_0p5()
            .rounded_full()
            .text_sm()
            .bg(rgb(color))
            .text_color(rgb(self.theme().on_accent))
    }
}
