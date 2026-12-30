//! Search within the playlist: the list shows what matches the typed words.

use gpui::{Context, ScrollStrategy};

use super::view::PlayerView;

/// Whether every word of the query is part of the name, ignoring case.
fn matches(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query
        .to_lowercase()
        .split_whitespace()
        .all(|word| name.contains(word))
}

impl PlayerView {
    /// Opens the search field above the playlist, or closes it.
    pub(super) fn find_track(&mut self, cx: &mut Context<Self>) {
        // The results need room.
        self.size = subraum::session::ViewSize::Full;
        self.eq_panel.open = false;
        self.search = None;
        self.themes_open = false;
        match self.find {
            Some(_) => self.close_find(cx),
            None => {
                self.query.update(cx, |query, cx| query.clear(cx));
                self.find = Some(0);
            }
        }
        cx.notify();
    }

    pub(super) fn close_find(&mut self, cx: &mut Context<Self>) {
        if self.find.take().is_some() {
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Center);
            cx.notify();
        }
    }

    /// The indices of the tracks the list shows.
    pub(super) fn shown(&self, cx: &Context<Self>) -> Vec<usize> {
        let all = 0..self.playlist.tracks().len();
        if self.find.is_none() {
            return all.collect();
        }
        let query = self.query.read(cx).text().to_owned();
        all.filter(|&i| matches(&self.playlist.tracks()[i].name(), &query))
            .collect()
    }

    pub(super) fn find_move(&mut self, down: bool, cx: &mut Context<Self>) {
        let count = self.shown(cx).len();
        let Some(selected) = &mut self.find else {
            return;
        };
        *selected = if down {
            (*selected + 1).min(count.saturating_sub(1))
        } else {
            selected.saturating_sub(1)
        };
        self.scroll
            .scroll_to_item(*selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Plays the selected match.
    pub(super) fn find_submit(&mut self, cx: &mut Context<Self>) {
        let index = self
            .find
            .and_then(|selected| self.shown(cx).get(selected).copied());
        if let Some(index) = index {
            self.selected = index;
            self.close_find(cx);
            self.play(index, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_every_word() {
        assert!(matches("Daft Punk – Aerodynamic", "punk AERO"));
        assert!(matches("Anything", "  "));
        assert!(!matches("Daft Punk – Aerodynamic", "punk love"));
    }
}
