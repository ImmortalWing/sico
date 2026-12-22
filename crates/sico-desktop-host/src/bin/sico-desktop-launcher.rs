#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]

use std::ffi::OsString;

fn main() {
    let mut args = std::env::args_os();
    let _program = args.next();
    let first = args.next();
    let package_path = match first.as_deref().and_then(std::ffi::OsStr::to_str) {
        Some("open") => args.next(),
        _ => first,
    };
    let Some(package_path) = package_path else {
        let message = "Usage: double-click a .sapp package or pass a single .sapp path.";
        sico_desktop_host::show_native_error_dialog(message);
        std::process::exit(sico_desktop_host::EXIT_ERROR);
    };

    let invoke: Vec<OsString> = vec![
        OsString::from("sico-desktop-host"),
        OsString::from("open"),
        package_path,
    ];
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let code = sico_desktop_host::run(invoke, &mut stdout, &mut stderr);
    if code != sico_desktop_host::EXIT_SUCCESS {
        let message = String::from_utf8_lossy(&stderr).trim().to_owned();
        let display = if message.is_empty() {
            format!("Failed to open .sapp package (exit code {code}).")
        } else {
            message
        };
        sico_desktop_host::show_native_error_dialog(&display);
    }
    std::process::exit(code);
}
