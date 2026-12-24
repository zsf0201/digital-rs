//! Digital-RS desktop binary.
//!
//! `CLI ...` is dispatched before GPUI initialisation (CLI-06). Any other
//! invocation opens the M1 schematic editor shell.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;

use std::path::PathBuf;

use digital_rs::text_input::bind_text_input_keys;
use gpui::{
    App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use gpui_platform::application;

#[cfg(windows)]
fn system_dpi_scale() -> f32 {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetDpiForSystem() -> u32;
    }
    let dpi = unsafe { GetDpiForSystem() };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

#[cfg(not(windows))]
fn system_dpi_scale() -> f32 {
    1.0
}

fn parse_gui_args(args: &[String]) -> (Option<PathBuf>, Vec<PathBuf>) {
    let mut initial_path = None;
    let mut extra_libs = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if arg == "--lib" {
            if let Some(dir) = args.get(i + 1) {
                extra_libs.push(PathBuf::from(dir));
                i += 2;
                continue;
            }
        } else if !arg.starts_with('-') && initial_path.is_none() {
            initial_path = Some(PathBuf::from(arg));
        }
        i += 1;
    }
    (initial_path, extra_libs)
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

    let (initial_path, extra_lib_dirs) = parse_gui_args(&cli_args);

    application().run(|cx: &mut App| {
        bind_text_input_keys(cx);

        let scale = system_dpi_scale();
        let mut window_size = size(px(1440.), px(900.));
        let mut origin = None;
        if let Some(display) = cx.primary_display() {
            // GPUI 0.3 reports Windows display bounds in physical pixels while
            // window geometry is logical; convert with the system DPI scale.
            let visible = display.visible_bounds();
            let avail_w = visible.size.width.as_f32() / scale;
            let avail_h = visible.size.height.as_f32() / scale;
            let max_w = (avail_w - 32.0).max(1080.0);
            let max_h = (avail_h - 32.0).max(680.0);
            window_size = size(
                px(window_size.width.as_f32().min(max_w)),
                px(window_size.height.as_f32().min(max_h)),
            );
            origin = Some(point(
                px(((avail_w - window_size.width.as_f32()) * 0.5).max(0.0)),
                px(((avail_h - window_size.height.as_f32()) * 0.5).max(0.0)),
            ));
        }
        let bounds = match origin {
            Some(origin) => Bounds {
                origin,
                size: window_size,
            },
            None => Bounds::centered(None, window_size, cx),
        };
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
            |window, cx| cx.new(|cx| app::Shell::new(initial_path, extra_lib_dirs, window, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
