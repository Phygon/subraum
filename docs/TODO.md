# TODO

- [x] Prototype: window, stream URL, running spectrum
- [x] Playback controls (play, pause, stop, volume) with keyboard shortcuts
- [x] Local files: drop a folder, playlist
- [x] Reconnect after network loss
- [x] Station search and favourites
- [x] Theme file (colours) and swappable layout
- [x] Choose a licence
- [x] Media keys (souvlaki)
- [x] Better text input in the search (cursor, paste, IME)
- [x] Mini and strip modes
- [x] HE-AAC support for streams
- [x] Opus support
- [x] Equalizer
- [x] Text mode themes "Commander" and "Terminal"
- [x] Single instance and command line control
- [ ] Desktop entry so that Subraum appears in the application menu (built, run
  scripts/install.sh and check menu, icon and opening files)
- [ ] Windows build (builds and passes the tests in CI, never started on
  Windows. Cross-compiling with cargo-xwin needs the .cso shaders from there)
- [ ] Single instance on Windows (named pipe), only Unix so far
- [x] Playlist files: open .m3u, .m3u8 and .pls (command line, drop, "Open
  with", --add)
- [x] Station links: play the stream inside a .pls or .m3u URL
- [x] Save the playlist: "subraum save list.m3u8", Ctrl+S, button in the
  window
- [x] Terminal layout: add "^S Save", "z Shuffle" and "r Repeat" to the key
  bar
- [x] More commands: "seek 1:30|+10|-10", "list [--json]", "play 5",
  "radio <name>" (favourite), "clear", "remove 3"
- [x] Shuffle and repeat (Z, R), in the window and on the command line
- [x] "fav": remember the current station as a favourite
- [x] "status --follow": keeps the connection open and prints every change
- [x] Ship dependency licence texts with binaries (cargo about, see
  scripts/licenses.sh)
- [x] Seek bar for files
- [x] Show artist and title from file tags
- [x] Remember playlist and volume
