//! Digital-RS desktop binary.
//!
//! `CLI ...` is dispatched before GPUI initialisation (CLI-06). Any other
//! invocation opens the M1 schematic editor shell.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;

use std::borrow::Cow;
use std::path::PathBuf;

use digital_rs::logging;
use digital_rs::startup::{StartupTarget, parse_startup_args};
use digital_rs::text_input::bind_text_input_keys;
use gpui::{App, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;

fn parse_gui_args(args: &[String]) -> (Option<PathBuf>, Vec<PathBuf>, bool) {
    let parsed = parse_startup_args(args);
    let path = match parsed.target {
        StartupTarget::Circuit(p) | StartupTarget::Fsm(p) | StartupTarget::TruthTable(p) => Some(p),
        StartupTarget::Empty => None,
    };
    (path, parsed.extra_lib_dirs, parsed.experimental)
}

#[cfg(all(windows, not(debug_assertions)))]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(all(windows, not(debug_assertions))))]
fn attach_parent_console() {}

/// Registers the bundled Inter + Noto Sans SC faces (SIL OFL 1.1) so the UI
/// renders with an Apple-like typeface on every Windows machine.
fn load_bundled_fonts(cx: &mut App) {
    let fonts: Vec<Cow<'static, [u8]>> = vec![
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Medium.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/Inter-Bold.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/NotoSansSC-Regular.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/NotoSansSC-Medium.ttf")),
        Cow::Borrowed(include_bytes!("../assets/fonts/NotoSansSC-Bold.ttf")),
    ];
    if let Err(err) = cx.text_system().add_fonts(fonts) {
        eprintln!("failed to load bundled fonts: {err}");
    }
}

fn main() {
    // Headless CLI path: never initialise GPUI / window / GPU (CLI-06).
    let cli_args: Vec<String> = std::env::args().skip(1).collect();
    if cli_args.first().is_some_and(|s| s == "CLI") {
        attach_parent_console();
        let (code, text) = digital_cli::run_cli(&cli_args[1..]);
        print!("{text}");
        use std::io::Write;
        let _ = std::io::stdout().flush();
        std::process::exit(code);
    }

    logging::install_panic_hook();
    let (initial_path, extra_lib_dirs, experimental) = parse_gui_args(&cli_args);

    application().run(move |cx: &mut App| {
        load_bundled_fonts(cx);
        bind_text_input_keys(cx);

        let cfg = digital_ui::config::load();
        let bounds = app::restored_window_bounds(cx, cfg.window_bounds);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Digital-RS".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(px(1080.), px(680.))),
                ..Default::default()
            },
            move |window, cx| {
                cx.new(move |cx| {
                    app::Shell::new(initial_path, extra_lib_dirs, experimental, window, cx)
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
