//! State and input handling of the player.

use std::cell::Cell;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::Sender;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, App, Bounds, ClickEvent, Context, Entity, ExternalPaths, FocusHandle,
    Focusable, IntoElement, KeyBinding, MouseButton, MouseDownEvent, PathPromptOptions, Pixels,
    Render, ScrollStrategy, Size, Stateful, Task, UniformListScrollHandle, Window, actions, canvas,
    div, fill, prelude::*, px, rgb, size,
};
use subraum::audio::eq::EqSettings;
use subraum::audio::{self, Engine, State};
use subraum::ipc::{Item, Reply, Server};
use subraum::media::Media;
use subraum::playlist::{Playlist, Repeat, Track};
use subraum::playlist_file;
use subraum::radio::Favorites;
use subraum::session::{self, Session, ViewSize};
use subraum::status::{Status, clock};
use subraum::store;

use super::equalizer::{self, EqPanel};
use super::frame;
use super::layouts::Display;
use super::media;
use super::search::{self, Search};
use super::spectrum;
use super::text_input::{self, TextInput};
use super::theme::{self, Theme};

actions!(
    player,
    [
        PlayPause,
        Stop,
        Next,
        Previous,
        VolumeUp,
        VolumeDown,
        SelectUp,
        SelectDown,
        PlaySelected,
        Remove,
        Open,
        Save,
        ToggleShuffle,
        CycleRepeat,
        ToggleRecording,
        ToggleFrame,
        FindStation,
        FindTrack,
        Forward,
        Backward,
        NextTheme,
        PreviousTheme,
        ShowThemes,
        CloseThemes,
        NextSize,
        ShowEqualizer
    ]
);

const CONTEXT: &str = "Player";
const THEMES_CONTEXT: &str = "Themes";
/// How far a bar may fall per frame.
const FALL: f32 = 0.04;
const VOLUME_STEP: u8 = 5;
const SEEK_STEP: Duration = Duration::from_secs(5);
/// How long before the end of a file the following one is loaded.
const PREPARE: Duration = Duration::from_secs(5);

pub fn bind_keys(cx: &mut App) {
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("space", PlayPause, context),
        KeyBinding::new("s", Stop, context),
        KeyBinding::new("n", Next, context),
        KeyBinding::new("right", Next, context),
        KeyBinding::new("p", Previous, context),
        KeyBinding::new("left", Previous, context),
        KeyBinding::new("shift-right", Forward, context),
        KeyBinding::new("shift-left", Backward, context),
        KeyBinding::new("+", VolumeUp, context),
        KeyBinding::new("=", VolumeUp, context),
        KeyBinding::new("-", VolumeDown, context),
        KeyBinding::new("up", SelectUp, context),
        KeyBinding::new("down", SelectDown, context),
        KeyBinding::new("enter", PlaySelected, context),
        KeyBinding::new("delete", Remove, context),
        KeyBinding::new("ctrl-o", Open, context),
        KeyBinding::new("ctrl-s", Save, context),
        KeyBinding::new("z", ToggleShuffle, context),
        KeyBinding::new("r", CycleRepeat, context),
        KeyBinding::new("shift-r", ToggleRecording, context),
        KeyBinding::new("f", ToggleFrame, context),
        KeyBinding::new("ctrl-f", FindStation, context),
        KeyBinding::new("t", NextTheme, context),
        KeyBinding::new("shift-t", PreviousTheme, context),
        KeyBinding::new("ctrl-t", ShowThemes, context),
        KeyBinding::new("m", NextSize, context),
        KeyBinding::new("e", ShowEqualizer, context),
        KeyBinding::new("/", FindStation, context),
        KeyBinding::new("j", FindTrack, context),
        KeyBinding::new("ctrl-j", FindTrack, context),
        KeyBinding::new("ctrl-d", search::ToggleFavorite, context),
    ]);
    let context = Some(equalizer::CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", equalizer::Close, context),
        KeyBinding::new("e", equalizer::Close, context),
        KeyBinding::new("left", equalizer::SliderLeft, context),
        KeyBinding::new("right", equalizer::SliderRight, context),
        KeyBinding::new("up", equalizer::Raise, context),
        KeyBinding::new("down", equalizer::Lower, context),
        KeyBinding::new("0", equalizer::Zero, context),
        KeyBinding::new("o", equalizer::Toggle, context),
        KeyBinding::new("r", equalizer::Preset, context),
        KeyBinding::new("space", PlayPause, context),
        KeyBinding::new("s", Stop, context),
        KeyBinding::new("n", Next, context),
        KeyBinding::new("p", Previous, context),
        KeyBinding::new("+", VolumeUp, context),
        KeyBinding::new("=", VolumeUp, context),
        KeyBinding::new("-", VolumeDown, context),
        KeyBinding::new("t", NextTheme, context),
        KeyBinding::new("shift-t", PreviousTheme, context),
        KeyBinding::new("m", NextSize, context),
        KeyBinding::new("f", ToggleFrame, context),
        KeyBinding::new("/", FindStation, context),
        KeyBinding::new("ctrl-f", FindStation, context),
    ]);
    let context = Some(THEMES_CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", CloseThemes, context),
        KeyBinding::new("enter", CloseThemes, context),
        KeyBinding::new("ctrl-t", CloseThemes, context),
        KeyBinding::new("up", PreviousTheme, context),
        KeyBinding::new("down", NextTheme, context),
        KeyBinding::new("t", NextTheme, context),
        KeyBinding::new("shift-t", PreviousTheme, context),
        KeyBinding::new("space", PlayPause, context),
        KeyBinding::new("m", NextSize, context),
    ]);
    text_input::bind_keys(cx);
    let context = Some(search::CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", search::Close, context),
        KeyBinding::new("enter", search::Submit, context),
        KeyBinding::new("up", search::SearchUp, context),
        KeyBinding::new("down", search::SearchDown, context),
        KeyBinding::new("ctrl-d", search::ToggleFavorite, context),
        KeyBinding::new("ctrl-o", Open, context),
        KeyBinding::new("ctrl-t", NextTheme, context),
    ]);
}

/// A row of small blocks, coloured as far as `fraction`.
pub(super) fn paint_meter(
    bounds: Bounds<Pixels>,
    fraction: f32,
    gradient: [u32; 3],
    off: u32,
    window: &mut Window,
) {
    const PITCH: f32 = 6.0;
    let blocks = (f32::from(bounds.size.width) / PITCH) as usize;
    let height = px(8.);
    for block in 0..blocks {
        let position = block as f32 / blocks as f32;
        let color = if position < fraction {
            theme::blend(gradient, position)
        } else {
            off
        };
        let corner = bounds.origin
            + gpui::point(px(block as f32 * PITCH), (bounds.size.height - height) / 2.);
        window.paint_quad(fill(
            Bounds::new(corner, size(px(PITCH - 1.), height)),
            rgb(color),
        ));
    }
}

/// What the player is started with.
pub struct Startup {
    /// Given on the command line.
    pub tracks: Vec<Track>,
    /// Append them to the saved playlist instead of replacing it.
    pub append: bool,
    /// `None` if further calls cannot reach this instance.
    pub server: Option<Server>,
}

type SavedState = (
    u64,
    Option<usize>,
    u8,
    usize,
    ViewSize,
    EqSettings,
    bool,
    Repeat,
    bool,
);

pub struct PlayerView {
    pub(super) server: Option<Server>,
    /// Calls waiting for changes, with the status they know.
    pub(super) followers: Vec<(Sender<Reply>, Status)>,
    pub(super) window: AnyWindowHandle,
    pub(super) engine: Engine,
    pub(super) playlist: Playlist,
    pub(super) selected: usize,
    pub(super) favorites: Favorites,
    /// Set while the station search is open.
    pub(super) search: Option<Search>,
    /// Whether the list of themes is shown.
    pub(super) themes_open: bool,
    pub(super) theme_scroll: UniformListScrollHandle,
    /// The selected match, set while the playlist is searched.
    pub(super) find: Option<usize>,
    pub(super) eq_panel: EqPanel,
    pub(super) query: Entity<TextInput>,
    pub(super) search_scroll: UniformListScrollHandle,
    /// A problem to tell the user about.
    pub(super) notice: String,
    /// `None` if the saved session is unreadable and must be kept.
    session_path: Option<PathBuf>,
    pub(super) media: Option<Media>,
    pub(super) size: ViewSize,
    /// The view size the window has been resized for, and whether it had
    /// its own title bar.
    window_size: (ViewSize, bool),
    pub(super) frameless: bool,
    /// What `frameless` was when the current window was created.
    pub(super) window_frameless: bool,
    /// Set when the desktop has to be told about `frameless`.
    pub(super) frame_requested: bool,
    /// Restored when going back to the full view.
    full_window: Size<Pixels>,
    themes: Vec<Theme>,
    theme: usize,
    /// Playlist revision, current track, volume, theme, size and equalizer
    /// as last saved.
    saved: Option<SavedState>,
    /// Files in a row that could not be played.
    failures: usize,
    /// Where the seek bar was painted.
    seek_bar: Rc<Cell<Bounds<Pixels>>>,
    pub(super) levels: Vec<f32>,
    pub(super) scroll: UniformListScrollHandle,
    focus: FocusHandle,
    _ticker: Task<()>,
}

impl PlayerView {
    pub fn new(startup: Startup, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Startup {
            tracks,
            append,
            server,
        } = startup;
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // Frames stop while the window is hidden, so the playlist is advanced
        // by a timer instead of during rendering.
        let ticker = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
                let ticked = this.update(cx, |this, cx| {
                    this.engine.tick();
                    this.advance(cx);
                    if let Some(error) = this.engine.take_record_error() {
                        this.notice = format!("Recording failed: {error}");
                        cx.notify();
                    }
                    this.sync_media(cx);
                    this.serve_remote(cx);
                    this.notify_followers();
                    this.save_session(cx);
                });
                if ticked.is_err() {
                    break;
                }
            }
        });
        let (favorites, mut notice) = match Favorites::load() {
            Ok(favorites) => (favorites, String::new()),
            Err(error) => (
                Favorites::unsaved(),
                format!("Could not load favourites: {error}"),
            ),
        };
        let mut session_path = store::path(session::FILE).ok();
        let session: Option<Session> = match session_path.as_deref().map(store::load) {
            Some(Ok(session)) => session,
            Some(Err(error)) => {
                notice = format!("Could not restore the playlist: {error}");
                session_path = None;
                None
            }
            None => None,
        };
        let (themes, problem) = theme::load();
        if let Some(problem) = problem {
            notice = problem;
        }
        let theme = session
            .as_ref()
            .and_then(|s| themes.iter().position(|t| t.name == s.theme))
            .unwrap_or(0);
        let query = cx.new(|cx| TextInput::new("Station name", cx));
        cx.observe(&query, |this, _, cx| this.query_changed(cx))
            .detach();
        let view_size = session.as_ref().map_or(ViewSize::Full, |s| s.size);
        let frameless = session.as_ref().is_some_and(|s| s.frameless);
        let mut view = Self {
            server,
            followers: Vec::new(),
            window: window.window_handle(),
            size: view_size,
            window_size: (ViewSize::Full, false),
            frameless,
            window_frameless: frameless,
            frame_requested: false,
            full_window: window.viewport_size(),
            query,
            media: media::connect(window),
            themes,
            theme,
            session_path,
            saved: None,
            failures: 0,
            seek_bar: Rc::default(),
            favorites,
            search: None,
            find: None,
            themes_open: false,
            theme_scroll: UniformListScrollHandle::new(),
            eq_panel: EqPanel::default(),
            search_scroll: UniformListScrollHandle::new(),
            notice,
            engine: Engine::new(),
            playlist: Playlist::default(),
            selected: 0,
            levels: vec![0.0; spectrum::BANDS],
            scroll: UniformListScrollHandle::new(),
            focus,
            _ticker: ticker,
        };
        if let Some(session) = &session {
            view.engine.set_volume(session.volume);
            view.engine.set_eq(session.eq);
            view.playlist.repeat = session.repeat;
            view.playlist.set_shuffle(session.shuffle);
        }
        // Arguments replace the saved playlist and start playing. A restored
        // playlist waits for the user.
        let (tracks, tracks_to_append) = if append {
            (Vec::new(), tracks)
        } else {
            (tracks, Vec::new())
        };
        match session {
            _ if !tracks.is_empty() => {
                view.playlist.extend(tracks);
                view.play(0, cx);
            }
            Some(session) => {
                view.playlist.extend(session.tracks);
                if let Some(current) = session.current
                    && view.playlist.select(current).is_some()
                {
                    view.select(current, cx);
                }
            }
            None => {}
        }
        if append && !tracks_to_append.is_empty() {
            let first = view.playlist.tracks().len();
            view.playlist.extend(tracks_to_append);
            view.play(first, cx);
        }
        view
    }

    /// Takes over a new window.
    pub(super) fn attach(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window = window.window_handle();
        self.window_frameless = self.frameless;
        self.focus.focus(window, cx);
        // The media controls belong to a window.
        self.media = None;
        self.media = media::connect(window);
        cx.notify();
    }

    pub(super) fn play(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(track) = self.playlist.select(index) {
            self.engine.play(track.clone());
            self.select(index, cx);
        }
    }

    fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.selected = index.min(self.playlist.tracks().len().saturating_sub(1));
        self.scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub(super) fn theme(&self) -> &Theme {
        &self.themes[self.theme]
    }

    pub(super) fn next_theme(&mut self, cx: &mut Context<Self>) {
        self.theme = (self.theme + 1) % self.themes.len();
        self.show_theme();
        cx.notify();
    }

    pub(super) fn previous_theme(&mut self, cx: &mut Context<Self>) {
        self.theme = (self.theme + self.themes.len() - 1) % self.themes.len();
        self.show_theme();
        cx.notify();
    }

    /// Opens the list of themes, or closes it.
    pub(super) fn toggle_themes(&mut self, cx: &mut Context<Self>) {
        self.themes_open = !self.themes_open;
        if self.themes_open {
            // The list needs room.
            self.size = ViewSize::Full;
            self.search = None;
            self.find = None;
            self.eq_panel.open = false;
            self.show_theme();
        }
        cx.notify();
    }

    /// Keeps the current theme visible in the list.
    fn show_theme(&self) {
        self.theme_scroll
            .scroll_to_item(self.theme, ScrollStrategy::Nearest);
    }

    fn set_theme(&mut self, index: usize, cx: &mut Context<Self>) {
        self.theme = index;
        cx.notify();
    }

    /// One row per theme, the current one marked.
    pub(super) fn theme_rows(
        &self,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<gpui::Div>> {
        let theme = self.theme();
        range
            .filter_map(|i| Some((i, self.themes.get(i)?)))
            .map(|(i, listed)| {
                theme
                    .corners(div())
                    .id(i)
                    .w_full()
                    .px_2()
                    .py_0p5()
                    .text_sm()
                    .cursor_pointer()
                    .when(i == self.theme, |row| {
                        row.bg(rgb(theme.surface)).text_color(rgb(theme.accent))
                    })
                    .child(listed.name.clone())
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.set_theme(i, cx);
                        if event.click_count() > 1 {
                            this.toggle_themes(cx);
                        }
                    }))
            })
            .collect()
    }

    pub(super) fn theme_count(&self) -> usize {
        self.themes.len()
    }

    pub(super) fn next_size(&mut self, cx: &mut Context<Self>) {
        self.size = self.size.next();
        // Panels only exist in the full view.
        self.search = None;
        self.find = None;
        self.themes_open = false;
        self.eq_panel.open = false;
        cx.notify();
    }

    /// Makes the window fit a changed view size.
    fn resize_window(&mut self, window: &mut Window, bar: bool) {
        if self.window_size == (self.size, bar) {
            return;
        }
        let was_full = self.window_size.0 == ViewSize::Full;
        // A full window keeps its size, with or without the bar.
        if was_full && self.size == ViewSize::Full {
            self.window_size.1 = bar;
            return;
        }
        if was_full {
            self.full_window = window.viewport_size();
        }
        window.resize(match self.size {
            ViewSize::Full => self.full_window,
            ViewSize::Mini => size(px(360.), px(if bar { 150. + frame::BAR } else { 150. })),
            ViewSize::Strip => size(px(640.), px(52.)),
        });
        self.window_size = (self.size, bar);
    }

    pub(super) fn stop(&mut self, cx: &mut Context<Self>) {
        self.engine.stop();
        cx.notify();
    }

    pub(super) fn louder(&mut self, cx: &mut Context<Self>) {
        self.change_volume(true, cx);
    }

    pub(super) fn quieter(&mut self, cx: &mut Context<Self>) {
        self.change_volume(false, cx);
    }

    /// Writes the session if something in it has changed.
    fn save_session(&mut self, cx: &mut Context<Self>) {
        let Some(path) = &self.session_path else {
            return;
        };
        let key = (
            self.playlist.revision(),
            self.playlist.current(),
            self.engine.volume(),
            self.theme,
            self.size,
            self.engine.eq(),
            self.playlist.shuffle(),
            self.playlist.repeat,
            self.frameless,
        );
        if self.saved == Some(key) {
            return;
        }
        self.saved = Some(key);
        let session = Session {
            tracks: self.playlist.tracks().to_vec(),
            current: key.1,
            volume: key.2,
            theme: self.theme().name.clone(),
            size: self.size,
            eq: key.5,
            shuffle: key.6,
            repeat: key.7,
            frameless: key.8,
        };
        if let Err(error) = store::save(path, &session) {
            self.notice = format!("Could not save the playlist: {error}");
            cx.notify();
        }
    }

    pub(super) fn seek_by(&mut self, forward: bool, cx: &mut Context<Self>) {
        let position = self.engine.status().position;
        self.engine.seek(if forward {
            position + SEEK_STEP
        } else {
            position.saturating_sub(SEEK_STEP)
        });
        cx.notify();
    }

    /// Seeks to where the seek bar was clicked.
    fn seek_to(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let bar = self.seek_bar.get();
        if let Some(duration) = self.engine.status().duration
            && bar.size.width > px(0.)
        {
            let fraction = (event.position.x - bar.origin.x) / bar.size.width;
            self.engine.seek(duration.mul_f32(fraction.clamp(0.0, 1.0)));
            cx.notify();
        }
    }

    pub(super) fn seek_slider(&self, fraction: f32, cx: &mut Context<Self>) -> impl IntoElement {
        let painted = self.seek_bar.clone();
        let (accent, surface) = (self.theme().accent, self.theme().surface);
        let gradient = self.theme().gradient;
        div()
            .h_3()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event, _, cx| this.seek_to(event, cx)),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        painted.set(bounds);
                        if let Some(gradient) = gradient {
                            paint_meter(bounds, fraction, gradient, surface, window);
                            return;
                        }
                        let height = px(4.);
                        let origin = gpui::point(
                            bounds.origin.x,
                            bounds.origin.y + (bounds.size.height - height) / 2.,
                        );
                        for (width, color) in [
                            (bounds.size.width, surface),
                            (bounds.size.width * fraction, accent),
                        ] {
                            window.paint_quad(fill(
                                Bounds::new(origin, size(width, height)),
                                rgb(color),
                            ));
                        }
                    },
                )
                .size_full(),
            )
    }

    /// Moves on when a file has ended or could not be played.
    fn advance(&mut self, cx: &mut Context<Self>) {
        let is_file = self
            .playlist
            .current()
            .is_some_and(|i| matches!(self.playlist.tracks()[i], Track::File { .. }));
        let status = self.engine.status();
        // The engine has moved on to the prepared file by itself.
        if self.engine.take_advanced()
            && let Some(next) = self.playlist.following_index()
        {
            self.playlist.select(next);
            self.select(next, cx);
        }
        self.prepare_next();
        let next = match status.state {
            State::Playing => {
                self.failures = 0;
                None
            }
            State::Ended if is_file => self.playlist.following_index(),
            // Give up once nothing plays, repeating would go on forever.
            State::Error(_) if is_file && self.failures < self.playlist.tracks().len() => {
                let next = self.playlist.next_index();
                self.failures += usize::from(next.is_some());
                next
            }
            _ => None,
        };
        if let Some(next) = next {
            self.play(next, cx);
        }
    }

    /// Hands the following file to the engine shortly before the current one
    /// ends, so that there is no gap between them.
    fn prepare_next(&mut self) {
        let status = self.engine.status();
        let ending = matches!(status.state, State::Playing | State::Paused)
            && status
                .duration
                .is_some_and(|d| d.saturating_sub(status.position) < PREPARE);
        let next = ending
            .then(|| self.playlist.following_index())
            .flatten()
            .map(|i| self.playlist.tracks()[i].clone());
        self.engine.prepare(next);
    }

    pub(super) fn toggle_shuffle(&mut self, cx: &mut Context<Self>) {
        self.playlist.set_shuffle(!self.playlist.shuffle());
        cx.notify();
    }

    pub(super) fn set_recording(&mut self, on: bool) -> Result<(), String> {
        let folder = if on {
            Some(audio::recordings_folder().ok_or("no folder for recordings")?)
        } else {
            None
        };
        self.engine.record(folder)
    }

    pub(super) fn toggle_recording(&mut self, cx: &mut Context<Self>) {
        self.notice = match self.set_recording(!self.engine.is_recording()) {
            Ok(()) => String::new(),
            Err(error) => format!("Cannot record: {error}"),
        };
        cx.notify();
    }

    pub(super) fn cycle_repeat(&mut self, cx: &mut Context<Self>) {
        self.playlist.repeat = self.playlist.repeat.next();
        cx.notify();
    }

    pub(super) fn play_pause(&mut self, cx: &mut Context<Self>) {
        let current = self.playlist.current();
        let is_stream =
            current.is_some_and(|i| matches!(self.playlist.tracks()[i], Track::Stream { .. }));
        match self.engine.status().state {
            // A paused live stream would fall behind, so stop it and
            // reconnect on resume.
            State::Playing | State::Connecting | State::Reconnecting if is_stream => {
                self.engine.stop();
            }
            State::Playing => self.engine.pause(),
            State::Paused => self.engine.resume(),
            State::Connecting | State::Reconnecting => {}
            State::Stopped | State::Ended | State::Error(_) => {
                self.play(current.unwrap_or(self.selected), cx);
            }
        }
        cx.notify();
    }

    pub(super) fn next(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.playlist.next_index() {
            self.play(index, cx);
        }
    }

    pub(super) fn previous(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.playlist.previous_index() {
            self.play(index, cx);
        }
    }

    fn change_volume(&mut self, up: bool, cx: &mut Context<Self>) {
        let volume = self.engine.volume();
        self.engine.set_volume(if up {
            volume.saturating_add(VOLUME_STEP)
        } else {
            volume.saturating_sub(VOLUME_STEP)
        });
        cx.notify();
    }

    pub(super) fn remove(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.playlist.remove(index) {
            self.engine.close();
        }
        // Stay on the same track if one above it is gone.
        let selected = self.selected - usize::from(index < self.selected);
        self.select(selected, cx);
    }

    /// Appends files and folders, and starts them if nothing is playing.
    fn add(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.load(paths.into_iter().map(Item::Path).collect(), true, cx);
    }

    pub(super) fn open(&mut self, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = chosen.await {
                this.update(cx, |this, cx| this.add(paths, cx)).ok();
            }
        })
        .detach();
    }

    /// Asks for a file and writes the playlist to it.
    pub(super) fn save_playlist(&mut self, cx: &mut Context<Self>) {
        let folder = dirs::audio_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&folder, Some("playlist.m3u8"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = chosen.await else {
                return;
            };
            this.update(cx, |this, cx| {
                this.notice = match playlist_file::save(&path, this.playlist.tracks()) {
                    Ok(()) => String::new(),
                    Err(error) => format!("Could not save the playlist: {error}"),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Opens the station search, or closes it.
    pub(super) fn find_station(&mut self, cx: &mut Context<Self>) {
        // The results need room.
        self.size = ViewSize::Full;
        self.eq_panel.open = false;
        self.find = None;
        self.themes_open = false;
        self.search = match self.search {
            Some(_) => None,
            None => {
                self.query.update(cx, |query, cx| query.clear(cx));
                Some(Search::default())
            }
        };
        cx.notify();
    }

    pub(super) fn rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<gpui::Div>> {
        let shown = self.shown(cx);
        range
            .filter_map(|row| Some((row, *shown.get(row)?)))
            .map(|(row, i)| {
                let current = self.playlist.current() == Some(i);
                let favorite = matches!(
                    &self.playlist.tracks()[i],
                    Track::Stream { url, .. } if self.favorites.contains(url)
                );
                let selected = match self.find {
                    Some(found) => found == row,
                    None => self.selected == i,
                };
                let theme = self.theme();
                // The console layout fills the current row, the other one
                // only colours its text.
                let filled = current && theme.layout != theme::Layout::Modern;
                let fill = match theme.layout {
                    theme::Layout::Terminal => theme.panels[3],
                    _ => theme.accent,
                };
                let muted = if filled { theme.on_accent } else { theme.muted };
                theme
                    .corners(div())
                    .id(i)
                    .w_full()
                    .flex()
                    .gap_3()
                    .px_2()
                    .py_0p5()
                    .text_sm()
                    .when(selected, |row| row.bg(rgb(theme.surface)))
                    .when(current && !filled, |row| row.text_color(rgb(theme.accent)))
                    .when(filled, |row| {
                        row.bg(rgb(fill)).text_color(rgb(theme.on_accent))
                    })
                    .child(
                        div()
                            .w_8()
                            .text_color(rgb(muted))
                            .child((i + 1).to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(self.playlist.tracks()[i].name()),
                    )
                    .when(favorite, |row| row.child("★"))
                    .when_some(self.playlist.tracks()[i].duration(), |row, duration| {
                        row.child(div().text_color(rgb(muted)).child(clock(duration)))
                    })
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if this.find.is_some() {
                            this.find = Some(row);
                            if event.click_count() > 1 {
                                this.find_submit(cx);
                            }
                            cx.notify();
                        } else if event.click_count() > 1 {
                            this.play(i, cx);
                        } else {
                            this.select(i, cx);
                        }
                    }))
            })
            .collect()
    }
}

impl Render for PlayerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = self.engine.status();
        let (samples, sample_rate) = if status.state == State::Playing {
            self.engine.samples().latest()
        } else {
            (Vec::new(), 0)
        };
        let levels = audio::spectrum::levels(&samples, sample_rate, spectrum::BANDS);
        for (shown, new) in self.levels.iter_mut().zip(levels) {
            *shown = new.max(*shown - FALL);
        }
        let own_frame = self.own_frame(window);
        self.resize_window(window, own_frame);
        // Typing goes to the search field while the search is open.
        let field = self.query.focus_handle(cx);
        let typing = self.search.is_some() || self.find.is_some();
        if typing != field.is_focused(window) {
            let target = if typing { &field } else { &self.focus };
            window.focus(target, cx);
        }
        // Redraw continuously while the window is visible.
        window.request_animation_frame();

        let display = Display::new(status);
        let theme = self.theme().clone();

        div()
            .key_context(if typing {
                search::CONTEXT
            } else if self.themes_open {
                THEMES_CONTEXT
            } else if self.eq_panel.open {
                equalizer::CONTEXT
            } else {
                CONTEXT
            })
            .on_action(cx.listener(|this, _: &ShowEqualizer, _, cx| this.toggle_equalizer(cx)))
            .on_action(cx.listener(|this, _: &equalizer::Close, _, cx| this.toggle_equalizer(cx)))
            .on_action(cx.listener(|this, _: &equalizer::SliderLeft, _, cx| {
                this.eq_select(false, cx);
            }))
            .on_action(cx.listener(|this, _: &equalizer::SliderRight, _, cx| {
                this.eq_select(true, cx);
            }))
            .on_action(cx.listener(|this, _: &equalizer::Raise, _, cx| this.eq_step(true, cx)))
            .on_action(cx.listener(|this, _: &equalizer::Lower, _, cx| this.eq_step(false, cx)))
            .on_action(cx.listener(|this, _: &equalizer::Zero, _, cx| this.eq_zero(cx)))
            .on_action(cx.listener(|this, _: &equalizer::Toggle, _, cx| this.eq_toggle(cx)))
            .on_action(cx.listener(|this, _: &equalizer::Preset, _, cx| this.eq_next_preset(cx)))
            .on_mouse_move(cx.listener(|this, event, _, cx| this.eq_mouse_move(event, cx)))
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &PlayPause, _, cx| this.play_pause(cx)))
            .on_action(cx.listener(|this, _: &Stop, _, cx| this.stop(cx)))
            .on_action(cx.listener(|this, _: &NextTheme, _, cx| this.next_theme(cx)))
            .on_action(cx.listener(|this, _: &PreviousTheme, _, cx| this.previous_theme(cx)))
            .on_action(cx.listener(|this, _: &NextSize, _, cx| this.next_size(cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.next(cx)))
            .on_action(cx.listener(|this, _: &Previous, _, cx| this.previous(cx)))
            .on_action(cx.listener(|this, _: &Forward, _, cx| this.seek_by(true, cx)))
            .on_action(cx.listener(|this, _: &Backward, _, cx| this.seek_by(false, cx)))
            .on_action(cx.listener(|this, _: &VolumeUp, _, cx| this.change_volume(true, cx)))
            .on_action(cx.listener(|this, _: &VolumeDown, _, cx| this.change_volume(false, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| {
                this.select(this.selected.saturating_sub(1), cx);
            }))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| {
                this.select(this.selected + 1, cx);
            }))
            .on_action(cx.listener(|this, _: &PlaySelected, _, cx| this.play(this.selected, cx)))
            .on_action(cx.listener(|this, _: &Remove, _, cx| this.remove(this.selected, cx)))
            .on_action(cx.listener(|this, _: &Open, _, cx| this.open(cx)))
            .on_action(cx.listener(|this, _: &Save, _, cx| this.save_playlist(cx)))
            .on_action(cx.listener(|this, _: &ToggleShuffle, _, cx| this.toggle_shuffle(cx)))
            .on_action(cx.listener(|this, _: &CycleRepeat, _, cx| this.cycle_repeat(cx)))
            .on_action(cx.listener(|this, _: &ToggleRecording, _, cx| this.toggle_recording(cx)))
            .on_action(cx.listener(|this, _: &ToggleFrame, _, cx| this.toggle_frame(cx)))
            .on_action(cx.listener(|this, _: &FindStation, _, cx| this.find_station(cx)))
            .on_action(cx.listener(|this, _: &search::Close, _, cx| {
                this.search = None;
                this.close_find(cx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &search::Submit, _, cx| {
                if this.find.is_some() {
                    this.find_submit(cx);
                } else {
                    this.search_submit(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &search::SearchUp, _, cx| {
                if this.find.is_some() {
                    this.find_move(false, cx);
                } else {
                    this.search_move(false, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &search::SearchDown, _, cx| {
                if this.find.is_some() {
                    this.find_move(true, cx);
                } else {
                    this.search_move(true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &FindTrack, _, cx| this.find_track(cx)))
            .on_action(cx.listener(|this, _: &ShowThemes, _, cx| this.toggle_themes(cx)))
            .on_action(cx.listener(|this, _: &CloseThemes, _, cx| this.toggle_themes(cx)))
            .on_action(cx.listener(|this, _: &search::ToggleFavorite, _, cx| {
                this.toggle_favorite(cx);
            }))
            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                this.add(paths.paths().to_vec(), cx);
            }))
            .size_full()
            .bg(rgb(theme.background))
            .text_color(rgb(theme.text))
            .when_some(theme.font, |root, font| root.font_family(font))
            .flex()
            .flex_col()
            // Some views build the controls into their own top line.
            .when(own_frame && self.wants_title_bar(), |root| {
                root.child(self.title_bar(cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(self.layout(display, own_frame, cx)),
            )
            .when(own_frame && !cfg!(windows), frame::resize_handles)
    }
}
