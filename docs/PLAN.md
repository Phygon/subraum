# Subraum: Plan

A modern Winamp for local files and web radio.

## Decided

- UI: GPUI (possibly GPUI Kit), pin the version
- Platform: Linux first, keep Windows possible
- Audio: rodio, symphonia; rusty_aac for AAC streams including HE-AAC,
  opus-pure for Ogg Opus,
  stream-download, icy-metadata
- Spectrum: rustfft; EQ: biquad; media keys: souvlaki
- Station directory: radio-browser.info; filter out HLS entries (`hls=1`) in v1
- Theme 1: "Modern Dark" (one accent colour) with a segmented spectrum
- Theme 2: "Console", in the LCARS style, with its own layout
- Themes 3 and 4: "Commander" and "Terminal", sharing a text mode layout
- Themes are TOML files (`themes/`); users add their own in
  `~/.config/subraum/themes/`

## v1

- Drop a folder and play it, no library management
- Web radio: station search, favourites, title display; one playlist shared
  with files
- Spectrum, fully keyboard controllable

## Later

- HLS, recording, Winamp skins

## Watch out

- SWR3 is available as MP3
  (`https://liveradio.swr.de/sw282p3/swr3/play.mp3`), follow redirects
- LCARS (Paramount): no logos or Trek names
