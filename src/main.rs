mod config;
mod dialogs;
mod network;
mod protocol;
mod tls;

use config::{load_config, save_config, AppConfig};
use dialogs::{collect_files_in_dir, pick_files_native, pick_folder_native};
use network::{send_items_to_target, start_network_services, SharedNetworkState};
use protocol::{
    format_bytes, generate_id, guess_mime, DeviceType, ProtocolType, QuickSaveMode, SelectedItem,
    TransferStatus,
};
use serde::Deserialize;
use std::net::UdpSocket;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tao::event::{Event, StartCause, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::WindowBuilder;
use wry::WebViewBuilder;

#[cfg(target_os = "windows")]
use tao::platform::windows::WindowExtWindows;

const UI_HTML: &str = include_str!("ui.html");

#[derive(Debug)]
enum UserEvent {
    RefreshUi,
    TakeScreenshot,
    IpcMessage(String),
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
enum IpcCmd {
    SetQuickSave { mode: String },
    RespondRequest { session_id: String, accept: bool },
    Scan,
    PickFiles,
    PickFolder,
    PickSaveDir,
    AddText { text: String },
    RemoveItem { id: String },
    ClearItems,
    SendToPeer { ip: String, port: u16 },
    ToggleFavorite { fingerprint: String },
    SetAlias { alias: String },
    SetDeviceType { device_type: String },
    SetSaveDir { dir: String },
    SetTheme { theme: String },
    SetAccentColor { color: String },
    SetAnimations { enabled: bool },
    SetSaveToHistory { enabled: bool },
    SetPort { port: u16 },
    SetMulticast { addr: String },
    SetProtocol { protocol: String },
    OpenFile { path: String },
    ShowInFolder { path: String },
}

fn get_local_ip() -> String {
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("8.8.8.8:80").is_ok() {
            if let Ok(addr) = sock.local_addr() {
                return addr.ip().to_string();
            }
        }
    }
    "127.0.0.1".to_string()
}

fn build_state_json(
    state: &SharedNetworkState,
    cfg: &Arc<Mutex<AppConfig>>,
    local_ip: &str,
    selected_items: &[SelectedItem],
) -> String {
    let g = state.inner.lock().unwrap();
    let c = cfg.lock().unwrap();

    let peers: Vec<serde_json::Value> = g
        .peers
        .values()
        .map(|p| {
            serde_json::json!({
                "fingerprint": p.fingerprint,
                "alias": p.alias,
                "ip": p.ip.to_string(),
                "port": p.port,
                "protocol": p.protocol.as_str().to_uppercase(),
                "deviceType": p.device_type.badge(),
                "favorite": p.favorite,
            })
        })
        .collect();

    let incoming: Vec<serde_json::Value> = g
        .incoming_requests
        .iter()
        .map(|r| {
            let status = match &r.status {
                TransferStatus::PendingApproval => "pending",
                TransferStatus::InProgress => "in_progress",
                TransferStatus::Completed => "completed",
                TransferStatus::Declined => "declined",
                TransferStatus::Failed(_) => "failed",
            };
            let pct = if r.total_size > 0 {
                ((r.received_bytes as f64 / r.total_size as f64) * 100.0).round() as u64
            } else {
                0
            };
            serde_json::json!({
                "sessionId": r.session_id,
                "senderAlias": r.sender_alias,
                "senderIp": r.sender_ip.to_string(),
                "fileCount": r.files.len(),
                "totalSize": format_bytes(r.total_size),
                "pct": pct.min(100),
                "textPreview": r.text_preview,
                "status": status,
            })
        })
        .collect();

    let history: Vec<serde_json::Value> = g
        .history
        .iter()
        .take(25)
        .map(|h| {
            serde_json::json!({
                "fileName": h.file_name,
                "direction": h.direction,
                "size": format_bytes(h.size),
                "peer": h.sender_alias,
                "savedPath": h.saved_path.as_ref().map(|p| p.display().to_string()),
                "textPreview": h.text_preview,
            })
        })
        .collect();

    let items: Vec<serde_json::Value> = selected_items
        .iter()
        .map(|i| {
            serde_json::json!({
                "id": i.id,
                "name": i.name,
                "size": format_bytes(i.size),
                "rawSize": i.size,
                "isText": i.text_content.is_some(),
            })
        })
        .collect();

    let total_sel_bytes: u64 = selected_items.iter().map(|i| i.size).sum();

    let last_received = g.history.first().and_then(|h| {
        if h.direction == "Received" {
            h.saved_path.as_ref().map(|p| p.display().to_string())
        } else {
            None
        }
    });

    serde_json::json!({
        "alias": g.alias,
        "fingerprint": &g.fingerprint[..6.min(g.fingerprint.len())],
        "localIp": local_ip,
        "port": g.port,
        "multicastAddr": g.multicast_addr,
        "protocol": g.protocol.as_str().to_uppercase(),
        "deviceType": g.device_type.label(),
        "quickSave": g.quick_save.label(),
        "saveDir": g.save_dir.display().to_string(),
        "theme": c.theme,
        "accentColor": c.accent_color,
        "animations": c.animations,
        "saveToHistory": g.save_to_history,
        "statusMessage": g.status_message,
        "statusSeq": g.status_seq,
        "sendProgress": g.send_progress.as_ref().map(|(m, p)| serde_json::json!({"msg": m, "pct": p})),
        "peers": peers,
        "incoming": incoming,
        "history": history,
        "selectedItems": items,
        "selectedTotalSize": format_bytes(total_sel_bytes),
        "lastReceivedPath": last_received,
    })
    .to_string()
}

#[cfg(target_os = "windows")]
fn capture_window_png(hwnd_raw: isize, path: &std::path::Path) -> Result<(), String> {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits,
        GetWindowDC, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        SRCCOPY,
    };
    use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

    unsafe {
        let hwnd = HWND(hwnd_raw as *mut core::ffi::c_void);
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).map_err(|e| e.to_string())?;
        let width = (rect.right - rect.left).max(1);
        let height = (rect.bottom - rect.top).max(1);

        let hdc_window = GetWindowDC(Some(hwnd));
        let hdc_mem = CreateCompatibleDC(Some(hdc_window));
        let hbm = CreateCompatibleBitmap(hdc_window, width, height);
        let old = SelectObject(hdc_mem, hbm.into());

        let ok = PrintWindow(hwnd, hdc_mem, PRINT_WINDOW_FLAGS(2)).as_bool();
        if !ok {
            let _ = BitBlt(hdc_mem, 0, 0, width, height, Some(hdc_window), 0, 0, SRCCOPY);
        }

        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut pixels = vec![0u8; (width * height * 4) as usize];
        GetDIBits(
            hdc_mem,
            hbm,
            0,
            height as u32,
            Some(pixels.as_mut_ptr() as *mut core::ffi::c_void),
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(hdc_mem, old);
        let _ = DeleteObject(hbm.into());
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(Some(hwnd), hdc_window);

        for chunk in pixels.chunks_exact_mut(4) {
            chunk.swap(0, 2);
            chunk[3] = 255;
        }

        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let img = image::RgbaImage::from_raw(width as u32, height as u32, pixels)
            .ok_or_else(|| "Failed to build image buffer".to_string())?;
        img.save(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn parse_screenshot_arg() -> Option<PathBuf> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--screenshot" {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let screenshot_path = parse_screenshot_arg();
    let is_screenshot = screenshot_path.is_some();

    let cfg = load_config();
    let local_ip = get_local_ip();
    let state = SharedNetworkState::new(
        cfg.alias.clone(),
        cfg.fingerprint.clone(),
        cfg.device_type,
        cfg.port,
        cfg.multicast_addr.clone(),
        cfg.protocol,
        cfg.quick_save,
        cfg.save_dir.clone(),
        cfg.save_to_history,
        cfg.favorites.clone(),
        local_ip.clone(),
    );
    start_network_services(state.clone());

    let cfg = Arc::new(Mutex::new(cfg));
    let selected_items: Arc<Mutex<Vec<SelectedItem>>> = Arc::new(Mutex::new(Vec::new()));

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let mut wb = WindowBuilder::new()
        .with_title("Jax Send")
        .with_inner_size(tao::dpi::LogicalSize::new(960.0, 640.0))
        .with_min_inner_size(tao::dpi::LogicalSize::new(640.0, 480.0));

    if is_screenshot {
        wb = wb.with_focused(false);
        #[cfg(target_os = "windows")]
        {
            wb = wb.with_always_on_bottom(true);
        }
    }

    let window = wb.build(&event_loop)?;

    let ipc_proxy = proxy.clone();
    let dnd_items = selected_items.clone();
    let dnd_state = state.clone();
    let dnd_proxy = proxy.clone();
    let webview = WebViewBuilder::new()
        .with_html(UI_HTML)
        .with_ipc_handler(move |req| {
            let _ = ipc_proxy.send_event(UserEvent::IpcMessage(req.body().to_string()));
        })
        .with_drag_drop_handler(move |event| {
            if let wry::DragDropEvent::Drop { paths, .. } = event {
                let mut added = 0usize;
                let mut guard = dnd_items.lock().unwrap();
                for path in paths {
                    if path.is_dir() {
                        for (name, fpath, size) in collect_files_in_dir(&path) {
                            let mime_type = guess_mime(&name);
                            guard.push(SelectedItem {
                                id: generate_id(10),
                                name,
                                path: Some(fpath),
                                text_content: None,
                                size,
                                mime_type,
                            });
                            added += 1;
                        }
                    } else if path.is_file() {
                        let size = path.metadata().map(|m| m.len()).unwrap_or(0);
                        let name = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file")
                            .to_string();
                        let mime_type = guess_mime(&name);
                        guard.push(SelectedItem {
                            id: generate_id(10),
                            name,
                            path: Some(path),
                            text_content: None,
                            size,
                            mime_type,
                        });
                        added += 1;
                    }
                }
                drop(guard);
                if added > 0 {
                    dnd_state.set_status(format!("Added {} dropped item(s) to Send", added));
                    let _ = dnd_proxy.send_event(UserEvent::RefreshUi);
                }
            }
            true
        })
        .build(&window)?;

    let ui_proxy = proxy.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let _ = ui_proxy.send_event(UserEvent::RefreshUi);
    });

    if is_screenshot {
        let shot_proxy = proxy.clone();
        std::thread::spawn(move || {
            for _ in 0..120 {
                std::thread::sleep(std::time::Duration::from_millis(16));
            }
            let _ = shot_proxy.send_event(UserEvent::TakeScreenshot);
        });
    }

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::NewEvents(StartCause::Init) | Event::UserEvent(UserEvent::RefreshUi) => {
                let items = selected_items.lock().unwrap();
                let json = build_state_json(&state, &cfg, &local_ip, &items);
                let _ = webview.evaluate_script(&format!("window.updateState({});", json));
            }
            Event::UserEvent(UserEvent::TakeScreenshot) => {
                if let Some(ref path) = screenshot_path {
                    #[cfg(target_os = "windows")]
                    {
                        let hwnd = window.hwnd();
                        let _ = capture_window_png(hwnd, path);
                    }
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::IpcMessage(msg)) => {
                if let Ok(cmd) = serde_json::from_str::<IpcCmd>(&msg) {
                    match cmd {
                        IpcCmd::SetQuickSave { mode } => {
                            let qs = match mode.as_str() {
                                "On" => QuickSaveMode::On,
                                "Favorites" => QuickSaveMode::Favorites,
                                _ => QuickSaveMode::Off,
                            };
                            state.inner.lock().unwrap().quick_save = qs;
                            let mut c = cfg.lock().unwrap();
                            c.quick_save = qs;
                            save_config(&c);
                        }
                        IpcCmd::RespondRequest { session_id, accept } => {
                            state.respond_to_request(&session_id, accept);
                        }
                        IpcCmd::Scan => {
                            state.announce_once();
                            state.set_status("Scanning local network...");
                        }
                        IpcCmd::PickFiles => {
                            let items_arc = selected_items.clone();
                            let p = proxy.clone();
                            std::thread::spawn(move || {
                                let paths = pick_files_native();
                                if !paths.is_empty() {
                                    let mut guard = items_arc.lock().unwrap();
                                    for path in paths {
                                        let size = path.metadata().map(|m| m.len()).unwrap_or(0);
                                        let name = path
                                            .file_name()
                                            .and_then(|n| n.to_str())
                                            .unwrap_or("file")
                                            .to_string();
                                        let mime_type = guess_mime(&name);
                                        guard.push(SelectedItem {
                                            id: generate_id(10),
                                            name,
                                            path: Some(path),
                                            text_content: None,
                                            size,
                                            mime_type,
                                        });
                                    }
                                    let _ = p.send_event(UserEvent::RefreshUi);
                                }
                            });
                        }
                        IpcCmd::PickFolder => {
                            let items_arc = selected_items.clone();
                            let p = proxy.clone();
                            let st = state.clone();
                            std::thread::spawn(move || {
                                if let Some(dir) = pick_folder_native() {
                                    let files = collect_files_in_dir(&dir);
                                    if files.is_empty() {
                                        st.set_status("Selected folder has no files");
                                    } else {
                                        let count = files.len();
                                        let mut guard = items_arc.lock().unwrap();
                                        for (name, path, size) in files {
                                            let mime_type = guess_mime(&name);
                                            guard.push(SelectedItem {
                                                id: generate_id(10),
                                                name,
                                                path: Some(path),
                                                text_content: None,
                                                size,
                                                mime_type,
                                            });
                                        }
                                        st.set_status(format!("Added {} file(s) from folder", count));
                                    }
                                    let _ = p.send_event(UserEvent::RefreshUi);
                                }
                            });
                        }
                        IpcCmd::PickSaveDir => {
                            let st = state.clone();
                            let cfg_arc = cfg.clone();
                            let p = proxy.clone();
                            std::thread::spawn(move || {
                                if let Some(dir) = pick_folder_native() {
                                    st.inner.lock().unwrap().save_dir = dir.clone();
                                    let mut c = cfg_arc.lock().unwrap();
                                    c.save_dir = dir;
                                    save_config(&c);
                                    let _ = p.send_event(UserEvent::RefreshUi);
                                }
                            });
                        }
                        IpcCmd::AddText { text } => {
                            let size = text.len() as u64;
                            selected_items.lock().unwrap().push(SelectedItem {
                                id: generate_id(10),
                                name: "message.txt".to_string(),
                                path: None,
                                text_content: Some(text),
                                size,
                                mime_type: "text/plain".to_string(),
                            });
                        }
                        IpcCmd::RemoveItem { id } => {
                            selected_items.lock().unwrap().retain(|i| i.id != id);
                        }
                        IpcCmd::ClearItems => {
                            selected_items.lock().unwrap().clear();
                        }
                        IpcCmd::SendToPeer { ip, port } => {
                            let items = selected_items.lock().unwrap().clone();
                            if !items.is_empty() {
                                send_items_to_target(state.clone(), ip, port, items);
                            }
                        }
                        IpcCmd::ToggleFavorite { fingerprint } => {
                            let favs = state.toggle_favorite(&fingerprint);
                            let mut c = cfg.lock().unwrap();
                            c.favorites = favs;
                            save_config(&c);
                        }
                        IpcCmd::SetAlias { alias } => {
                            let trimmed = alias.trim();
                            if !trimmed.is_empty() {
                                state.inner.lock().unwrap().alias = trimmed.to_string();
                                let mut c = cfg.lock().unwrap();
                                c.alias = trimmed.to_string();
                                save_config(&c);
                            }
                        }
                        IpcCmd::SetDeviceType { device_type } => {
                            let dt = match device_type.as_str() {
                                "Mobile" => DeviceType::Mobile,
                                "Server" => DeviceType::Server,
                                _ => DeviceType::Desktop,
                            };
                            state.inner.lock().unwrap().device_type = dt;
                            let mut c = cfg.lock().unwrap();
                            c.device_type = dt;
                            save_config(&c);
                        }
                        IpcCmd::SetSaveDir { dir } => {
                            let trimmed = dir.trim();
                            if !trimmed.is_empty() {
                                let pb = PathBuf::from(trimmed);
                                state.inner.lock().unwrap().save_dir = pb.clone();
                                let mut c = cfg.lock().unwrap();
                                c.save_dir = pb;
                                save_config(&c);
                            }
                        }
                        IpcCmd::SetTheme { theme } => {
                            let mut c = cfg.lock().unwrap();
                            c.theme = if theme == "light" {
                                "light".to_string()
                            } else {
                                "dark".to_string()
                            };
                            save_config(&c);
                        }
                        IpcCmd::SetAccentColor { color } => {
                            let mut c = cfg.lock().unwrap();
                            c.accent_color = color;
                            save_config(&c);
                        }
                        IpcCmd::SetAnimations { enabled } => {
                            let mut c = cfg.lock().unwrap();
                            c.animations = enabled;
                            save_config(&c);
                        }
                        IpcCmd::SetSaveToHistory { enabled } => {
                            state.inner.lock().unwrap().save_to_history = enabled;
                            let mut c = cfg.lock().unwrap();
                            c.save_to_history = enabled;
                            save_config(&c);
                        }
                        IpcCmd::SetPort { port } => {
                            if port >= 1024 {
                                let mut c = cfg.lock().unwrap();
                                c.port = port;
                                save_config(&c);
                                state.set_status(format!(
                                    "Port saved ({}). Restart Jax Send to apply.",
                                    port
                                ));
                            }
                        }
                        IpcCmd::SetMulticast { addr } => {
                            if addr.trim().parse::<std::net::Ipv4Addr>().is_ok() {
                                let mut c = cfg.lock().unwrap();
                                c.multicast_addr = addr.trim().to_string();
                                save_config(&c);
                                state.set_status("Multicast address saved. Restart Jax Send to apply.");
                            } else {
                                state.set_status("Invalid IPv4 multicast address");
                            }
                        }
                        IpcCmd::SetProtocol { protocol } => {
                            let proto = if protocol.eq_ignore_ascii_case("http") {
                                ProtocolType::Http
                            } else {
                                ProtocolType::Https
                            };
                            state.inner.lock().unwrap().protocol = proto;
                            let mut c = cfg.lock().unwrap();
                            c.protocol = proto;
                            save_config(&c);
                            state.announce_once();
                            state.set_status(format!("Protocol set to {}", proto.as_str().to_uppercase()));
                        }
                        IpcCmd::OpenFile { path } => {
                            #[cfg(target_os = "windows")]
                            let _ = std::process::Command::new("cmd")
                                .args(["/C", "start", "", &path])
                                .spawn();
                        }
                        IpcCmd::ShowInFolder { path } => {
                            #[cfg(target_os = "windows")]
                            let _ = std::process::Command::new("explorer")
                                .args(["/select,", &path])
                                .spawn();
                        }
                    }
                    let items = selected_items.lock().unwrap();
                    let json = build_state_json(&state, &cfg, &local_ip, &items);
                    let _ = webview.evaluate_script(&format!("window.updateState({});", json));
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => {
                *control_flow = ControlFlow::Exit;
            }
            _ => {}
        }
    });
}
