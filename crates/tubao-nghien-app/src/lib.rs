//! The window over [`tubao_nghien_core`].

mod actions;
mod agent;
mod borders;
mod canvas;
mod cell_paint;
mod chrome;
mod draft_view;
mod editing;
mod files;
mod grid;
mod ime;
pub mod keys;
mod open_urls;
mod paint;
mod recovery;
pub mod strings;
mod text;
mod window;

use std::path::PathBuf;

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, AppContext as _, Bounds, Entity, Pixels, Task, TitlebarOptions, WindowBounds, WindowOptions, px, size};
use gridcraft_core::region::Region;
use tubao_nghien_mcp::APP_NAME;

pub use files::{Question, Reply};
pub use open_urls::file_url_path;
pub use window::NghienWindow;

/// What the window starts with.
pub struct Config {
    pub file: Option<PathBuf>,
    pub data_dir: PathBuf,
    /// System dialogs. Off in tests, which answer the window's questions themselves.
    pub dialogs: bool,
    /// How numbers and dates are typed and shown until the person changes it.
    pub region: &'static Region,
}

/// Components, shortcuts and menus.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    // There is no dark grid yet, so the components stay light whatever the system says.
    Theme::change(ThemeMode::Light, None, cx);
    keys::bind(cx);
}

/// The window's options; `bounds` places it (tests put it off screen), else it is centred.
pub fn window_options(bounds: Option<Bounds<Pixels>>, cx: &mut App) -> WindowOptions {
    let bounds = bounds.unwrap_or_else(|| Bounds::centered(None, size(px(1400.), px(900.)), cx));
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        // Narrower, the toolbar would push "stop AI" out of the window.
        window_min_size: Some(size(px(1000.), px(480.))),
        titlebar: Some(TitlebarOptions { title: Some(APP_NAME.into()), ..Default::default() }),
        ..Default::default()
    }
}

pub fn open_window(options: WindowOptions, config: Config, cx: &mut App) -> Task<Option<(gpui_kit::AnyWindowHandle, Entity<NghienWindow>)>> {
    let opening = gpui_kit::open_window(options, cx, move |window, cx| cx.new(|cx| NghienWindow::new(config, window, cx)));
    cx.foreground_executor().spawn(async move { opening.await.map_err(|e| log::error!("window: {e}")).ok() })
}
