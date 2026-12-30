//! The equalizer panel: preamp and ten sliders.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Bounds, Context, Div, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels,
    Stateful, actions, canvas, div, fill, point, prelude::*, px, rgb, size,
};
use subraum::audio::eq::{BANDS, EqSettings, FREQUENCIES, PRESETS, RANGE};
use subraum::session::ViewSize;

use super::view::PlayerView;

actions!(
    equalizer,
    [
        Close,
        SliderLeft,
        SliderRight,
        Raise,
        Lower,
        Zero,
        Toggle,
        Preset
    ]
);

pub const CONTEXT: &str = "Equalizer";
/// The preamp followed by the bands.
const SLIDERS: usize = BANDS + 1;
const STEP: f32 = 1.0;

#[derive(Default)]
pub struct EqPanel {
    pub open: bool,
    selected: usize,
    dragging: Option<usize>,
    /// Where each slider was painted.
    painted: [Rc<Cell<Bounds<Pixels>>>; SLIDERS],
}

fn gain(settings: &EqSettings, slider: usize) -> f32 {
    match slider {
        0 => settings.preamp,
        _ => settings.bands[slider - 1],
    }
}

fn label(slider: usize) -> String {
    match slider.checked_sub(1).map(|band| FREQUENCIES[band]) {
        None => "Pre".into(),
        Some(hz) if hz < 1_000 => hz.to_string(),
        Some(hz) => format!("{}K", hz / 1_000),
    }
}

/// The name of the preset the bands are set to.
fn preset_name(settings: &EqSettings) -> &'static str {
    PRESETS
        .iter()
        .find(|(_, bands)| *bands == settings.bands)
        .map_or("Custom", |(name, _)| name)
}

impl PlayerView {
    pub(super) fn toggle_equalizer(&mut self, cx: &mut Context<Self>) {
        self.eq_panel.open = !self.eq_panel.open;
        self.find = None;
        self.themes_open = false;
        self.eq_panel.dragging = None;
        if self.eq_panel.open {
            // The sliders need room, and replace the station search.
            self.size = ViewSize::Full;
            self.search = None;
        }
        cx.notify();
    }

    fn set_slider(&mut self, slider: usize, value: f32, cx: &mut Context<Self>) {
        let mut settings = self.engine.eq();
        match slider {
            0 => settings.preamp = value,
            _ => settings.bands[slider - 1] = value,
        }
        // Moving a slider is meant to be heard.
        settings.enabled = true;
        self.engine.set_eq(settings);
        self.eq_panel.selected = slider;
        cx.notify();
    }

    pub(super) fn eq_select(&mut self, right: bool, cx: &mut Context<Self>) {
        let selected = &mut self.eq_panel.selected;
        *selected = if right {
            (*selected + 1).min(SLIDERS - 1)
        } else {
            selected.saturating_sub(1)
        };
        cx.notify();
    }

    pub(super) fn eq_step(&mut self, up: bool, cx: &mut Context<Self>) {
        let slider = self.eq_panel.selected;
        let step = if up { STEP } else { -STEP };
        self.set_slider(slider, gain(&self.engine.eq(), slider) + step, cx);
    }

    pub(super) fn eq_zero(&mut self, cx: &mut Context<Self>) {
        self.set_slider(self.eq_panel.selected, 0.0, cx);
    }

    pub(super) fn eq_toggle(&mut self, cx: &mut Context<Self>) {
        let mut settings = self.engine.eq();
        settings.enabled = !settings.enabled;
        self.engine.set_eq(settings);
        cx.notify();
    }

    pub(super) fn eq_next_preset(&mut self, cx: &mut Context<Self>) {
        let mut settings = self.engine.eq();
        let current = PRESETS
            .iter()
            .position(|(_, bands)| *bands == settings.bands);
        settings.bands = PRESETS[current.map_or(0, |i| (i + 1) % PRESETS.len())].1;
        settings.enabled = true;
        self.engine.set_eq(settings);
        cx.notify();
    }

    /// Moves a slider to the height of the mouse.
    fn eq_drag(&mut self, slider: usize, y: Pixels, cx: &mut Context<Self>) {
        let bounds = self.eq_panel.painted[slider].get();
        if bounds.size.height <= px(0.) {
            return;
        }
        let from_top = ((y - bounds.origin.y) / bounds.size.height).clamp(0.0, 1.0);
        // Whole dB, so that zero is easy to hit.
        self.set_slider(slider, ((1.0 - 2.0 * from_top) * RANGE).round(), cx);
    }

    pub(super) fn eq_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(slider) = self.eq_panel.dragging else {
            return;
        };
        if event.pressed_button == Some(MouseButton::Left) {
            self.eq_drag(slider, event.position.y, cx);
        } else {
            self.eq_panel.dragging = None;
        }
    }

    fn eq_slider(
        &self,
        slider: usize,
        settings: &EqSettings,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = self.theme();
        let value = gain(settings, slider);
        let selected = slider == self.eq_panel.selected;
        let painted = self.eq_panel.painted[slider].clone();
        let surface = theme.surface;
        let fill_color = if settings.enabled {
            theme.accent
        } else {
            theme.muted
        };
        let knob = if selected { theme.text } else { fill_color };
        let track = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                painted.set(bounds);
                let middle = bounds.origin.x + bounds.size.width / 2.;
                let y =
                    |gain: f32| bounds.origin.y + bounds.size.height * ((1.0 - gain / RANGE) / 2.0);
                let mut bar = |top: Pixels, bottom: Pixels, width: f32, color: u32| {
                    window.paint_quad(fill(
                        Bounds::new(
                            point(middle - px(width / 2.), top),
                            size(px(width), bottom - top),
                        ),
                        rgb(color),
                    ));
                };
                bar(y(RANGE), y(-RANGE), 4., surface);
                bar(y(value.max(0.0)), y(value.min(0.0)), 4., fill_color);
                bar(y(0.0), y(0.0) + px(1.), 14., surface);
                bar(y(value) - px(3.), y(value) + px(3.), 16., knob);
            },
        )
        .size_full();

        div()
            .id(("slider", slider))
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .cursor_pointer()
            .text_xs()
            .text_color(rgb(if selected { theme.text } else { theme.muted }))
            .child(format!("{value:+.0}"))
            .child(div().flex_1().w_full().py_1().child(track))
            .child(label(slider))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if event.click_count > 1 {
                        this.set_slider(slider, 0.0, cx);
                    } else {
                        this.eq_panel.dragging = Some(slider);
                        this.eq_drag(slider, event.position.y, cx);
                    }
                }),
            )
    }

    pub(super) fn equalizer_panel(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let settings = self.engine.eq();
        let theme = self.theme();
        let chip = |button: Stateful<Div>| {
            theme
                .corners(button)
                .px_2()
                .py_0p5()
                .text_xs()
                .bg(rgb(theme.surface))
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(chip(self.button(
                        "eq-power",
                        if settings.enabled { "On" } else { "Off" },
                        cx,
                        Self::eq_toggle,
                    )))
                    .child(chip(self.button(
                        "eq-preset",
                        preset_name(&settings),
                        cx,
                        Self::eq_next_preset,
                    )))
                    .child(div().flex_1())
                    .child(chip(self.button(
                        "eq-close",
                        "Close",
                        cx,
                        Self::toggle_equalizer,
                    ))),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .children((0..SLIDERS).map(|slider| self.eq_slider(slider, &settings, cx))),
            )
    }
}
