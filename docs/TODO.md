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
- [x] Windows build (CI; cross-compiling with cargo-xwin would need the .cso
  shaders from a Windows build)
- [ ] Single instance on Windows (named pipe; built, try the commands of the
  .exe on Windows)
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
- [ ] HLS radio (before recording): m3u8-rs for playlists, mpeg2ts for
  segments, ID3 titles; raw AAC/MP3 and TS first, no fMP4 or encryption
- [ ] Record web radio (Shift+R, button, "record [on|off]"): write the stream
  unchanged to ~/Music/Subraum/<station>/, one file per title; MP3 and AAC
  first, Ogg and Opus later
- [ ] Search within the playlist
- [ ] Gapless playback
- [ ] Theme list to pick from, instead of only stepping through
