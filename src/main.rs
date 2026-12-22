#![windows_subsystem = "windows"]

mod core;
mod platform;
mod providers;
mod ui;

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

fn main() {
    platform::init_thread();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some(tool @ ("--shot" | "--bench" | "--export-icon" | "--answers")) => {
            // Development tools talk to the terminal they were started from.
            unsafe {
                let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            }
            if let Err(e) = ui::shot::run(tool, &args[1..]) {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        Some(platform::update::TAKE_OVER) => {
            platform::update::wait_for(args.get(1).map_or("", String::as_str));
            ui::app::run(true);
        }
        first => ui::app::run(first == Some("--background")),
    }
}
