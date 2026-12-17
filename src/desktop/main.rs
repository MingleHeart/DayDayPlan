#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
mod history;
#[cfg(windows)]
mod model;
#[cfg(windows)]
mod quick;
#[cfg(windows)]
mod style;
#[cfg(windows)]
mod titlebar;
#[cfg(windows)]
mod tray;
#[cfg(windows)]
mod view;
#[cfg(windows)]
mod windows;

#[cfg(not(windows))]
fn main() {
    eprintln!("Dayplan 的桌面应用当前支持 Windows。");
}

#[cfg(windows)]
use {
    dayplan::store::{Store, database_path},
    gpui_kit::{
        component::{Root, Theme, ThemeMode},
        *,
    },
    model::Model,
    quick::QuickView,
    std::time::Duration,
    view::MainView,
};

#[cfg(windows)]
struct Desktop {
    data: Entity<Model>,
    main: WindowHandle<Root>,
    quick: Option<WindowHandle<Root>>,
}

#[cfg(windows)]
impl Global for Desktop {}

#[cfg(windows)]
fn window_options(
    title: &str,
    dimensions: Size<Pixels>,
    minimum: Size<Pixels>,
    visible: bool,
    cx: &App,
) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None, dimensions, cx,
        ))),
        titlebar: Some(TitlebarOptions {
            title: Some(title.into()),
            ..component::TitleBar::title_bar_options()
        }),
        window_min_size: Some(minimum),
        focus: visible,
        show: visible,
        ..component::TitleBar::window_options()
    }
}

#[cfg(windows)]
fn show_main(cx: &mut App) {
    let main = cx.global::<Desktop>().main;
    let _ = main.update(cx, |_, window, _| windows::show(window));
}

#[cfg(windows)]
fn show_quick(cx: &mut App) {
    if let Some(quick) = cx.global::<Desktop>().quick
        && quick
            .update(cx, |_, window, _| windows::show(window))
            .is_ok()
    {
        return;
    }
    let data = cx.global::<Desktop>().data.clone();
    let dimensions = size(px(410.), px(426.));
    let mut options = window_options(
        "快捷计划 · 日程簿",
        dimensions,
        size(px(320.), px(260.)),
        true,
        cx,
    );
    if let Some(display) = cx.primary_display() {
        let area = display.visible_bounds();
        let origin = point(
            area.origin.x + (area.size.width - dimensions.width - px(20.)).max(px(0.)),
            area.origin.y + px(20.),
        );
        options.display_id = Some(display.id());
        options.window_bounds = Some(WindowBounds::Windowed(Bounds::new(origin, dimensions)));
    }
    match cx.open_window(options, |window, cx| {
        windows::pin(window);
        let view = cx.new(|cx| QuickView::new(data, window, cx));
        cx.new(|cx| Root::new(view, window, cx))
    }) {
        Ok(handle) => cx.global_mut::<Desktop>().quick = Some(handle),
        Err(error) => windows::show_error(&format!("无法打开快捷窗口：{error:#}")),
    }
}

#[cfg(windows)]
fn main() {
    let start_in_background = std::env::args_os().any(|arg| arg == "--background");
    if windows::activate_existing(!start_in_background) {
        return;
    }
    let model = match database_path()
        .and_then(|path| Store::open(&path))
        .and_then(Model::new)
    {
        Ok(model) => model,
        Err(error) => {
            windows::show_error(&format!("无法打开计划数据库：{error:#}"));
            return;
        }
    };

    let application = gpui_kit::application().with_assets(gpui_kit::assets::Assets);
    let (_shell, events, tray_available, can_run_in_background, shell_warning) =
        match tray::NativeShell::start() {
            Ok((shell, events, status)) => {
                let mut warnings = Vec::new();
                if !status.tray_available {
                    warnings.push("启动时 Windows 通知区域图标注册失败".to_owned());
                }
                let hotkey_available = status.hotkey_error.is_none();
                if let Some(error) = status.hotkey_error {
                    warnings.push(format!("快捷键 {} 注册失败：{error}", windows::HOTKEY));
                }
                let warning = (!warnings.is_empty()).then(|| warnings.join("\n"));
                (
                    Some(shell),
                    Some(events),
                    status.tray_available,
                    status.tray_available || hotkey_available,
                    warning,
                )
            }
            Err(error) => (
                None,
                None,
                false,
                false,
                Some(format!("托盘和全局快捷键初始化失败：{error}")),
            ),
        };

    application.run(move |cx| {
        gpui_kit::init(cx);
        component::set_locale("zh-CN");
        Theme::change(ThemeMode::Light, None, cx);
        if can_run_in_background {
            cx.set_quit_mode(QuitMode::Explicit);
        }
        let background = can_run_in_background && start_in_background;
        let data = cx.new(|_| model);
        let main_data = data.clone();
        let options = window_options(
            windows::WINDOW_TITLE,
            size(px(1080.), px(720.)),
            size(px(885.), px(520.)),
            !background,
            cx,
        );
        let main = match cx.open_window(options, |window, cx| {
            if can_run_in_background {
                window.on_window_should_close(cx, |window, _| {
                    windows::hide(window);
                    false
                });
            }
            let view =
                cx.new(|cx| MainView::new(main_data, tray_available, shell_warning, window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        }) {
            Ok(main) => main,
            Err(error) => {
                windows::show_error(&format!("无法打开主窗口：{error:#}"));
                cx.quit();
                return;
            }
        };
        cx.set_global(Desktop {
            data: data.clone(),
            main,
            quick: None,
        });

        if let Some(events) = events {
            cx.spawn(async move |cx| {
                while let Ok(event) = events.recv().await {
                    match event {
                        tray::Event::ShowMain => cx.update(show_main),
                        tray::Event::ShowQuick => cx.update(show_quick),
                        tray::Event::Quit => {
                            cx.update(|cx| cx.quit());
                            break;
                        }
                    }
                }
            })
            .detach();
        }
        let timer = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            loop {
                timer.timer(Duration::from_millis(750)).await;
                cx.update(|cx| data.update(cx, |model, cx| model.poll(cx)));
            }
        })
        .detach();
    });
}
