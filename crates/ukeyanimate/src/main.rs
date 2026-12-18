#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod about;
mod align;
mod app;
mod document;
mod en;
mod i18n;
mod icons;
mod jobs;
mod panels;
mod preview;
mod settings;
#[cfg(target_os = "linux")]
mod tablet;
#[cfg(not(target_os = "linux"))]
#[path = "tablet_stub.rs"]
mod tablet;
mod tabs;
mod textures;
mod theme;
mod util;
mod widgets;

pub const APP_ID: &str = "io.github.ugeenalex.ukeyanimate";

/// Под Wayland окно открывается через XWayland, если включено в настройках: winit 0.30 не понимает
/// протокол планшетов Wayland (`zwp_tablet_v2`), и перо в окне не работает совсем — даже рамку
/// окна (её под GNOME рисует сам winit) не перетащить. Под XWayland перо приходит обычным
/// указателем, а рамку рисует композитор. `UKEYANIMATE_BACKEND=wayland|x11` перекрывает настройку.
#[cfg(target_os = "linux")]
fn window_backend(prefer_x11: bool) -> Option<eframe::EventLoopBuilderHook> {
    use winit::platform::wayland::EventLoopBuilderExtWayland as _;
    use winit::platform::x11::EventLoopBuilderExtX11 as _;
    let has_x11 = std::env::var_os("DISPLAY").is_some();
    let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    match std::env::var("UKEYANIMATE_BACKEND").ok().as_deref() {
        Some("wayland") => Some(Box::new(|b| {
            b.with_wayland();
        })),
        Some("x11") => Some(Box::new(|b| {
            b.with_x11();
        })),
        _ if prefer_x11 && has_x11 && has_wayland => Some(Box::new(|b| {
            b.with_x11();
        })),
        _ => None,
    }
}

#[cfg(not(target_os = "linux"))]
fn window_backend(_prefer_x11: bool) -> Option<eframe::EventLoopBuilderHook> {
    None
}

/// Рендер wgpu: Vulkan, а без него — OpenGL (оба бэкенда включены по умолчанию; вручную —
/// `WGPU_BACKEND=vulkan|gl`). Видеокарта — встроенная: 2D-редактору её хватает, а дискретная
/// (особенно NVIDIA под Wayland) чаще капризничает и тратит батарею; `WGPU_POWER_PREF=high` — дискретная.
/// Вывод с vsync (воспроизведение анимации перерисовывает каждый кадр), но с одним кадром
/// в очереди вместо двух — меньше отставание от мыши и пера.
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
    // дескриптор дисплея eframe подставит сам
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.power_preference = eframe::wgpu::PowerPreference::from_env().unwrap_or(eframe::wgpu::PowerPreference::LowPower);
    WgpuConfiguration { surface: eframe::egui_wgpu::SurfaceConfig::LOW_LATENCY, wgpu_setup: WgpuSetup::CreateNew(setup), ..Default::default() }
}

fn main() -> eframe::Result {
    // бэкенд окна выбирается до его создания, поэтому настройки читаются здесь
    let tablet_x11 = settings::Settings::load().tablet_x11;
    let options = eframe::NativeOptions {
        event_loop_builder: window_backend(tablet_x11),
        viewport: egui::ViewportBuilder::default()
            .with_title("UKeyAnimate")
            .with_app_id(APP_ID)
            .with_inner_size([1400.0, 860.0])
            .with_min_inner_size([900.0, 560.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/app-icon-256.png")).unwrap_or_default()),
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    // все файлы из командной строки открываются во вкладках
    let open: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(std::path::PathBuf::from).collect();
    eframe::run_native("UKeyAnimate", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, open)))))
}
