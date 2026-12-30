# Instructions for AI agents

Subraum: music player for local files and web radio (Rust, GPUI). Plan and open
tasks: `docs/PLAN.md`, `docs/TODO.md`.

## Conventions

- Source code, comments, GUI text and docs: English.
- Commit messages: English, standard git style (imperative subject of about 50
  characters, blank line, body wrapped at 72 explaining what and why).
- Plans and TODOs go into `docs/`.

## Commands

`cargo run [-- <url|file|folder>...]` · `cargo test` · `cargo fmt` ·
`cargo clippy --all-targets -- -D warnings`

Only one instance runs (`src/ipc.rs`); `subraum --help` lists the commands
that control it. To test without touching the running player, set
`XDG_RUNTIME_DIR` and `XDG_CONFIG_HOME` to temporary directories.

`scripts/install.sh [--uninstall]` installs a release build to `~/.local`
(override with `PREFIX`).

Only `src/ui/` and `src/main.rs` may depend on GPUI.
