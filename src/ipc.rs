//! Keeps the player to one instance, which further calls control through a
//! local socket. Each connection carries one command and its reply, as JSON
//! lines. Following the status keeps it open for one reply per change.
//!
//! Only implemented for Unix. Elsewhere every call starts its own player.

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};

use serde::{Deserialize, Serialize};

use crate::playlist::{self, Repeat, Track};
use crate::playlist_file;
use crate::status::{Listed, Status};

/// Something to open.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Item {
    /// A file or folder.
    Path(PathBuf),
    Url(String),
}

impl Item {
    pub fn tracks(&self) -> Vec<Track> {
        match self {
            Self::Path(path) if path.is_file() && playlist_file::is_playlist(path) => {
                playlist_file::load(path).unwrap_or_else(|error| {
                    eprintln!("{}: {error}", path.display());
                    Vec::new()
                })
            }
            Self::Path(path) => playlist::audio_files(path),
            Self::Url(url) => vec![Track::url(url)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Volume {
    Set(u8),
    Up(u8),
    Down(u8),
}

/// Where to jump to, in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Seek {
    To(u64),
    Forward(u64),
    Back(u64),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Command {
    Open {
        items: Vec<Item>,
        append: bool,
    },
    Play,
    Pause,
    PlayPause,
    Stop,
    Next,
    Previous,
    Volume(Volume),
    Status {
        /// Send the status again whenever it changes.
        follow: bool,
    },
    Seek(Seek),
    /// `None` toggles.
    Shuffle(Option<bool>),
    /// `None` goes to the next mode.
    Repeat(Option<Repeat>),
    List,
    /// The track with this number, counted from 1.
    PlayTrack(usize),
    /// Remove the track with this number.
    Remove(usize),
    Clear,
    /// Play the favourite station with this name.
    Radio(String),
    /// Remember the current station as a favourite.
    Favorite,
    /// Remove the current station from the favourites.
    Unfavorite,
    /// Write the playlist to this file.
    Save(PathBuf),
    Raise,
    Quit,
}

/// What a command asked about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Answer {
    Status(Status),
    List(Vec<Listed>),
}

/// The answer to `Status` and `List`, nothing for other commands, or why the
/// command failed.
pub type Reply = Result<Option<Answer>, String>;

/// A command waiting for its reply.
pub struct Request {
    pub command: Command,
    pub reply: Sender<Reply>,
}

#[cfg(unix)]
pub use unix::{Server, claim, follow, send};

#[cfg(unix)]
mod unix {
    use std::fs::{self, File, TryLockError};
    use std::io::{BufRead, BufReader, Read, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::Path;
    use std::sync::mpsc::channel;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::store;

    const SOCKET: &str = "subraum.sock";
    const LOCK: &str = "subraum.lock";
    const TIMEOUT: Duration = Duration::from_secs(5);
    /// Enough for thousands of paths.
    const MAX_REQUEST: u64 = 4 * 1024 * 1024;

    /// The listening side, held by the one running instance.
    pub struct Server {
        /// Locked for as long as this instance lives.
        _lock: File,
        socket: PathBuf,
        requests: Receiver<Request>,
    }

    impl Server {
        /// The commands received since the last call.
        pub fn requests(&self) -> Vec<Request> {
            self.requests.try_iter().collect()
        }
    }

    impl Drop for Server {
        fn drop(&mut self) {
            fs::remove_file(&self.socket).ok();
        }
    }

    fn directory() -> io::Result<PathBuf> {
        if let Some(dir) = dirs::runtime_dir() {
            return Ok(dir);
        }
        store::path("").map_err(|error| io::Error::other(error.to_string()))
    }

    /// Becomes the running instance, or returns `None` if there is one.
    pub fn claim() -> io::Result<Option<Server>> {
        claim_in(&directory()?)
    }

    fn claim_in(dir: &Path) -> io::Result<Option<Server>> {
        fs::create_dir_all(dir)?;
        let lock = File::create(dir.join(LOCK))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Ok(None),
            Err(TryLockError::Error(error)) => return Err(error),
        }
        // Holding the lock, a socket that is still there is a leftover.
        let socket = dir.join(SOCKET);
        match fs::remove_file(&socket) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let listener = UnixListener::bind(&socket)?;
        fs::set_permissions(&socket, fs::Permissions::from_mode(0o600))?;
        let (sender, requests) = channel();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let sender = sender.clone();
                thread::spawn(move || {
                    if let Err(error) = serve(stream, &sender) {
                        eprintln!("Failed to answer a command: {error}");
                    }
                });
            }
        });
        Ok(Some(Server {
            _lock: lock,
            socket,
            requests,
        }))
    }

    fn serve(mut stream: UnixStream, requests: &Sender<Request>) -> io::Result<()> {
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        let mut line = String::new();
        BufReader::new((&stream).take(MAX_REQUEST)).read_line(&mut line)?;
        let command: Command = match serde_json::from_str(&line) {
            Ok(command) => command,
            Err(error) => {
                return write(&mut stream, &Err(format!("unknown command: {error}")));
            }
        };
        let follow = command == Command::Status { follow: true };
        let (reply, answer) = channel();
        requests
            .send(Request { command, reply })
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        let first = answer
            .recv_timeout(TIMEOUT)
            .unwrap_or_else(|_| Err("the player did not answer".into()));
        write(&mut stream, &first)?;
        if follow {
            // Until the player quits or the listener is gone.
            for reply in answer {
                write(&mut stream, &reply)?;
            }
        }
        Ok(())
    }

    fn write(stream: &mut UnixStream, reply: &Reply) -> io::Result<()> {
        serde_json::to_writer(&mut *stream, reply)?;
        stream.write_all(b"\n")
    }

    /// Sends a command to the running instance, `None` if there is none.
    pub fn send(command: &Command) -> io::Result<Option<Reply>> {
        send_in(&directory()?, command)
    }

    fn send_in(dir: &Path, command: &Command) -> io::Result<Option<Reply>> {
        let Some(mut answers) = connect(dir, command)? else {
            return Ok(None);
        };
        let mut line = String::new();
        answers.read_line(&mut line)?;
        Ok(Some(serde_json::from_str(&line)?))
    }

    /// Passes on the status and every change of it, until `each` returns
    /// false or the player quits. Returns false if there is no player.
    pub fn follow(each: impl FnMut(Reply) -> bool) -> io::Result<bool> {
        follow_in(&directory()?, each)
    }

    fn follow_in(dir: &Path, mut each: impl FnMut(Reply) -> bool) -> io::Result<bool> {
        let Some(answers) = connect(dir, &Command::Status { follow: true })? else {
            return Ok(false);
        };
        // Nothing may happen for a long time.
        answers.get_ref().set_read_timeout(None)?;
        for line in answers.lines() {
            if !each(serde_json::from_str(&line?)?) {
                break;
            }
        }
        Ok(true)
    }

    /// Sends a command and returns where the replies arrive.
    fn connect(dir: &Path, command: &Command) -> io::Result<Option<BufReader<UnixStream>>> {
        let Ok(lock) = File::open(dir.join(LOCK)) else {
            return Ok(None);
        };
        if lock.try_lock_shared().is_ok() {
            return Ok(None);
        }
        // The instance may still be starting and not listening yet.
        let deadline = Instant::now() + TIMEOUT;
        let mut stream = loop {
            match UnixStream::connect(dir.join(SOCKET)) {
                Ok(stream) => break stream,
                Err(error) if Instant::now() > deadline => return Err(error),
                Err(_) => thread::sleep(Duration::from_millis(50)),
            }
        };
        stream.set_read_timeout(Some(TIMEOUT * 2))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        serde_json::to_writer(&mut stream, command)?;
        stream.write_all(b"\n")?;
        Ok(Some(BufReader::new(stream)))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn only_one_instance_and_it_answers() {
            let dir = std::env::temp_dir().join(format!("subraum-ipc-{}", std::process::id()));
            assert!(send_in(&dir, &Command::Next).unwrap().is_none());

            let server = claim_in(&dir).unwrap().unwrap();
            assert!(claim_in(&dir).unwrap().is_none());
            let client = {
                let dir = dir.clone();
                thread::spawn(move || send_in(&dir, &Command::Status { follow: false }).unwrap())
            };
            let request = loop {
                if let Some(request) = server.requests().pop() {
                    break request;
                }
                thread::sleep(Duration::from_millis(10));
            };
            assert_eq!(request.command, Command::Status { follow: false });
            request.reply.send(Ok(None)).unwrap();
            assert_eq!(client.join().unwrap(), Some(Ok(None)));

            let follower = {
                let dir = dir.clone();
                thread::spawn(move || {
                    let mut replies = Vec::new();
                    follow_in(&dir, |reply| {
                        replies.push(reply);
                        true
                    })
                    .unwrap();
                    replies
                })
            };
            let request = loop {
                if let Some(request) = server.requests().pop() {
                    break request;
                }
                thread::sleep(Duration::from_millis(10));
            };
            request.reply.send(Ok(None)).unwrap();
            request.reply.send(Err("gone".into())).unwrap();
            drop(request);
            assert_eq!(follower.join().unwrap(), [Ok(None), Err("gone".into())]);

            drop(server);
            assert!(send_in(&dir, &Command::Next).unwrap().is_none());
            assert!(claim_in(&dir).unwrap().is_some());
            fs::remove_dir_all(dir).unwrap();
        }
    }
}

#[cfg(not(unix))]
pub use other::{Server, claim, follow, send};

#[cfg(not(unix))]
mod other {
    use super::*;

    pub struct Server;

    impl Server {
        pub fn requests(&self) -> Vec<Request> {
            Vec::new()
        }
    }

    pub fn claim() -> io::Result<Option<Server>> {
        Ok(Some(Server))
    }

    pub fn send(_: &Command) -> io::Result<Option<Reply>> {
        Ok(None)
    }

    pub fn follow(_: impl FnMut(Reply) -> bool) -> io::Result<bool> {
        Ok(false)
    }
}
