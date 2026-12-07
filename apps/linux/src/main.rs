//! Hirari—ひらり Linux Browser Entry Point (Pure Rust + GTK4 + WebKitGTK 6.0).

#[cfg(target_os = "linux")]
mod browser;
#[allow(dead_code)]
mod engine;
#[allow(dead_code)]
mod ipc;
#[allow(dead_code)]
mod settings;

#[cfg(target_os = "linux")]
fn main() {
    browser::run_gtk_app();
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("hirari-linux requires Linux with GTK4 and WebKitGTK 6.0.");
}
