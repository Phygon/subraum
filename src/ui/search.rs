//! The station search panel: favourites and results from the directory.

use std::ops::Range;

use gpui::{
    ClickEvent, Context, IntoElement, ScrollStrategy, Stateful, Task, actions, div, prelude::*,
    rgb, uniform_list,
};
use subraum::playlist::Track;
use subraum::radio::{self, Station};

use super::tooltip::with_hint;
use super::view::PlayerView;

actions!(
    search,
    [Close, Submit, SearchUp, SearchDown, ToggleFavorite]
);

pub const CONTEXT: &str = "Search";

#[derive(Default)]
pub struct Search {
    /// `None` shows the favourites.
    results: Option<Vec<Station>>,
    /// The query the results belong to, to tell when Enter should search.
    searched: String,
    message: String,
    selected: usize,
    pending: Option<Task<()>>,
}

impl PlayerView {
    /// Returns to the favourites when the search field is emptied.
    pub(super) fn query_changed(&mut self, cx: &mut Context<Self>) {
        // A new query of the playlist starts at its first match.
        if let Some(selected) = &mut self.find {
            *selected = 0;
            cx.notify();
        }
        if self.query.read(cx).text().is_empty()
            && let Some(search) = &mut self.search
        {
            *search = Search::default();
            cx.notify();
        }
    }

    fn search_stations(&self) -> &[Station] {
        match &self.search {
            Some(Search {
                results: Some(results),
                ..
            }) => results,
            _ => self.favorites.stations(),
        }
    }

    pub(super) fn search_move(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.search_stations().len();
        if let Some(search) = &mut self.search {
            search.selected = if down {
                (search.selected + 1).min(count.saturating_sub(1))
            } else {
                search.selected.saturating_sub(1)
            };
            self.search_scroll
                .scroll_to_item(search.selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    /// Enter searches for a new query, otherwise plays the selection.
    pub(super) fn search_submit(&mut self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).text().trim().to_owned();
        let Some(search) = &mut self.search else {
            return;
        };
        if query.is_empty() || query == search.searched {
            let selected = search.selected;
            self.play_station(selected, cx);
            return;
        }
        search.searched = query.clone();
        search.message = "Searching…".into();
        let request = cx.background_spawn(async move { radio::search(&query) });
        // Replacing the task cancels an older search.
        search.pending = Some(cx.spawn(async move |this, cx| {
            let found = request.await;
            this.update(cx, |this, cx| {
                if let Some(search) = &mut this.search {
                    search.selected = 0;
                    match found {
                        Ok(stations) => {
                            search.message = if stations.is_empty() {
                                "No stations found".into()
                            } else {
                                String::new()
                            };
                            search.results = Some(stations);
                        }
                        Err(error) => {
                            search.message = format!("Search failed: {error}");
                            search.searched.clear();
                        }
                    }
                    cx.notify();
                }
            })
            .ok();
        }));
        cx.notify();
    }

    fn play_station(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(station) = self.search_stations().get(index).cloned() else {
            return;
        };
        self.search = None;
        self.play_favorite(station, cx);
    }

    /// Plays a station, adding it to the playlist if it is not in it.
    pub(super) fn play_favorite(&mut self, station: Station, cx: &mut Context<Self>) {
        let position = self.playlist.find_stream(&station.url).unwrap_or_else(|| {
            self.playlist.extend([station.track()]);
            self.playlist.tracks().len() - 1
        });
        self.play(position, cx);
    }

    /// Toggles the selected station, or the selected stream of the playlist.
    pub(super) fn toggle_favorite(&mut self, cx: &mut Context<Self>) {
        let station = if let Some(search) = &self.search {
            self.search_stations().get(search.selected).cloned()
        } else {
            match self.playlist.tracks().get(self.selected) {
                Some(Track::Stream { url, name }) => Some(Station {
                    name: name.clone(),
                    url: url.clone(),
                    codec: String::new(),
                    bitrate: 0,
                }),
                _ => None,
            }
        };
        if let Some(station) = station {
            self.toggle_station(station, cx);
        }
    }

    fn toggle_station(&mut self, station: Station, cx: &mut Context<Self>) {
        if let Err(error) = self.favorites.toggle(station) {
            self.notice = format!("Could not save favourites: {error}");
        }
        cx.notify();
    }

    fn station_rows(
        &mut self,
        range: Range<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<gpui::Div>> {
        let selected = self.search.as_ref().map_or(0, |s| s.selected);
        let theme = self.theme().clone();
        let stations = self.search_stations();
        range
            .filter_map(|i| Some((i, stations.get(i)?.clone())))
            .map(|(i, station)| {
                let favorite = self.favorites.contains(&station.url);
                let detail = match station.bitrate {
                    0 => station.codec.clone(),
                    rate => format!("{} {rate}", station.codec),
                };
                let name = station.name.clone();
                theme
                    .corners(div())
                    .id(i)
                    .w_full()
                    .flex()
                    .gap_2()
                    .px_2()
                    .py_0p5()
                    .text_sm()
                    .when(i == selected, |row| row.bg(rgb(theme.surface)))
                    .child(
                        with_hint(div().id("star"), "star", &theme)
                            .w_5()
                            .cursor_pointer()
                            .text_color(rgb(if favorite { theme.accent } else { theme.muted }))
                            .child(if favorite { "★" } else { "☆" })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle_station(station.clone(), cx);
                            })),
                    )
                    .child(div().flex_1().truncate().child(name))
                    .child(div().text_color(rgb(theme.muted)).child(detail))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if event.click_count() > 1 {
                            this.play_station(i, cx);
                        } else if let Some(search) = &mut this.search {
                            search.selected = i;
                            cx.notify();
                        }
                    }))
            })
            .collect()
    }

    pub(super) fn search_panel(
        &self,
        search: &Search,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let theme = self.theme();
        let message = match (&search.results, search.message.is_empty()) {
            (_, false) => search.message.clone(),
            (Some(_), true) => "Enter plays · Ctrl+D favourite · Esc closes".into(),
            (None, true) if self.favorites.stations().is_empty() => {
                "Type a station name and press Enter".into()
            }
            (None, true) => "Favourites".into(),
        };
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                theme
                    .corners(div())
                    .px_2()
                    .py_1()
                    .border_1()
                    .border_color(rgb(theme.accent))
                    .text_sm()
                    .child(self.query.clone()),
            )
            .child(div().text_xs().text_color(rgb(theme.muted)).child(message))
            .child(
                uniform_list(
                    "stations",
                    self.search_stations().len(),
                    cx.processor(|this, range, _, cx| this.station_rows(range, cx)),
                )
                .track_scroll(&self.search_scroll)
                .flex_1(),
            )
    }
}
