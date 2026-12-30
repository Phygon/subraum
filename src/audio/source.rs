//! Opens a track as a decoded audio source.

use std::error::Error;
use std::fs::File;
use std::io::BufReader;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use icy_metadata::{IcyHeaders, IcyMetadataReader, RequestIcyMetadata};
use rodio::{Decoder, Source};
use stream_download::http::HttpStream;
use stream_download::http::reqwest::Client;
use stream_download::storage::bounded::BoundedStorageProvider;
use stream_download::storage::memory::MemoryStorageProvider;
use stream_download::{Settings, StreamDownload};
use tokio::runtime::Runtime;

use super::Shared;
use super::aac::{self, AdtsSource};
use super::opus::{self, OpusSource};
use crate::playlist::Track;
use crate::playlist_file;

type Opened = (Box<dyn Source + Send>, Option<Runtime>);

pub(super) fn open(
    track: &Track,
    generation: u64,
    shared: &Arc<Mutex<Shared>>,
) -> Result<Opened, Box<dyn Error + Send + Sync>> {
    match track {
        Track::File { path, .. } => {
            let mut file = File::open(path)?;
            let source: Box<dyn Source + Send> = if opus::is_opus(&mut file)? {
                // Tags of files are already known from the playlist.
                Box::new(OpusSource::new(BufReader::new(file), Box::new(|_| {}))?)
            } else {
                Box::new(Decoder::try_from(file)?)
            };
            Ok((source, None))
        }
        Track::Stream { url, .. } => open_stream(url, generation, shared.clone()),
    }
}

fn open_stream(
    url: &str,
    generation: u64,
    shared: Arc<Mutex<Shared>>,
) -> Result<Opened, Box<dyn Error + Send + Sync>> {
    // The download task needs a worker of its own: decoding blocks.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()?;
    let guard = runtime.enter();

    let (reader, headers, is_aac) = runtime.block_on(async {
        let client = Client::builder()
            .request_icy_metadata()
            .connect_timeout(Duration::from_secs(10))
            .build()?;
        let address = if playlist_file::is_station_link(url) {
            follow(&client, url).await?
        } else {
            url.to_owned()
        };
        let stream = HttpStream::new(client, address.parse()?).await?;
        let headers = IcyHeaders::parse_from_headers(stream.headers());
        let is_aac = stream
            .content_type()
            .as_ref()
            .is_some_and(|t| aac::handles(&t.r#type, &t.subtype));
        // Buffer about three seconds before starting.
        let prefetch = u64::from(headers.bitrate().unwrap_or(128)) * 1000 / 8 * 3;
        let reader = StreamDownload::from_stream(
            stream,
            BoundedStorageProvider::new(
                MemoryStorageProvider,
                NonZeroUsize::new(512 * 1024).unwrap(),
            ),
            // A reconnect would desynchronise the metadata parser, so stop
            // instead.
            Settings::default()
                .prefetch_bytes(prefetch)
                .on_reconnect(|_, token| token.cancel()),
        )
        .await
        .map_err(|error| error.to_string())?;
        Ok::<_, Box<dyn Error + Send + Sync>>((reader, headers, is_aac))
    })?;

    let station = headers.name().unwrap_or(url).to_owned();
    update(&shared, generation, |s| s.status.station = station);

    let set_title = move |shared: &Mutex<Shared>, title: String| {
        update(shared, generation, |s| s.status.title = title);
    };
    let icy_shared = shared.clone();
    let mut reader = IcyMetadataReader::new(reader, headers.metadata_interval(), move |metadata| {
        if let Ok(metadata) = metadata
            && let Some(title) = metadata.stream_title()
        {
            set_title(&icy_shared, title.to_owned());
        }
    });

    let source: Box<dyn Source + Send> = if is_aac {
        Box::new(AdtsSource::new(reader)?)
    } else if opus::is_opus(&mut reader)? {
        // Ogg carries the titles itself.
        Box::new(OpusSource::new(
            reader,
            Box::new(move |title| set_title(&shared, title)),
        )?)
    } else {
        Box::new(Decoder::new(reader)?)
    };
    drop(guard);
    Ok((source, Some(runtime)))
}

/// Returns the first stream named in the playlist at `url`.
async fn follow(client: &Client, url: &str) -> Result<String, Box<dyn Error + Send + Sync>> {
    let mut response = client
        .get(url)
        .timeout(Duration::from_secs(10))
        .send()
        .await?
        .error_for_status()?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        body.extend_from_slice(&chunk);
        // Playlists are tiny, this would be something else.
        if body.len() > 64 * 1024 {
            return Err("the link does not lead to a playlist".into());
        }
    }
    playlist_file::parse(&playlist_file::decode(body))
        .into_iter()
        .map(|entry| entry.target)
        .find(|target| Track::is_url(target))
        .ok_or_else(|| "no stream in the playlist".into())
}

/// Applies `change` unless another track has been started meanwhile.
pub(super) fn update(shared: &Mutex<Shared>, generation: u64, change: impl FnOnce(&mut Shared)) {
    let mut shared = shared.lock().unwrap();
    if shared.generation == generation {
        change(&mut shared);
    }
}
