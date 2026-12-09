use serde::Serialize;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, State, WebviewUrl,
    WebviewWindowBuilder, Window, WindowEvent,
};

use crate::db::AppState;

const DOCK_THICKNESS: f64 = 64.0;
const DOCK_LENGTH_H: f64 = 560.0;
const DOCK_LENGTH_V: f64 = 520.0;
const PANEL_W: f64 = 380.0;
const PANEL_H: f64 = 520.0;

static DOCK_GEOMETRY: Mutex<()> = Mutex::new(());

#[cfg(windows)]
fn mouse_button_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe { (GetAsyncKeyState(VK_LBUTTON as i32) as u16 & 0x8000) != 0 }
}

#[cfg(not(windows))]
fn mouse_button_down() -> bool {
    false
}

pub struct DockState {
    pub edge: String,
    pub panel_open: bool,
    pub last_moved: Option<Instant>,
    pub ignore_until: Option<Instant>,
}

impl Default for DockState {
    fn default() -> Self {
        Self {
            edge: "top".to_string(),
            panel_open: false,
            last_moved: None,
            ignore_until: None,
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockInfo {
    pub edge: String,
    pub width: f64,
    pub height: f64,
    pub panel: bool,
}

fn dock_dims(edge: &str, panel: bool) -> (f64, f64) {
    let vertical = edge == "left" || edge == "right";
    if vertical {
        let width = DOCK_THICKNESS + if panel { PANEL_W } else { 0.0 };
        let height = if panel { PANEL_H } else { DOCK_LENGTH_V };
        (width, height)
    } else {
        let height = DOCK_THICKNESS + if panel { PANEL_H } else { 0.0 };
        let width = if panel { PANEL_W.max(DOCK_LENGTH_H) } else { DOCK_LENGTH_H };
        (width, height)
    }
}

fn detect_edge(win: &tauri::WebviewWindow, mx: f64, my: f64, sw: f64, sh: f64, scale: f64) -> String {
    let (pos, size) = match (win.outer_position(), win.outer_size()) {
        (Ok(p), Ok(s)) => (p, s),
        _ => return "top".to_string(),
    };
    let cx = (pos.x as f64 + size.width as f64 / 2.0) / scale - mx;
    let cy = (pos.y as f64 + size.height as f64 / 2.0) / scale - my;
    let distances = [("top", cy), ("bottom", sh - cy), ("left", cx), ("right", sw - cx)];
    distances
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(edge, _)| edge.to_string())
        .unwrap_or_else(|| "top".to_string())
}

fn apply_dock(app: &AppHandle, edge: Option<&str>, panel: bool) -> Result<DockInfo, String> {
    let _geometry = DOCK_GEOMETRY.lock().unwrap_or_else(|e| e.into_inner());
    let win = app
        .get_webview_window("island")
        .ok_or_else(|| "Ventana de la isla no encontrada".to_string())?;
    let monitor = win
        .current_monitor()
        .map_err(|e| e.to_string())?
        .or(win.primary_monitor().map_err(|e| e.to_string())?)
        .ok_or_else(|| "No se encontró el monitor".to_string())?;
    let scale = monitor.scale_factor();
    let mpos = monitor.position();
    let msize = monitor.size();
    let mx = mpos.x as f64 / scale;
    let my = mpos.y as f64 / scale;
    let sw = msize.width as f64 / scale;
    let sh = msize.height as f64 / scale;

    let edge = match edge {
        Some(e) if ["top", "bottom", "left", "right"].contains(&e) => e.to_string(),
        _ => detect_edge(&win, mx, my, sw, sh, scale),
    };
    let (w, h) = dock_dims(&edge, panel);
    let (x, y) = match edge.as_str() {
        "bottom" => (mx + (sw - w) / 2.0, my + sh - h),
        "left" => (mx, my + (sh - h) / 2.0),
        "right" => (mx + sw - w, my + (sh - h) / 2.0),
        _ => (mx + (sw - w) / 2.0, my),
    };

    win.set_size(LogicalSize::new(w, h)).map_err(|e| e.to_string())?;
    win.set_position(LogicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    Ok(DockInfo { edge, width: w, height: h, panel })
}

pub fn show_island_window(app: &AppHandle) -> Result<(), String> {
    if app.get_webview_window("island").is_none() {
        let win = WebviewWindowBuilder::new(app, "island", WebviewUrl::App("index.html#island".into()))
            .title("Troko Desk — Isla")
            .inner_size(DOCK_LENGTH_H, DOCK_THICKNESS)
            .decorations(false)
            .always_on_top(true)
            .transparent(true)
            .resizable(true)
            .skip_taskbar(true)
            .build()
            .map_err(|e| e.to_string())?;
        let _ = win.set_focus();
    }
    if let Some(win) = app.get_webview_window("island") {
        win.show().map_err(|e| e.to_string())?;
    }
    let state = app.state::<AppState>();
    let (edge, panel) = {
        let dock = state.dock.lock().map_err(|_| "Dock bloqueado".to_string())?;
        (dock.edge.clone(), dock.panel_open)
    };
    let info = apply_dock(app, Some(&edge), panel)?;
    let _ = app.emit("dock-layout", info);
    Ok(())
}

pub fn start_dock_watch(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_millis(200));
        loop {
            ticker.tick().await;
            let state = app.state::<AppState>();
            let due = {
                let mut dock = match state.dock.lock() {
                    Ok(d) => d,
                    Err(_) => continue,
                };
                match dock.last_moved {
                    Some(t) if t.elapsed() > Duration::from_millis(800) => {
                        if dock.panel_open || mouse_button_down() {
                            false
                        } else {
                            dock.last_moved = None;
                            true
                        }
                    }
                    _ => false,
                }
            };
            if due {
                if let Ok(info) = apply_dock(&app, None, false) {
                    {
                        let mut dock = match state.dock.lock() {
                            Ok(d) => d,
                            Err(_) => continue,
                        };
                        dock.edge = info.edge.clone();
                        dock.ignore_until = Some(Instant::now() + Duration::from_millis(900));
                    }
                    let _ = app.emit("dock-layout", info);
                }
            }
        }
    });
}

#[tauri::command]
pub fn dock_apply(
    app: AppHandle,
    state: State<'_, AppState>,
    edge: Option<String>,
    panel: bool,
) -> Result<DockInfo, String> {
    let requested = edge.filter(|e| ["top", "bottom", "left", "right"].contains(&e.as_str()));
    let current = {
        let mut dock = state.dock.lock().map_err(|_| "Dock bloqueado".to_string())?;
        dock.panel_open = panel;
        if let Some(e) = &requested {
            dock.edge = e.clone();
        }
        dock.edge.clone()
    };
    let info = if panel || requested.is_some() {
        apply_dock(&app, Some(&current), panel)?
    } else {
        apply_dock(&app, None, panel)?
    };
    {
        let mut dock = state.dock.lock().map_err(|_| "Dock bloqueado".to_string())?;
        dock.edge = info.edge.clone();
        dock.ignore_until = Some(Instant::now() + Duration::from_millis(900));
    }
    Ok(info)
}

#[tauri::command]
pub fn show_island(app: AppHandle) -> Result<(), String> {
    show_island_window(&app)
}

fn emit_main_shown(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        let _ = app.emit("troko-main-shown", ());
    });
}

#[tauri::command]
pub async fn show_main(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("main") {
        win.show().map_err(|e| e.to_string())?;
        win.unminimize().map_err(|e| e.to_string())?;
        win.set_focus().map_err(|e| e.to_string())?;
    }
    if let Some(island) = app.get_webview_window("island") {
        let _ = island.hide();
    }
    emit_main_shown(&app);
    Ok(())
}

#[tauri::command]
pub fn quit_app(app: AppHandle) {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(1));
        std::process::exit(0);
    });
    app.exit(0);
}

pub fn handle_window_event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            if window.label() == "main" {
                api.prevent_close();
                let _ = window.hide();
                let app = window.app_handle().clone();
                let _ = show_island_window(&app);
            } else if window.label() == "island" {
                window.app_handle().exit(0);
            }
        }
        WindowEvent::Focused(true) => {
            if window.label() == "main" {
                let app = window.app_handle().clone();
                if let Some(island) = app.get_webview_window("island") {
                    let _ = island.hide();
                }
            }
        }
        WindowEvent::Moved(_) => {
            if window.label() != "island" {
                return;
            }
            let app = window.app_handle().clone();
            if let Some(state) = app.try_state::<AppState>() {
                if let Ok(mut dock) = state.dock.lock() {
                    if dock.ignore_until.map(|t| Instant::now() < t).unwrap_or(false) {
                        return;
                    }
                    dock.last_moved = Some(Instant::now());
                }
            }
        }
        WindowEvent::Resized(_) => {
            if window.label() != "main" {
                return;
            }
            let app = window.app_handle().clone();
            if window.is_minimized().unwrap_or(false) {
                let _ = show_island_window(&app);
            } else if window.is_visible().unwrap_or(true) {
                if let Some(island) = app.get_webview_window("island") {
                    let _ = island.hide();
                }
                emit_main_shown(&app);
            }
        }
        _ => {}
    }
}
