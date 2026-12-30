//! Carries out the commands of further `subraum` calls.

use std::time::Duration;

use gpui::{AppContext, Context};
use subraum::audio::State;
use subraum::ipc::{Answer, Command, Item, Reply, Seek, Volume};
use subraum::playlist::Track;
use subraum::playlist_file;
use subraum::radio::Station;
use subraum::status::{Listed, Status};

use super::view::PlayerView;

impl PlayerView {
    pub(super) fn serve_remote(&mut self, cx: &mut Context<Self>) {
        let Some(server) = &self.server else {
            return;
        };
        for request in server.requests() {
            let quit = request.command == Command::Quit;
            let follow = request.command == Command::Status { follow: true };
            let reply = self.execute(request.command, cx);
            let status = match &reply {
                Ok(Some(Answer::Status(status))) if follow => Some(status.clone()),
                _ => None,
            };
            // The caller may have given up.
            if request.reply.send(reply).is_ok()
                && let Some(status) = status
            {
                self.followers.push((request.reply, status));
            }
            if quit {
                // Leave time to send the reply before the process ends.
                cx.spawn(async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    cx.update(|cx| cx.quit());
                })
                .detach();
            }
        }
    }

    /// Tells the followers what has changed since their last status.
    pub(super) fn notify_followers(&mut self) {
        if self.followers.is_empty() {
            return;
        }
        let status = self.summary();
        // Those that are gone are dropped.
        self.followers.retain_mut(|(reply, last)| {
            if !status.differs(last) {
                return true;
            }
            last.clone_from(&status);
            reply.send(Ok(Some(Answer::Status(status.clone())))).is_ok()
        });
    }

    fn execute(&mut self, command: Command, cx: &mut Context<Self>) -> Reply {
        let active = matches!(
            self.engine.status().state,
            State::Playing | State::Connecting | State::Reconnecting
        );
        match command {
            Command::Open { items, append } => {
                self.load(items, append, cx);
                if !append {
                    self.raise(cx);
                }
            }
            Command::Play if !active => self.play_pause(cx),
            Command::Pause if active => self.play_pause(cx),
            Command::Play | Command::Pause | Command::Quit => {}
            Command::PlayPause => self.play_pause(cx),
            Command::Stop => self.stop(cx),
            Command::Next => self.next(cx),
            Command::Previous => self.previous(cx),
            Command::Volume(change) => {
                let volume = self.engine.volume();
                self.engine.set_volume(match change {
                    Volume::Set(value) => value,
                    Volume::Up(step) => volume.saturating_add(step),
                    Volume::Down(step) => volume.saturating_sub(step),
                });
            }
            Command::Status { .. } => {
                return Ok(Some(Answer::Status(self.summary())));
            }
            Command::List => return Ok(Some(Answer::List(self.listed()))),
            Command::Seek(seek) => {
                let status = self.engine.status();
                if status.duration.is_none() {
                    return Err("can only seek within a file".into());
                }
                let seconds = Duration::from_secs;
                self.engine.seek(match seek {
                    Seek::To(at) => seconds(at),
                    Seek::Forward(step) => status.position.saturating_add(seconds(step)),
                    Seek::Back(step) => status.position.saturating_sub(seconds(step)),
                });
            }
            Command::Record(on) => {
                let on = on.unwrap_or(!self.engine.is_recording());
                self.set_recording(on)?;
            }
            Command::Shuffle(shuffle) => {
                let shuffle = shuffle.unwrap_or(!self.playlist.shuffle());
                self.playlist.set_shuffle(shuffle);
            }
            Command::Repeat(repeat) => {
                self.playlist.repeat = repeat.unwrap_or(self.playlist.repeat.next());
            }
            Command::PlayTrack(number) => {
                let index = self.numbered(number)?;
                self.play(index, cx);
            }
            Command::Remove(number) => {
                let index = self.numbered(number)?;
                self.remove(index, cx);
            }
            Command::Clear => {
                self.engine.close();
                self.playlist.clear();
                self.selected = 0;
            }
            Command::Radio(name) => {
                let station = self
                    .favorites
                    .find(&name)
                    .ok_or_else(|| format!("no favourite matches {name}"))?
                    .clone();
                self.play_favorite(station, cx);
            }
            Command::Favorite => self.remember_station()?,
            Command::Unfavorite => self.forget_station()?,
            Command::Save(path) => {
                playlist_file::save(&path, self.playlist.tracks())
                    .map_err(|error| format!("{}: {error}", path.display()))?;
            }
            Command::Raise => self.raise(cx),
        }
        cx.notify();
        Ok(None)
    }

    fn summary(&self) -> Status {
        Status {
            shuffle: self.playlist.shuffle(),
            repeat: self.playlist.repeat,
            ..Status::new(&self.engine.status(), self.engine.volume())
        }
    }

    /// The address and name of the current stream.
    fn current_station(&self) -> Result<(&str, &str), String> {
        match self.playlist.current().map(|i| &self.playlist.tracks()[i]) {
            Some(Track::Stream { url, name }) => Ok((url, name)),
            _ => Err("no station is selected".into()),
        }
    }

    /// Removes the current stream from the favourites, if it is one.
    fn forget_station(&mut self) -> Result<(), String> {
        let (url, _) = self.current_station()?;
        let found = self.favorites.stations().iter().find(|s| s.url == url);
        let Some(station) = found.cloned() else {
            return Ok(());
        };
        self.favorites
            .toggle(station)
            .map_err(|error| format!("could not save favourites: {error}"))
    }

    /// Adds the current stream to the favourites, if it is not one yet.
    fn remember_station(&mut self) -> Result<(), String> {
        let (url, name) = self.current_station()?;
        if self.favorites.contains(url) {
            return Ok(());
        }
        // A stream opened by its address is named by its server.
        let announced = self.engine.status().station;
        let station = Station {
            name: if name == url && !announced.is_empty() {
                announced
            } else {
                name.to_owned()
            },
            url: url.to_owned(),
            codec: String::new(),
            bitrate: 0,
        };
        self.favorites
            .toggle(station)
            .map_err(|error| format!("could not save favourites: {error}"))
    }

    /// The index of the track with a number counted from 1.
    fn numbered(&self, number: usize) -> Result<usize, String> {
        number
            .checked_sub(1)
            .filter(|&index| index < self.playlist.tracks().len())
            .ok_or_else(|| format!("there is no track {number}"))
    }

    fn listed(&self) -> Vec<Listed> {
        let current = self.playlist.current();
        self.playlist
            .tracks()
            .iter()
            .enumerate()
            .map(|(index, track)| Listed {
                index: index + 1,
                current: current == Some(index),
                name: track.name(),
                target: match track {
                    Track::File { path, .. } => path.to_string_lossy().into_owned(),
                    Track::Stream { url, .. } => url.clone(),
                },
                duration: track.duration().map(|duration| duration.as_secs()),
            })
            .collect()
    }

    /// Brings the window to the front, as far as the desktop allows it.
    fn raise(&self, cx: &mut Context<Self>) {
        let window = self.window;
        // The window cannot be updated while this view is.
        cx.defer(move |cx| {
            window
                .update(cx, |_, window, _| window.activate_window())
                .ok();
        });
    }

    /// Opens files, folders and addresses without blocking the window.
    pub(super) fn load(&mut self, items: Vec<Item>, append: bool, cx: &mut Context<Self>) {
        let scan =
            cx.background_spawn(
                async move { items.iter().flat_map(Item::tracks).collect::<Vec<_>>() },
            );
        cx.spawn(async move |this, cx| {
            let tracks = scan.await;
            this.update(cx, |this, cx| {
                // Nothing playable must not wipe the playlist.
                if tracks.is_empty() {
                    return;
                }
                if !append {
                    this.engine.stop();
                    this.playlist.clear();
                }
                let first = this.playlist.tracks().len();
                this.playlist.extend(tracks);
                let idle = !matches!(
                    this.engine.status().state,
                    State::Playing | State::Paused | State::Connecting | State::Reconnecting
                );
                if !append || idle {
                    this.play(first, cx);
                }
                cx.notify();
            })
        })
        .detach();
    }
}
