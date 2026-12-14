#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod codec;
mod modbus;
mod model;
mod serial;
mod storage;
mod terminal;
mod text_input;

use gpui::{
    App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size,
};
#[cfg(target_os = "macos")]
use gpui::{KeyBinding, Menu, MenuItem, actions};

#[cfg(target_os = "macos")]
actions!(serial_debug, [Quit]);

fn main() {
    Application::new().run(|cx: &mut App| {
        text_input::bind_keys(cx);
        #[cfg(target_os = "macos")]
        {
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.bind_keys([KeyBinding::new("cmd-q", Quit, None)]);
            cx.set_menus(vec![Menu {
                name: "串口调试助手".into(),
                items: vec![MenuItem::action("退出串口调试助手", Quit)],
            }]);
        }
        let bounds = Bounds::centered(None, size(px(1100.), px(720.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(concat!("串口调试助手 v", env!("CARGO_PKG_VERSION")).into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| cx.new(app::SerialTabs::new),
        )
        .unwrap();
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
