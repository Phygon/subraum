// Release builds on Windows must not open a console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ui;

use std::io::Write;
use std::process::ExitCode;

use gpui::{
    App, Bounds, KeyBinding, TitlebarOptions, WindowBounds, WindowOptions, actions, prelude::*, px,
    size,
};
use subraum::cli::{self, Invocation};
use subraum::ipc::{self, Answer, Command, Item, Server};
use subraum::session::{self, Session};
use subraum::store;

actions!(subraum, [Quit]);

fn main() -> ExitCode {
    #[cfg(windows)]
    attach_console();
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect();
    match cli::parse(&args) {
        Ok(Invocation::Help) => println!("{}", cli::USAGE),
        Ok(Invocation::Version) => println!("subraum {}", env!("CARGO_PKG_VERSION")),
        Ok(Invocation::Control(command)) => return forward(&command, false),
        Ok(Invocation::List { json }) => return forward(&Command::List, json),
        Ok(Invocation::Status { json, follow: true }) => return follow(json),
        Ok(Invocation::Status {
            json,
            follow: false,
        }) => {
            return forward(&Command::Status { follow: false }, json);
        }
        Ok(Invocation::Open { items, append }) => return open(items, append),
        Err(error) => {
            eprintln!("subraum: {error}\n\n{}", cli::USAGE);
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

/// A release build has no console of its own. Borrows that of the caller, so
/// that answers to commands can be read there.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // Fails without a parent console, then there is nobody to read anyway.
    // SAFETY: takes no pointers.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// Hands a command to the running instance and prints the answer.
fn forward(command: &Command, json: bool) -> ExitCode {
    match ipc::send(command) {
        Ok(Some(Ok(answer))) => {
            if let Some(answer) = answer {
                print(&answer, json);
            }
            return ExitCode::SUCCESS;
        }
        Ok(Some(Err(error))) => eprintln!("subraum: {error}"),
        Ok(None) => eprintln!("subraum: not running"),
        Err(error) => eprintln!("subraum: cannot reach the running instance: {error}"),
    }
    ExitCode::FAILURE
}

/// Prints a line for every change until the player quits.
fn follow(json: bool) -> ExitCode {
    let mut code = ExitCode::SUCCESS;
    let mut last = String::new();
    let running = ipc::follow(|reply| {
        let line = match reply {
            Ok(Some(Answer::Status(status))) if json => serde_json::to_string(&status).ok(),
            Ok(Some(Answer::Status(status))) => Some(status.line()),
            Ok(_) => None,
            Err(error) => {
                eprintln!("subraum: {error}");
                code = ExitCode::FAILURE;
                return false;
            }
        };
        match line {
            // Some changes are not part of the text.
            Some(line) if line != last => {
                last = line;
                // Stop quietly once nobody reads any more.
                writeln!(std::io::stdout(), "{last}").is_ok()
            }
            _ => true,
        }
    });
    match running {
        Ok(true) => code,
        Ok(false) => {
            eprintln!("subraum: not running");
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("subraum: cannot reach the running instance: {error}");
            ExitCode::FAILURE
        }
    }
}

fn print(answer: &Answer, json: bool) {
    match answer {
        _ if json => match serde_json::to_string(answer) {
            Ok(text) => println!("{text}"),
            Err(error) => eprintln!("subraum: {error}"),
        },
        Answer::Status(status) => println!("{status}"),
        Answer::List(tracks) => tracks.iter().for_each(|track| println!("{track}")),
    }
}

fn open(items: Vec<Item>, append: bool) -> ExitCode {
    if let Some(Item::Path(path)) = items
        .iter()
        .find(|item| matches!(item, Item::Path(path) if !path.exists()))
    {
        eprintln!("subraum: {}: no such file or folder", path.display());
        return ExitCode::FAILURE;
    }
    match ipc::claim() {
        Ok(Some(server)) => run(items, append, Some(server)),
        Ok(None) if items.is_empty() => return forward(&Command::Raise, false),
        Ok(None) => return forward(&Command::Open { items, append }, false),
        Err(error) => {
            eprintln!("subraum: cannot be controlled from the command line: {error}");
            run(items, append, None);
        }
    }
    ExitCode::SUCCESS
}

fn run(items: Vec<Item>, append: bool, server: Option<Server>) {
    let tracks = items.iter().flat_map(Item::tracks).collect();
    let startup = ui::Startup {
        tracks,
        append,
        server,
    };
    gpui_platform::application().run(move |cx: &mut App| {
        cx.bind_keys([KeyBinding::new("ctrl-q", Quit, None)]);
        ui::load_fonts(cx);
        ui::bind_keys(cx);
        cx.on_action(|_: &Quit, cx| cx.quit());
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let bounds = Bounds::centered(None, size(px(460.), px(520.)), cx);
        let frameless = store::path(session::FILE)
            .ok()
            .and_then(|path| store::load::<Session>(&path).ok().flatten())
            .is_some_and(|session| session.frameless);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Subraum".into()),
                // Removes the title bar on Windows.
                appears_transparent: frameless,
                ..Default::default()
            }),
            app_id: Some("subraum".into()),
            window_decorations: Some(ui::decorations(frameless)),
            ..Default::default()
        };
        let window = cx.open_window(options, |window, cx| {
            cx.new(|cx| ui::PlayerView::new(startup, window, cx))
        });
        cx.spawn(async move |cx| {
            if let Err(error) = window.await {
                eprintln!("Failed to open the window: {error:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
