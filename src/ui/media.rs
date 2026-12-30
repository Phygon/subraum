//! Connects the player to the media keys.

use std::time::Duration;

use gpui::{Context, Window};
use subraum::audio::State;
use subraum::media::{Media, MediaControlEvent, NowPlaying, SeekDirection};

use super::view::PlayerView;

/// Returns `None` if the desktop offers no media controls.
pub fn connect(window: &Window) -> Option<Media> {
    #[cfg(target_os = "windows")]
    let hwnd = {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as *mut _),
            _ => return None,
        }
    };
    #[cfg(not(target_os = "windows"))]
    let hwnd = {
        let _ = window;
        None
    };
    Media::new(hwnd)
        .inspect_err(|error| eprintln!("No media controls: {error:?}"))
        .ok()
}

impl PlayerView {
    /// Carries out received commands and reports the current state.
    pub(super) fn sync_media(&mut self, cx: &mut Context<Self>) {
        let Some(media) = &self.media else {
            return;
        };
        for event in media.events() {
            self.handle_media(event, cx);
        }

        let status = self.engine.status();
        let now = NowPlaying {
            title: status.title,
            artist: status.station,
            duration: status.duration,
            position: Duration::from_secs(status.position.as_secs()),
            playing: matches!(
                status.state,
                State::Playing | State::Connecting | State::Reconnecting
            ),
            paused: status.state == State::Paused,
            volume: self.engine.volume(),
        };
        if let Some(media) = &mut self.media
            && media.publish(now).is_err()
        {
            // The service is gone, for example without a session bus.
            self.media = None;
        }
    }

    fn handle_media(&mut self, event: MediaControlEvent, cx: &mut Context<Self>) {
        let state = self.engine.status().state;
        let active = matches!(
            state,
            State::Playing | State::Connecting | State::Reconnecting
        );
        match event {
            MediaControlEvent::Toggle => self.play_pause(cx),
            MediaControlEvent::Play if !active => self.play_pause(cx),
            MediaControlEvent::Pause if active => self.play_pause(cx),
            MediaControlEvent::Stop => self.stop(cx),
            MediaControlEvent::Next => self.next(cx),
            MediaControlEvent::Previous => self.previous(cx),
            MediaControlEvent::Seek(direction) => {
                self.seek_by(direction == SeekDirection::Forward, cx);
            }
            MediaControlEvent::SeekBy(direction, amount) => {
                let position = self.engine.status().position;
                self.engine.seek(match direction {
                    SeekDirection::Forward => position.saturating_add(amount),
                    SeekDirection::Backward => position.saturating_sub(amount),
                });
            }
            MediaControlEvent::SetPosition(position) => self.engine.seek(position.0),
            MediaControlEvent::SetVolume(volume) => {
                self.engine
                    .set_volume((volume.clamp(0.0, 1.0) * 100.0).round() as u8);
            }
            MediaControlEvent::Quit => cx.quit(),
            _ => {}
        }
        cx.notify();
    }
}
