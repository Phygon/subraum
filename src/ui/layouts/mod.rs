//! How the parts of the player are arranged, and the parts themselves.

mod compact;
mod console;
mod modern;
mod terminal;

use gpui::{Context, Div, IntoElement, SharedString, Stateful, div, prelude::*, rgb, uniform_list};
use subraum::audio;
use subraum::audio::State;
use subraum::playlist::Repeat;
use subraum::session::ViewSize;
use subraum::status::Status;

use super::spectrum;
use super::theme::Layout;
use super::tooltip::with_hint;
use super::view::PlayerView;

/// The texts and flags derived from the playback status.
pub(super) struct Display {
    /// State and, for streams, the station.
    pub headline: String,
    pub title: String,
    pub time: String,
    pub playing: bool,
    /// Progress through a file, `None` for streams.
    pub progress: Option<f32>,
}

impl Display {
    pub fn new(status: audio::Status) -> Self {
        // The volume is not part of these texts.
        let text = Status::new(&status, 0);
        let progress = status.duration.map(|duration| {
            (status.position.as_secs_f32() / duration.as_secs_f32().max(1.0)).min(1.0)
        });
        Self {
            headline: text.headline(),
            time: text.time(),
            title: status.title,
            playing: status.state == State::Playing,
            progress,
        }
    }
}

pub(super) type Action = fn(&mut PlayerView, &mut Context<PlayerView>);

impl PlayerView {
    pub(super) fn layout(
        &mut self,
        display: Display,
        own_frame: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        match (self.size, self.theme().layout) {
            (ViewSize::Full, Layout::Modern) => self.modern(display, own_frame, cx),
            (ViewSize::Full, Layout::Console) => self.console(display, own_frame, cx),
            (ViewSize::Full, Layout::Terminal) => self.terminal(display, own_frame, cx),
            (ViewSize::Mini, _) => self.mini(display, own_frame, cx),
            (ViewSize::Strip, _) => self.strip(display, own_frame, cx),
        }
    }

    /// An unstyled button that runs `action`.
    pub(super) fn button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        action: Action,
    ) -> Stateful<Div> {
        let button = div().id(id);
        with_hint(button, id, self.theme())
            .cursor_pointer()
            .hover(|style| style.opacity(0.8))
            .child(label.into())
            .on_click(cx.listener(move |this, _, _, cx| action(this, cx)))
    }

    /// The switches for shuffling and repeating.
    fn modes(&self, cx: &mut Context<Self>) -> Div {
        let theme = self.theme();
        let (accent, muted) = (theme.accent, theme.muted);
        let color = |on| rgb(if on { accent } else { muted });
        let shuffle = self.playlist.shuffle();
        let repeat = self.playlist.repeat;
        div()
            .flex()
            .gap_3()
            .text_xs()
            .child(
                self.button("find", "Find", cx, PlayerView::find_track)
                    .text_color(color(self.find.is_some())),
            )
            .child(
                self.button(
                    "shuffle",
                    if shuffle {
                        "Shuffle: on"
                    } else {
                        "Shuffle: off"
                    },
                    cx,
                    PlayerView::toggle_shuffle,
                )
                .text_color(color(shuffle)),
            )
            .child(
                self.button(
                    "repeat",
                    format!("Repeat: {}", repeat.name()),
                    cx,
                    PlayerView::cycle_repeat,
                )
                .text_color(color(repeat != Repeat::Off)),
            )
            .child(
                self.button("record", "● Record", cx, PlayerView::toggle_recording)
                    .text_color(color(self.engine.is_recording())),
            )
    }

    /// Small views show fewer rows, and only half the bands.
    fn spectrum_bars(&self, segments: usize) -> impl IntoElement + use<> {
        let levels = if self.size == ViewSize::Full {
            self.levels.clone()
        } else {
            self.levels
                .chunks(2)
                .map(|pair| pair.iter().copied().fold(0.0, f32::max))
                .collect()
        };
        spectrum::spectrum(levels, segments, self.theme())
    }

    /// The playlist, or the station search while it is open.
    fn list(&mut self, cx: &mut Context<Self>) -> Div {
        let content = div().flex_1().flex().flex_col().min_h_0();
        let content = content.when(!self.notice.is_empty(), |content| {
            content.child(
                div()
                    .text_xs()
                    .text_color(rgb(self.theme().muted))
                    .child(self.notice.clone()),
            )
        });
        if self.eq_panel.open {
            return content.child(self.equalizer_panel(cx));
        }
        if self.themes_open {
            return content.child(
                uniform_list(
                    "themes",
                    self.theme_count(),
                    cx.processor(|this, range, _, cx| this.theme_rows(range, cx)),
                )
                .track_scroll(&self.theme_scroll)
                .flex_1(),
            );
        }
        match &self.search {
            Some(search) => content.child(self.search_panel(search, cx)),
            None => content
                .when(self.find.is_some(), |content| {
                    let theme = self.theme();
                    content.child(
                        theme
                            .corners(div())
                            .mb_1()
                            .px_2()
                            .py_1()
                            .border_1()
                            .border_color(rgb(theme.accent))
                            .text_sm()
                            .child(self.query.clone()),
                    )
                })
                .child(
                    uniform_list(
                        "playlist",
                        self.shown(cx).len(),
                        cx.processor(|this, range, _, cx| this.rows(range, cx)),
                    )
                    .track_scroll(&self.scroll)
                    .flex_1(),
                ),
        }
    }
}
