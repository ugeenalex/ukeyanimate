//! Перо графического планшета (Linux, X11/XWayland).
//!
//! winit 0.30 не понимает протокол планшетов Wayland (`zwp_tablet_v2`), поэтому под Wayland
//! окно открывается через XWayland (см. `main.rs`): там перо приходит обычным указателем.
//! Но композитор рисует курсор пера со сдвигом от точки ввода, и во вьюпорте он врёт.
//! Здесь отдельное соединение с X-сервером слушает события XInput2 окна программы и запоминает,
//! пришло ли последнее движение от устройства с осью давления, то есть от пера. Тогда вьюпорт
//! прячет системный курсор и рисует свой ровно в точке ввода.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, ConnectionExt as _, DeviceClassData};
use x11rb::protocol::xproto::{self, ConnectionExt as _};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

/// `XIAllDevices`: события ведомых устройств — у них есть оси пера.
const ALL_DEVICES: xinput::DeviceId = 0;

/// Признак «сейчас ведёт перо». Без X11 всегда `false`.
#[derive(Clone, Debug, Default)]
pub struct Tablet {
    pen: Option<Arc<AtomicBool>>,
}

impl Tablet {
    /// Слушать ввод X11-окна программы. Окно не X11 (чистый Wayland) — пустышка.
    pub fn start(cc: &eframe::CreationContext<'_>) -> Self {
        use raw_window_handle::{HasWindowHandle as _, RawWindowHandle};
        let window = match cc.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Xlib(h)) => u32::try_from(h.window).ok(),
            Ok(RawWindowHandle::Xcb(h)) => Some(h.window.get()),
            _ => None,
        };
        let Some(window) = window else { return Self::default() };
        let pen = Arc::new(AtomicBool::new(false));
        let shared = Arc::clone(&pen);
        let spawned = std::thread::Builder::new().name("tablet".into()).spawn(move || {
            if let Err(err) = listen(window, &shared) {
                eprintln!("tablet pen detection unavailable: {err}"); // лог в терминал, не интерфейс
            }
        });
        Self { pen: spawned.ok().map(|_| pen) }
    }

    /// Последнее движение указателя пришло от пера.
    pub fn pen_active(&self) -> bool {
        self.pen.as_ref().is_some_and(|p| p.load(Ordering::Relaxed))
    }
}

type ListenError = Box<dyn std::error::Error + Send + Sync>;

fn listen(window: xproto::Window, pen: &AtomicBool) -> Result<(), ListenError> {
    let (conn, screen) = RustConnection::connect(None)?;
    if conn.xinput_xi_query_version(2, 2)?.reply()?.major_version < 2 {
        return Err("no XInput2".into());
    }
    let root = conn.setup().roots.get(screen).map(|s| s.root).ok_or("no root window")?;
    let pressure_atom = conn.intern_atom(false, b"Abs Pressure")?.reply()?.atom;
    // у каждого клиента своя подписка на события окна: winit своих событий не теряет
    conn.xinput_xi_select_events(window, &[xinput::EventMask { deviceid: ALL_DEVICES, mask: vec![xinput::XIEventMask::MOTION] }])?;
    conn.xinput_xi_select_events(root, &[xinput::EventMask { deviceid: ALL_DEVICES, mask: vec![xinput::XIEventMask::HIERARCHY] }])?;
    conn.flush()?;

    // есть ли у ведомого устройства ось давления
    let mut is_pen: HashMap<xinput::DeviceId, bool> = HashMap::new();
    loop {
        match conn.wait_for_event()? {
            Event::XinputMotion(ev) => {
                let p = *is_pen.entry(ev.sourceid).or_insert_with(|| has_pressure(&conn, ev.sourceid, pressure_atom));
                pen.store(p, Ordering::Relaxed);
            }
            // подключили или сняли устройство: номера могли смениться
            Event::XinputHierarchy(_) => is_pen.clear(),
            _ => {}
        }
    }
}

fn has_pressure(conn: &RustConnection, device: xinput::DeviceId, atom: xproto::Atom) -> bool {
    let Some(reply) = conn.xinput_xi_query_device(device).ok().and_then(|c| c.reply().ok()) else { return false };
    atom != x11rb::NONE && reply.infos.iter().flat_map(|info| &info.classes).any(|class| matches!(&class.data, DeviceClassData::Valuator(v) if v.label == atom))
}
