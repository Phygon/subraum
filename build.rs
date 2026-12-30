//! Gives the Windows executable its icon.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/windows/subraum.ico");
    if std::env::var_os("CARGO_CFG_TARGET_OS").is_some_and(|os| os == "windows") {
        // The resource id is 1, where GPUI looks for the window icon.
        winresource::WindowsResource::new()
            .set_icon("assets/windows/subraum.ico")
            .compile()
            .expect("the resource compiler of the Windows SDK runs");
    }
}
