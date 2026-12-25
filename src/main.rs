// `build.rs` sees to it for the small build.
#![cfg_attr(not(feature = "small"), windows_subsystem = "windows")]

mod core;
mod platform;
mod providers;
mod ui;

/// The build of `scripts/build.ps1` starts right here, without the start-up code of the C
/// runtime and the standard library, which nothing needs, and takes from Windows what
/// would otherwise be copied out of the C runtime.
#[cfg(feature = "small")]
mod small {
    use std::ffi::{c_int, c_void};

    #[link(name = "ntdll", kind = "raw-dylib")]
    #[allow(dead_code, reason = "called by what the compiler generates")]
    unsafe extern "C" {
        fn memcpy(to: *mut c_void, from: *const c_void, n: usize) -> *mut c_void;
        fn memmove(to: *mut c_void, from: *const c_void, n: usize) -> *mut c_void;
        fn memset(to: *mut c_void, v: c_int, n: usize) -> *mut c_void;
        fn memcmp(a: *const c_void, b: *const c_void, n: usize) -> c_int;
        fn __C_specific_handler();
    }

    unsafe extern "C" {
        fn _crt_atexit(f: extern "C" fn()) -> c_int;
    }

    /// The standard library wants it, and only the start-up code has it.
    #[unsafe(no_mangle)]
    extern "C" fn atexit(f: extern "C" fn()) -> c_int {
        unsafe { _crt_atexit(f) }
    }

    #[unsafe(no_mangle)]
    extern "system" fn start() -> u32 {
        super::main();
        super::platform::exit(0)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == platform::http::GET) {
        platform::exit(!platform::http::serve(&args[1..]) as u32);
    }
    platform::survive_crashes();
    platform::init_thread();
    match args.first().map(String::as_str) {
        #[cfg(feature = "tools")]
        Some(tool @ ("--shot" | "--bench" | "--export-icon" | "--answers")) => {
            // Development tools talk to the terminal they were started from.
            use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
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
