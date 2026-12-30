//! Command line arguments.

use crate::ipc::{Command, Item, Seek, Volume};
use crate::playlist::{Repeat, Track};

pub const USAGE: &str = "\
Usage:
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
                                 --follow prints every change
  subraum save FILE.m3u8         write the playlist
  subraum raise|quit

Only one instance runs. Further calls are handed to it. To open a file
or folder that is named like a command, write ./NAME.";

#[derive(Debug, PartialEq)]
pub enum Invocation {
    Help,
    Version,
    /// Show the playlist of the running instance.
    List {
        json: bool,
    },
    /// Ask the running instance what it is playing.
    Status {
        json: bool,
        follow: bool,
    },
    /// Tell the running instance to do something.
    Control(Command),
    /// Start the player, or give these to the running one.
    Open {
        items: Vec<Item>,
        append: bool,
    },
}

pub fn parse(args: &[String]) -> Result<Invocation, String> {
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let control = |command| Ok(Invocation::Control(command));
    match words.as_slice() {
        ["-h" | "--help"] => Ok(Invocation::Help),
        ["-V" | "--version"] => Ok(Invocation::Version),
        ["play"] => control(Command::Play),
        ["pause"] => control(Command::Pause),
        ["play-pause"] => control(Command::PlayPause),
        ["stop"] => control(Command::Stop),
        ["next"] => control(Command::Next),
        ["prev" | "previous"] => control(Command::Previous),
        ["status", options @ ..] if options.iter().all(|&o| o == "--json" || o == "--follow") => {
            Ok(Invocation::Status {
                json: options.contains(&"--json"),
                follow: options.contains(&"--follow"),
            })
        }
        ["list"] => Ok(Invocation::List { json: false }),
        ["list", "--json"] => Ok(Invocation::List { json: true }),
        ["play", number] if is_number(number) => control(Command::PlayTrack(track(number)?)),
        ["remove", number] => control(Command::Remove(track(number)?)),
        ["clear"] => control(Command::Clear),
        ["radio", name @ ..] if !name.is_empty() => control(Command::Radio(name.join(" "))),
        ["seek", position] => control(Command::Seek(seek(position)?)),
        ["record"] => control(Command::Record(None)),
        ["record", "on"] => control(Command::Record(Some(true))),
        ["record", "off"] => control(Command::Record(Some(false))),
        ["shuffle"] => control(Command::Shuffle(None)),
        ["shuffle", "on"] => control(Command::Shuffle(Some(true))),
        ["shuffle", "off"] => control(Command::Shuffle(Some(false))),
        ["repeat"] => control(Command::Repeat(None)),
        ["repeat", "off"] => control(Command::Repeat(Some(Repeat::Off))),
        ["repeat", "all"] => control(Command::Repeat(Some(Repeat::All))),
        ["repeat", "one"] => control(Command::Repeat(Some(Repeat::One))),
        ["fav"] => control(Command::Favorite),
        ["unfav"] => control(Command::Unfavorite),
        ["raise"] => control(Command::Raise),
        ["quit"] => control(Command::Quit),
        ["save", file] => control(Command::Save(
            std::path::absolute(file).map_err(|error| format!("{file}: {error}"))?,
        )),
        ["volume", value] => control(Command::Volume(volume(value)?)),
        ["--add", items @ ..] if !items.is_empty() => open(items, true),
        items => open(items, false),
    }
}

fn is_number(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

fn track(value: &str) -> Result<usize, String> {
    value
        .parse()
        .ok()
        .filter(|&n| n > 0)
        .ok_or_else(|| format!("not a track number: {value}"))
}

/// Seconds or minutes and seconds, relative with a sign.
fn seek(value: &str) -> Result<Seek, String> {
    let time = |text: &str| {
        let (minutes, seconds) = text.split_once(':').unwrap_or(("0", text));
        let part = |text: &str| is_number(text).then(|| text.parse::<u32>().ok()).flatten();
        part(minutes)
            .zip(part(seconds))
            .map(|(m, s)| u64::from(m) * 60 + u64::from(s))
            .ok_or_else(|| format!("not a time: {value}"))
    };
    Ok(if let Some(step) = value.strip_prefix('+') {
        Seek::Forward(time(step)?)
    } else if let Some(step) = value.strip_prefix('-') {
        Seek::Back(time(step)?)
    } else {
        Seek::To(time(value)?)
    })
}

fn volume(value: &str) -> Result<Volume, String> {
    let number = |text: &str| {
        text.parse::<u8>()
            .ok()
            .filter(|&n| n <= 100)
            .ok_or_else(|| format!("volume must be between 0 and 100, not {value}"))
    };
    Ok(if let Some(step) = value.strip_prefix('+') {
        Volume::Up(number(step)?)
    } else if let Some(step) = value.strip_prefix('-') {
        Volume::Down(number(step)?)
    } else {
        Volume::Set(number(value)?)
    })
}

/// Paths are made absolute, the running instance has its own directory.
fn open(args: &[&str], append: bool) -> Result<Invocation, String> {
    let items = args
        .iter()
        .map(|&arg| {
            if Track::is_url(arg) {
                Ok(Item::Url(arg.to_owned()))
            } else if arg.starts_with('-') {
                Err(format!("unknown option: {arg}"))
            } else {
                std::path::absolute(arg)
                    .map(Item::Path)
                    .map_err(|error| format!("{arg}: {error}"))
            }
        })
        .collect::<Result<_, _>>()?;
    Ok(Invocation::Open { items, append })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Invocation, String> {
        let args: Vec<_> = line.split_whitespace().map(str::to_owned).collect();
        parse(&args)
    }

    #[test]
    fn reads_commands() {
        assert_eq!(
            parsed("play-pause"),
            Ok(Invocation::Control(Command::PlayPause))
        );
        assert_eq!(
            parsed("volume +5"),
            Ok(Invocation::Control(Command::Volume(Volume::Up(5))))
        );
        assert_eq!(
            parsed("volume 40"),
            Ok(Invocation::Control(Command::Volume(Volume::Set(40))))
        );
        let status = |json, follow| Ok(Invocation::Status { json, follow });
        assert_eq!(parsed("status"), status(false, false));
        assert_eq!(parsed("status --json"), status(true, false));
        assert_eq!(parsed("status --follow --json"), status(true, true));
        let control = |command| Ok(Invocation::Control(command));
        assert_eq!(parsed("seek 1:30"), control(Command::Seek(Seek::To(90))));
        assert_eq!(parsed("seek -10"), control(Command::Seek(Seek::Back(10))));
        assert_eq!(parsed("play 3"), control(Command::PlayTrack(3)));
        assert_eq!(
            parsed("radio nightwave plaza"),
            control(Command::Radio("nightwave plaza".into()))
        );
        assert!(parsed("seek 1:x").is_err());
        assert!(parsed("remove 0").is_err());
        assert!(parsed("volume 101").is_err());
        assert!(parsed("--frobnicate").is_err());
    }

    #[test]
    fn reads_things_to_open() {
        let here = std::env::current_dir().unwrap();
        assert_eq!(
            parsed("--add ./next http://a"),
            Ok(Invocation::Open {
                items: vec![Item::Path(here.join("next")), Item::Url("http://a".into())],
                append: true,
            })
        );
        assert_eq!(
            parsed(""),
            Ok(Invocation::Open {
                items: Vec::new(),
                append: false,
            })
        );
    }
}
