//! The player window.

mod equalizer;
mod find;
mod frame;
mod layouts;
mod media;
mod remote;
mod search;
mod spectrum;
mod text_input;
mod theme;
mod tooltip;
mod view;

pub use frame::window_options;

pub use view::{PlayerView, Startup, bind_keys};

/// Registers the fonts that themes can use.
pub fn load_fonts(cx: &gpui::App) {
    let fonts: [&[u8]; 3] = [
        include_bytes!("../../assets/fonts/Antonio.ttf"),
        include_bytes!("../../assets/fonts/DejaVuSansMono.ttf"),
        include_bytes!("../../assets/fonts/DejaVuSansMono-Bold.ttf"),
    ];
    if let Err(error) = cx.text_system().add_fonts(fonts.map(Into::into).into()) {
        eprintln!("Failed to load fonts: {error:#}");
    }
}
