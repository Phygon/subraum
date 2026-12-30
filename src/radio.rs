//! Station search on radio-browser.info and the list of favourites.

use std::error::Error;
use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use stream_download::http::reqwest::{Client, Url};

use crate::playlist::Track;
use crate::store;

const SEARCH_URL: &str = "https://all.api.radio-browser.info/json/stations/search";
const USER_AGENT: &str = concat!("Subraum/", env!("CARGO_PKG_VERSION"));

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Station {
    pub name: String,
    pub url: String,
    pub codec: String,
    pub bitrate: u32,
}

impl Station {
    pub fn track(&self) -> Track {
        Track::Stream {
            url: self.url.clone(),
            name: self.name.clone(),
        }
    }
}

#[derive(Deserialize)]
struct Found {
    name: String,
    url_resolved: String,
    codec: String,
    bitrate: u32,
    hls: u8,
}

/// Returns the most popular stations whose name contains `name`.
pub fn search(name: &str) -> Result<Vec<Station>, Box<dyn Error + Send + Sync>> {
    let url = Url::parse_with_params(
        SEARCH_URL,
        [
            ("name", name),
            ("limit", "100"),
            ("hidebroken", "true"),
            ("order", "clickcount"),
            ("reverse", "true"),
        ],
    )?;
    let body = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            Client::builder()
                .user_agent(USER_AGENT)
                .timeout(Duration::from_secs(15))
                .build()?
                .get(url)
                .send()
                .await?
                .error_for_status()?
                .bytes()
                .await
        })?;
    parse(&body)
}

/// Parses a search response, leaving out stations that cannot be played.
fn parse(json: &[u8]) -> Result<Vec<Station>, Box<dyn Error + Send + Sync>> {
    let found: Vec<Found> = serde_json::from_slice(json)?;
    Ok(found
        .into_iter()
        // HLS is not supported yet.
        .filter(|s| s.hls == 0)
        .map(|s| Station {
            name: s.name.trim().to_owned(),
            url: s.url_resolved,
            codec: s.codec,
            bitrate: s.bitrate,
        })
        .collect())
}

/// The user's stations, saved as JSON.
pub struct Favorites {
    path: Option<PathBuf>,
    stations: Vec<Station>,
}

impl Favorites {
    /// Loads them from the configuration directory.
    pub fn load() -> Result<Self, Box<dyn Error + Send + Sync>> {
        Self::load_from(store::path("favorites.json")?)
    }

    fn load_from(path: PathBuf) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let stations = store::load(&path)?.unwrap_or_default();
        Ok(Self {
            path: Some(path),
            stations,
        })
    }

    /// A list that is never written, for when the file cannot be read: it
    /// must not be overwritten then.
    pub fn unsaved() -> Self {
        Self {
            path: None,
            stations: Vec::new(),
        }
    }

    pub fn stations(&self) -> &[Station] {
        &self.stations
    }

    /// The station of that name, or else the first whose name contains it,
    /// ignoring case.
    pub fn find(&self, name: &str) -> Option<&Station> {
        let wanted = name.to_lowercase();
        self.stations
            .iter()
            .find(|s| s.name.to_lowercase() == wanted)
            .or_else(|| {
                self.stations
                    .iter()
                    .find(|s| s.name.to_lowercase().contains(&wanted))
            })
    }

    pub fn contains(&self, url: &str) -> bool {
        self.stations.iter().any(|s| s.url == url)
    }

    /// Adds or removes a station and saves the list.
    pub fn toggle(&mut self, station: Station) -> Result<(), Box<dyn Error + Send + Sync>> {
        if self.contains(&station.url) {
            self.stations.retain(|s| s.url != station.url);
        } else {
            self.stations.push(station);
        }
        let Some(path) = &self.path else {
            return Err("favourites are not being saved".into());
        };
        store::save(path, &self.stations)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn skips_unplayable_stations() {
        let json = br#"[
            {"name":" A ","url_resolved":"http://a","codec":"MP3","bitrate":128,"hls":0},
            {"name":"B","url_resolved":"http://b","codec":"AAC","bitrate":96,"hls":1}
        ]"#;
        let names: Vec<_> = parse(json).unwrap().into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["A"]);
    }

    #[test]
    fn favorites_are_saved_and_loaded() {
        let dir = std::env::temp_dir().join(format!("subraum-fav-{}", std::process::id()));
        let path = dir.join("favorites.json");
        let station = Station {
            name: "A".into(),
            url: "http://a".into(),
            codec: "MP3".into(),
            bitrate: 128,
        };

        let mut favorites = Favorites::load_from(path.clone()).unwrap();
        favorites.toggle(station.clone()).unwrap();
        let loaded = Favorites::load_from(path.clone()).unwrap();
        assert_eq!(loaded.find("a"), Some(&station));
        assert_eq!(loaded.find("b"), None);
        assert_eq!(loaded.stations(), std::slice::from_ref(&station));
        favorites.toggle(station).unwrap();
        assert!(
            Favorites::load_from(path.clone())
                .unwrap()
                .stations()
                .is_empty()
        );

        fs::write(&path, "broken").unwrap();
        assert!(Favorites::load_from(path).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
