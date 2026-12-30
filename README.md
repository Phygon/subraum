# Subraum

A small music player for local files and web radio, in the spirit of Winamp,
written in Rust with [GPUI](https://www.gpui.rs/).

| | Formats |
|---|---|
| **Audio** | MP3, AAC (M4A/MP4 and ADTS; HE-AAC in streams), FLAC, Ogg Vorbis, Opus, WAV |
| **Streams** | HTTP(S) web radio with song titles, including HLS with MP3 or AAC (not fMP4 or encrypted) |
| **Playlists** | read M3U, M3U8 and PLS (also as station links); write M3U/M3U8 |

![Eight of the themes](docs/screenshots/themes.png)

## Quick install

### Windows

Download the Windows zip from the
[releases](https://github.com/Phygon/subraum/releases) (x86_64), unpack it
anywhere and run `subraum.exe`. There is no installer, and the program is not
signed, so Windows may warn before the first start.

### Linux

A Linux archive from the
[releases](https://github.com/Phygon/subraum/releases) (x86_64, glibc 2.35 or
newer) needs no toolchain: unpack it and run `scripts/install.sh`.

From source, with a current stable Rust toolchain:

```sh
# Debian/Ubuntu build dependencies
sudo apt install build-essential cmake pkg-config libasound2-dev \
    libfontconfig-dev libfreetype-dev libwayland-dev libxkbcommon-x11-dev \
    libxcb1-dev libvulkan-dev

git clone https://github.com/Phygon/subraum.git
cd subraum
scripts/install.sh
```

This installs to `~/.local` (change with `PREFIX`), including a menu entry and
icons; `scripts/install.sh --uninstall` removes it and keeps your settings.
If [cargo-about](https://github.com/EmbarkStudios/cargo-about) is installed,
the licence texts of the dependencies are installed too. The first build takes
several minutes.

To try it without installing: `cargo run --release -- <file|folder|url>`.

Playing needs a Vulkan capable graphics driver.

## Features

- **Playlist** of files and streams, filled from the command line, by drag and
  drop or with *Open*. Shows artist and title from file tags, has a search,
  shuffle and repeat, and is restored at the next start together with the
  volume.
- **Web radio** with a station search on
  [radio-browser.info](https://www.radio-browser.info/), favourites, and
  reconnect after network loss.
- **Recording** of web radio (MP3, AAC, Opus, Vorbis, also from HLS) as it is received,
  one file per title in `~/Music/Subraum/<station>/`. Cuts follow the title
  information of the station and may be off by a few seconds. Stop, pause and
  changing the station end a recording.
- **Gapless** playback of files.
- **Spectrum** display and a **ten band equalizer** with presets.
- **Eleven themes:** Modern Dark, Light, Gruvbox, Nord, Console, Nemesis, and
  the text mode looks Commander, Terminal, Phosphor, Amber and Btop, to pick
  from a list.
- **Three sizes:** full window, mini player and a single line strip.
- **Without title bar** (`f`), if the desktop allows it: a slim bar of its own
  moves, minimizes and closes the window. On Windows the window reopens for that.
- **Media keys** and desktop media controls (MPRIS).
- **Command line control** of the running player.

The mini player and the strip:

<img src="docs/screenshots/mini.png" width="360" alt="Mini player">

<img src="docs/screenshots/strip.png" width="640" alt="Single line strip">

## Keys

Hovering over a button shows its key.

| Key | Action |
|---|---|
| Space, `s` | play/pause, stop |
| `n`/`p`, Left/Right | next, previous |
| Shift+Left/Right | seek |
| `+`, `-` | volume |
| Up, Down, Enter, Delete | select, play, remove |
| `z`, `r` | shuffle, repeat |
| Shift+`r` | record web radio |
| Ctrl+O, Ctrl+S | open files, save playlist |
| `/`, Ctrl+F | station search |
| `j`, Ctrl+`j` | search the playlist |
| Ctrl+D | add or remove favourite |
| `e` | equalizer; in it: arrows adjust, `0` zero, `o` on/off, `r` preset |
| `t`, Shift+`t` | next, previous theme |
| Ctrl+`t` | list of themes |
| `m` | next size |
| `f` | system title bar off/on |
| Ctrl+Q | quit |

## Command line

On Windows, PowerShell and cmd do not wait for the program, so answers may
appear after the next prompt; pipe them (`subraum status | Out-String`) to
avoid that. From WSL, pipe them too (`subraum.exe status | cat`).

```
subraum [FILE|FOLDER|URL]...   replace the playlist and play
subraum --add FILE|URL...      append to the playlist
subraum play|pause|play-pause|stop|next|prev
subraum volume N|+N|-N
subraum seek 1:30|+10|-10      jump within a file, in seconds
subraum list [--json]          show the playlist
subraum play N|remove N|clear  by the number in the list
subraum radio NAME             play a favourite station
subraum fav|unfav              remember or forget the current station
subraum record [on|off]        save web radio to files
subraum shuffle [on|off]
subraum repeat [off|all|one]
subraum status [--follow] [--json]
subraum save FILE.m3u8         write the playlist
subraum raise|quit
```

Only one instance runs per user; further calls are handed to it.
`status --follow` prints a line on every change, for status bars:

```sh
subraum status --follow --json | jq --unbuffered -r .title
```

## Settings and themes

Settings, favourites and the playlist are kept in `~/.config/subraum/`
(Windows: `%APPDATA%\subraum\`).

A theme is a TOML file: copy one from [`themes/`](themes/) to the `themes`
folder there, give it a new `name` and change the colours. Text mode themes
can also set `boxes`, `dots` and `gradient`, see
[`themes/btop.toml`](themes/btop.toml).

## Licence

[0BSD](LICENSE). The bundled fonts have their own licences, see
[`assets/fonts/`](assets/fonts/).
