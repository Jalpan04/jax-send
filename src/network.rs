use crate::protocol::{
    generate_id, DeviceType, DiscoveredDevice, FileDto, HistoryEntry, IncomingRequest, InfoDto,
    MulticastAnnouncement, PrepareUploadRequestDto, PrepareUploadResponseDto, ProtocolType,
    QuickSaveMode, SelectedItem, TransferStatus, MULTICAST_INTERVAL_SECS, PEER_EXPIRY_SECS,
    PROTOCOL_VERSION,
};
use crate::tls::build_tls_configs;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, ServerConfig, ServerConnection, StreamOwned};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct SharedNetworkState {
    pub inner: Arc<Mutex<NetworkInner>>,
}

pub struct NetworkInner {
    pub alias: String,
    pub device_type: DeviceType,
    pub fingerprint: String,
    pub port: u16,
    pub multicast_addr: String,
    pub protocol: ProtocolType,
    pub quick_save: QuickSaveMode,
    pub save_dir: PathBuf,
    pub save_to_history: bool,
    pub local_ip: String,
    pub peers: HashMap<String, DiscoveredDevice>,
    pub favorites: Vec<String>,
    pub incoming_requests: Vec<IncomingRequest>,
    pub pending_sessions: HashMap<String, PendingSession>,
    pub history: Vec<HistoryEntry>,
    pub status_message: String,
    pub status_seq: u64,
    pub send_progress: Option<(String, f32)>,
    pub client_tls: Option<Arc<ClientConfig>>,
}

pub struct PendingSession {
    pub sender_alias: String,
    pub files: HashMap<String, FileDto>,
    pub tokens: HashMap<String, String>,
    pub approved: Option<bool>,
}

impl SharedNetworkState {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        alias: String,
        fingerprint: String,
        device_type: DeviceType,
        port: u16,
        multicast_addr: String,
        protocol: ProtocolType,
        quick_save: QuickSaveMode,
        save_dir: PathBuf,
        save_to_history: bool,
        favorites: Vec<String>,
        local_ip: String,
    ) -> Self {
        Self {
            inner: Arc::new(Mutex::new(NetworkInner {
                alias,
                device_type,
                fingerprint,
                port,
                multicast_addr,
                protocol,
                quick_save,
                save_dir,
                save_to_history,
                local_ip,
                peers: HashMap::new(),
                favorites,
                incoming_requests: Vec::new(),
                pending_sessions: HashMap::new(),
                history: Vec::new(),
                status_message: "Ready on local network".to_string(),
                status_seq: 0,
                send_progress: None,
                client_tls: None,
            })),
        }
    }

    pub fn set_status(&self, msg: impl Into<String>) {
        let mut g = self.inner.lock().unwrap();
        g.status_message = msg.into();
        g.status_seq = g.status_seq.wrapping_add(1);
    }

    pub fn toggle_favorite(&self, fingerprint: &str) -> Vec<String> {
        let mut g = self.inner.lock().unwrap();
        if let Some(pos) = g.favorites.iter().position(|f| f == fingerprint) {
            g.favorites.remove(pos);
            if let Some(p) = g.peers.get_mut(fingerprint) {
                p.favorite = false;
            }
        } else {
            g.favorites.push(fingerprint.to_string());
            if let Some(p) = g.peers.get_mut(fingerprint) {
                p.favorite = true;
            }
        }
        g.favorites.clone()
    }

    pub fn announce_once(&self) {
        let (msg, mcast, port, local_ip) = {
            let guard = self.inner.lock().unwrap();
            let dto = MulticastAnnouncement {
                alias: guard.alias.clone(),
                version: PROTOCOL_VERSION.to_string(),
                device_model: Some(guard.device_type.label().to_string()),
                device_type: guard.device_type,
                fingerprint: guard.fingerprint.clone(),
                port: guard.port,
                protocol: guard.protocol,
                download: false,
                announce: true,
            };
            (
                serde_json::to_vec(&dto).unwrap_or_default(),
                guard.multicast_addr.clone(),
                guard.port,
                guard.local_ip.clone(),
            )
        };
        if let Ok(mcast_ip) = mcast.parse::<Ipv4Addr>() {
            let target = SocketAddr::new(IpAddr::V4(mcast_ip), port);
            if let Ok(lip) = local_ip.parse::<Ipv4Addr>() {
                if !lip.is_loopback() {
                    if let Ok(sock) = UdpSocket::bind(SocketAddr::new(IpAddr::V4(lip), 0)) {
                        let _ = sock.set_multicast_loop_v4(true);
                        let _ = sock.send_to(&msg, target);
                    }
                }
            }
            if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
                let _ = sock.set_multicast_loop_v4(true);
                let _ = sock.send_to(&msg, target);
            }
        }
    }

    pub fn respond_to_request(&self, session_id: &str, accept: bool) {
        let mut guard = self.inner.lock().unwrap();
        if let Some(sess) = guard.pending_sessions.get_mut(session_id) {
            sess.approved = Some(accept);
        }
        if let Some(req) = guard
            .incoming_requests
            .iter_mut()
            .find(|r| r.session_id == session_id)
        {
            req.status = if accept {
                TransferStatus::InProgress
            } else {
                TransferStatus::Declined
            };
        }
    }
}

#[cfg(target_os = "windows")]
fn bind_reusable_udp(port: u16) -> Result<UdpSocket, String> {
    use std::os::windows::io::FromRawSocket;
    use windows::Win32::Networking::WinSock::{
        bind, setsockopt, socket, WSAStartup, AF_INET, INVALID_SOCKET, IPPROTO_UDP, SOCKADDR,
        SOCKADDR_IN, SOCK_DGRAM, SOL_SOCKET, SO_REUSEADDR, WSADATA,
    };

    unsafe {
        let mut wsa = WSADATA::default();
        let _ = WSAStartup(0x0202, &mut wsa);
        let raw = socket(AF_INET.0 as i32, SOCK_DGRAM, IPPROTO_UDP.0)
            .map_err(|e| e.to_string())?;
        if raw == INVALID_SOCKET {
            return Err("Failed to create UDP socket".to_string());
        }
        let reuse: i32 = 1;
        let reuse_bytes = std::slice::from_raw_parts(
            (&reuse as *const i32) as *const u8,
            std::mem::size_of::<i32>(),
        );
        let _ = setsockopt(raw, SOL_SOCKET, SO_REUSEADDR, Some(reuse_bytes));

        let mut addr = SOCKADDR_IN::default();
        addr.sin_family = AF_INET;
        addr.sin_port = port.to_be();
        if bind(
            raw,
            (&addr as *const SOCKADDR_IN) as *const SOCKADDR,
            std::mem::size_of::<SOCKADDR_IN>() as i32,
        ) != 0
        {
            return Err(format!("UDP bind failed on port {}", port));
        }
        Ok(UdpSocket::from_raw_socket(raw.0 as u64))
    }
}

#[cfg(not(target_os = "windows"))]
fn bind_reusable_udp(port: u16) -> Result<UdpSocket, String> {
    UdpSocket::bind(format!("0.0.0.0:{}", port)).map_err(|e| e.to_string())
}

fn unique_dest_path(save_dir: &Path, safe_name: &str) -> PathBuf {
    let candidate = save_dir.join(safe_name);
    if !candidate.exists() {
        return candidate;
    }
    let path = Path::new(safe_name);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("received_file");
    let ext = path.extension().and_then(|e| e.to_str());
    for idx in 1..10_000 {
        let name = match ext {
            Some(e) if !e.is_empty() => format!("{} ({}).{}", stem, idx, e),
            _ => format!("{} ({})", stem, idx),
        };
        let next = save_dir.join(name);
        if !next.exists() {
            return next;
        }
    }
    save_dir.join(format!("{}_{}", generate_id(6), safe_name))
}

fn now_timestamp() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let mins = (secs / 60) % 60;
    let hours = (secs / 3600) % 24;
    format!("{:02}:{:02} UTC", hours, mins)
}

pub fn start_network_services(state: SharedNetworkState) {
    let server_tls: Option<Arc<ServerConfig>> = match build_tls_configs() {
        Ok((srv, cli)) => {
            state.inner.lock().unwrap().client_tls = Some(cli);
            Some(srv)
        }
        Err(e) => {
            state.set_status(format!("TLS init fallback to HTTP: {}", e));
            state.inner.lock().unwrap().protocol = ProtocolType::Http;
            None
        }
    };

    // 1. Multicast listener thread
    let listener_state = state.clone();
    std::thread::spawn(move || {
        let (port, mcast_str, local_ip) = {
            let g = listener_state.inner.lock().unwrap();
            (g.port, g.multicast_addr.clone(), g.local_ip.clone())
        };
        let sock = match bind_reusable_udp(port) {
            Ok(s) => s,
            Err(e) => {
                listener_state.set_status(format!("Discovery bind error on port {}: {}", port, e));
                return;
            }
        };
        if let Ok(mcast_ip) = mcast_str.parse::<Ipv4Addr>() {
            let _ = sock.join_multicast_v4(&mcast_ip, &Ipv4Addr::UNSPECIFIED);
            if let Ok(lip) = local_ip.parse::<Ipv4Addr>() {
                if !lip.is_loopback() {
                    let _ = sock.join_multicast_v4(&mcast_ip, &lip);
                }
            }
        }
        let _ = sock.set_read_timeout(Some(Duration::from_secs(2)));
        let mut buf = [0u8; 4096];
        loop {
            if let Ok((len, src)) = sock.recv_from(&mut buf) {
                if let Ok(ann) = serde_json::from_slice::<MulticastAnnouncement>(&buf[..len]) {
                    let mut guard = listener_state.inner.lock().unwrap();
                    if ann.fingerprint != guard.fingerprint {
                        let is_fav = guard.favorites.contains(&ann.fingerprint);
                        guard.peers.insert(
                            ann.fingerprint.clone(),
                            DiscoveredDevice {
                                fingerprint: ann.fingerprint,
                                alias: ann.alias,
                                ip: src.ip(),
                                port: ann.port,
                                protocol: ann.protocol,
                                device_model: ann.device_model,
                                device_type: ann.device_type,
                                last_seen: Instant::now(),
                                favorite: is_fav,
                            },
                        );
                    }
                }
            }
            let mut guard = listener_state.inner.lock().unwrap();
            let now = Instant::now();
            guard
                .peers
                .retain(|_, p| now.duration_since(p.last_seen) < Duration::from_secs(PEER_EXPIRY_SECS));
        }
    });

    // 2. Multicast periodic announcer thread
    let ann_state = state.clone();
    std::thread::spawn(move || loop {
        ann_state.announce_once();
        std::thread::sleep(Duration::from_secs(MULTICAST_INTERVAL_SECS));
    });

    // 3. Multi-threaded HTTP / HTTPS v2 server (auto-detects TLS 0x16 vs plain HTTP)
    let http_state = state.clone();
    std::thread::spawn(move || {
        let port = http_state.inner.lock().unwrap().port;
        let listener = match TcpListener::bind(format!("0.0.0.0:{}", port)) {
            Ok(l) => l,
            Err(e) => {
                http_state.set_status(format!("Server port {} unavailable: {}", port, e));
                return;
            }
        };
        for incoming in listener.incoming() {
            let Ok(stream) = incoming else { continue };
            let req_state = http_state.clone();
            let tls_cfg = server_tls.clone();
            std::thread::spawn(move || {
                let remote_ip = stream
                    .peer_addr()
                    .map(|a| a.ip())
                    .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST));
                let _ = stream.set_read_timeout(Some(Duration::from_secs(120)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(120)));

                let mut first = [0u8; 1];
                let is_tls = stream.peek(&mut first).map(|n| n == 1 && first[0] == 0x16).unwrap_or(false);
                if is_tls {
                    if let Some(cfg) = tls_cfg {
                        if let Ok(conn) = ServerConnection::new(cfg) {
                            let mut tls_stream = StreamOwned::new(conn, stream);
                            handle_http_stream(&req_state, &mut tls_stream, remote_ip);
                        }
                    }
                } else {
                    let mut plain = stream;
                    handle_http_stream(&req_state, &mut plain, remote_ip);
                }
            });
        }
    });
}

fn send_http_response<W: Write>(
    writer: &mut W,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
) {
    let header = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        status,
        reason,
        content_type,
        body.len()
    );
    let _ = writer.write_all(header.as_bytes());
    let _ = writer.write_all(body);
    let _ = writer.flush();
}

fn read_exact_body<R: BufRead>(
    reader: &mut R,
    content_length: Option<usize>,
    is_chunked: bool,
) -> Vec<u8> {
    let mut body = Vec::new();
    if is_chunked {
        loop {
            let mut size_line = String::new();
            if reader.read_line(&mut size_line).unwrap_or(0) == 0 {
                break;
            }
            let hex = size_line.split(';').next().unwrap_or("").trim();
            let sz = usize::from_str_radix(hex, 16).unwrap_or(0);
            if sz == 0 {
                break;
            }
            let mut chunk = vec![0u8; sz];
            if reader.read_exact(&mut chunk).is_err() {
                break;
            }
            body.extend_from_slice(&chunk);
            let mut crlf = String::new();
            let _ = reader.read_line(&mut crlf);
        }
    } else if let Some(len) = content_length {
        body.resize(len, 0);
        let _ = reader.read_exact(&mut body);
    }
    body
}

fn handle_http_stream<S: Read + Write>(
    http_state: &SharedNetworkState,
    stream: &mut S,
    remote_ip: IpAddr,
) {
    let mut reader = BufReader::new(stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let url = parts.next().unwrap_or("").to_string();

    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "content-length" {
                content_length = val.parse::<usize>().ok();
            } else if key == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                is_chunked = true;
            }
        }
    }

    if method == "GET" && url.starts_with("/api/localsend/v2/info") {
        let info = {
            let g = http_state.inner.lock().unwrap();
            InfoDto {
                alias: g.alias.clone(),
                version: PROTOCOL_VERSION.to_string(),
                device_model: Some(g.device_type.label().to_string()),
                device_type: g.device_type,
                fingerprint: g.fingerprint.clone(),
                download: false,
            }
        };
        let body = serde_json::to_vec(&info).unwrap_or_default();
        send_http_response(reader.get_mut(), 200, "OK", "application/json", &body);
    } else if method == "POST" && url.starts_with("/api/localsend/v2/register") {
        let body_bytes = read_exact_body(&mut reader, content_length, is_chunked);
        if let Ok(ann) = serde_json::from_slice::<MulticastAnnouncement>(&body_bytes) {
            let mut g = http_state.inner.lock().unwrap();
            if ann.fingerprint != g.fingerprint {
                let is_fav = g.favorites.contains(&ann.fingerprint);
                g.peers.insert(
                    ann.fingerprint.clone(),
                    DiscoveredDevice {
                        fingerprint: ann.fingerprint,
                        alias: ann.alias,
                        ip: remote_ip,
                        port: ann.port,
                        protocol: ann.protocol,
                        device_model: ann.device_model,
                        device_type: ann.device_type,
                        last_seen: Instant::now(),
                        favorite: is_fav,
                    },
                );
            }
        }
        let info = {
            let g = http_state.inner.lock().unwrap();
            InfoDto {
                alias: g.alias.clone(),
                version: PROTOCOL_VERSION.to_string(),
                device_model: Some(g.device_type.label().to_string()),
                device_type: g.device_type,
                fingerprint: g.fingerprint.clone(),
                download: false,
            }
        };
        let body = serde_json::to_vec(&info).unwrap_or_default();
        send_http_response(reader.get_mut(), 200, "OK", "application/json", &body);
    } else if method == "POST" && url.starts_with("/api/localsend/v2/prepare-upload") {
        let body_bytes = read_exact_body(&mut reader, content_length, is_chunked);
        if let Ok(req_dto) = serde_json::from_slice::<PrepareUploadRequestDto>(&body_bytes) {
            let session_id = generate_id(16);
            let mut tokens = HashMap::new();
            let mut file_list = Vec::new();
            let mut total_size = 0u64;
            let mut text_preview: Option<String> = None;

            for (fid, fdto) in &req_dto.files {
                tokens.insert(fid.clone(), generate_id(24));
                total_size += fdto.size;
                if text_preview.is_none() && fdto.file_type == "text/plain" {
                    if let Some(ref p) = fdto.preview {
                        text_preview = Some(p.clone());
                    }
                }
                file_list.push(fdto.clone());
            }

            let auto_accept = {
                let g = http_state.inner.lock().unwrap();
                match g.quick_save {
                    QuickSaveMode::On => true,
                    QuickSaveMode::Favorites => g.favorites.contains(&req_dto.info.fingerprint),
                    QuickSaveMode::Off => false,
                }
            };

            {
                let mut g = http_state.inner.lock().unwrap();
                g.pending_sessions.insert(
                    session_id.clone(),
                    PendingSession {
                        sender_alias: req_dto.info.alias.clone(),
                        files: req_dto.files.clone(),
                        tokens: tokens.clone(),
                        approved: if auto_accept { Some(true) } else { None },
                    },
                );
                g.incoming_requests.insert(
                    0,
                    IncomingRequest {
                        session_id: session_id.clone(),
                        sender_alias: req_dto.info.alias,
                        sender_ip: remote_ip,
                        files: file_list,
                        total_size,
                        received_bytes: 0,
                        status: if auto_accept {
                            TransferStatus::InProgress
                        } else {
                            TransferStatus::PendingApproval
                        },
                        text_preview,
                        timestamp: now_timestamp(),
                    },
                );
            }

            let mut approved = auto_accept;
            if !auto_accept {
                for _ in 0..300 {
                    std::thread::sleep(Duration::from_millis(200));
                    let g = http_state.inner.lock().unwrap();
                    if let Some(sess) = g.pending_sessions.get(&session_id) {
                        if let Some(decision) = sess.approved {
                            approved = decision;
                            break;
                        }
                    } else {
                        approved = false;
                        break;
                    }
                }
            }

            if approved {
                let resp_dto = PrepareUploadResponseDto {
                    session_id,
                    files: tokens,
                };
                let body = serde_json::to_vec(&resp_dto).unwrap_or_default();
                send_http_response(reader.get_mut(), 200, "OK", "application/json", &body);
            } else {
                let mut g = http_state.inner.lock().unwrap();
                if let Some(req) = g
                    .incoming_requests
                    .iter_mut()
                    .find(|r| r.session_id == session_id)
                {
                    if req.status == TransferStatus::PendingApproval {
                        req.status = TransferStatus::Declined;
                    }
                }
                g.pending_sessions.remove(&session_id);
                drop(g);
                send_http_response(reader.get_mut(), 403, "Forbidden", "text/plain", b"Declined");
            }
        } else {
            send_http_response(
                reader.get_mut(),
                400,
                "Bad Request",
                "text/plain",
                b"Bad Request",
            );
        }
    } else if method == "POST" && url.starts_with("/api/localsend/v2/upload") {
        let query = url.split('?').nth(1).unwrap_or("");
        let params: HashMap<&str, &str> = query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .collect();
        let session_id = params.get("sessionId").copied().unwrap_or("");
        let file_id = params.get("fileId").copied().unwrap_or("");
        let token = params.get("token").copied().unwrap_or("");

        let target_info = {
            let g = http_state.inner.lock().unwrap();
            g.pending_sessions.get(session_id).and_then(|s| {
                if s.tokens.get(file_id).map(|t| t.as_str()) == Some(token)
                    && s.approved == Some(true)
                {
                    s.files.get(file_id).map(|f| {
                        (
                            g.save_dir.clone(),
                            f.file_name.clone(),
                            f.size,
                            f.file_type.clone(),
                            s.sender_alias.clone(),
                        )
                    })
                } else {
                    None
                }
            })
        };

        if let Some((save_dir, file_name, file_size, file_type, sender_alias)) = target_info {
            let _ = std::fs::create_dir_all(&save_dir);
            let safe_name = Path::new(&file_name)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("received_file");
            let dest = unique_dest_path(&save_dir, safe_name);
            let final_name = dest
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(safe_name)
                .to_string();

            if let Ok(mut out) = File::create(&dest) {
                let mut remaining = content_length.unwrap_or(file_size as usize);
                let mut buf = [0u8; 65536];
                let mut chunk_since_update = 0u64;
                let mut write_err = None;
                let mut text_buf = Vec::new();
                let capture_text = file_type == "text/plain" && remaining <= 65_536;

                while remaining > 0 {
                    let to_read = remaining.min(buf.len());
                    match reader.read(&mut buf[..to_read]) {
                        Ok(0) => break,
                        Ok(n) => {
                            if let Err(e) = out.write_all(&buf[..n]) {
                                write_err = Some(e.to_string());
                                break;
                            }
                            if capture_text {
                                text_buf.extend_from_slice(&buf[..n]);
                            }
                            remaining -= n;
                            chunk_since_update += n as u64;
                            if chunk_since_update >= 262_144 {
                                let mut g = http_state.inner.lock().unwrap();
                                if let Some(req) = g
                                    .incoming_requests
                                    .iter_mut()
                                    .find(|r| r.session_id == session_id)
                                {
                                    req.received_bytes += chunk_since_update;
                                }
                                chunk_since_update = 0;
                            }
                        }
                        Err(e) => {
                            write_err = Some(e.to_string());
                            break;
                        }
                    }
                }

                if let Some(err) = write_err {
                    let mut g = http_state.inner.lock().unwrap();
                    if let Some(req) = g
                        .incoming_requests
                        .iter_mut()
                        .find(|r| r.session_id == session_id)
                    {
                        req.status = TransferStatus::Failed(err.clone());
                    }
                    drop(g);
                    http_state.set_status(format!("Receive failed: {}", err));
                    send_http_response(
                        reader.get_mut(),
                        500,
                        "Internal Server Error",
                        "text/plain",
                        b"Write Error",
                    );
                    return;
                }

                let text_preview = if capture_text && !text_buf.is_empty() {
                    String::from_utf8(text_buf).ok()
                } else {
                    None
                };

                let mut g = http_state.inner.lock().unwrap();
                if let Some(req) = g
                    .incoming_requests
                    .iter_mut()
                    .find(|r| r.session_id == session_id)
                {
                    req.received_bytes += chunk_since_update;
                    if req.text_preview.is_none() {
                        req.text_preview = text_preview.clone();
                    }
                    if req.received_bytes >= req.total_size {
                        req.status = TransferStatus::Completed;
                    }
                }
                if g.save_to_history {
                    g.history.insert(
                        0,
                        HistoryEntry {
                            file_name: final_name.clone(),
                            sender_alias: sender_alias.clone(),
                            size: file_size,
                            direction: "Received",
                            saved_path: Some(dest),
                            text_preview,
                            timestamp: now_timestamp(),
                        },
                    );
                }
                drop(g);
                http_state.set_status(format!("Received {} from {}", final_name, sender_alias));
                send_http_response(reader.get_mut(), 200, "OK", "text/plain", b"OK");
            } else {
                http_state.set_status(format!("Could not create file in {}", save_dir.display()));
                send_http_response(
                    reader.get_mut(),
                    500,
                    "Internal Server Error",
                    "text/plain",
                    b"Write Error",
                );
            }
        } else {
            send_http_response(reader.get_mut(), 403, "Forbidden", "text/plain", b"Forbidden");
        }
    } else if method == "POST" && url.starts_with("/api/localsend/v2/cancel") {
        let query = url.split('?').nth(1).unwrap_or("");
        let params: HashMap<&str, &str> = query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .collect();
        if let Some(sid) = params.get("sessionId") {
            let mut g = http_state.inner.lock().unwrap();
            g.pending_sessions.remove(*sid);
            if let Some(req) = g
                .incoming_requests
                .iter_mut()
                .find(|r| r.session_id == *sid)
            {
                req.status = TransferStatus::Declined;
            }
        }
        send_http_response(reader.get_mut(), 200, "OK", "text/plain", b"OK");
    } else if method == "POST" && url.starts_with("/api/localsend/v2/show") {
        send_http_response(reader.get_mut(), 200, "OK", "text/plain", b"OK");
    } else {
        send_http_response(reader.get_mut(), 404, "Not Found", "text/plain", b"Not Found");
    }
}

pub fn send_items_to_target(
    state: SharedNetworkState,
    target_ip: String,
    target_port: u16,
    items: Vec<SelectedItem>,
) {
    std::thread::spawn(move || {
        let (info, peer_protocol, client_tls) = {
            let g = state.inner.lock().unwrap();
            let proto = g
                .peers
                .values()
                .find(|p| p.ip.to_string() == target_ip && p.port == target_port)
                .map(|p| p.protocol)
                .unwrap_or(g.protocol);
            (
                InfoDto {
                    alias: g.alias.clone(),
                    version: PROTOCOL_VERSION.to_string(),
                    device_model: Some(g.device_type.label().to_string()),
                    device_type: g.device_type,
                    fingerprint: g.fingerprint.clone(),
                    download: false,
                },
                proto,
                g.client_tls.clone(),
            )
        };

        let use_tls = peer_protocol == ProtocolType::Https;

        let mut files_map = HashMap::new();
        for item in &items {
            files_map.insert(
                item.id.clone(),
                FileDto {
                    id: item.id.clone(),
                    file_name: item.name.clone(),
                    size: item.size,
                    file_type: item.mime_type.clone(),
                    sha256: None,
                    preview: item.text_content.clone(),
                },
            );
        }

        let prep_req = PrepareUploadRequestDto {
            info,
            files: files_map,
        };

        {
            let mut g = state.inner.lock().unwrap();
            g.send_progress = Some((format!("Waiting for {}...", target_ip), 0.05));
        }

        let addr = format!("{}:{}", target_ip, target_port);
        let prep_body = serde_json::to_vec(&prep_req).unwrap_or_default();
        let resp_bytes = match http_post_slice(
            &addr,
            "/api/localsend/v2/prepare-upload",
            "application/json",
            &prep_body,
            Duration::from_secs(65),
            use_tls,
            client_tls.as_ref(),
        ) {
            Ok((200..=299, body)) => body,
            Ok((code, body)) => {
                let msg = String::from_utf8_lossy(&body);
                {
                    let mut g = state.inner.lock().unwrap();
                    g.send_progress = None;
                }
                state.set_status(format!("Send declined/failed ({}): {}", code, msg));
                return;
            }
            Err(e) => {
                {
                    let mut g = state.inner.lock().unwrap();
                    g.send_progress = None;
                }
                state.set_status(format!("Send failed: {}", e));
                return;
            }
        };

        let prep_resp: PrepareUploadResponseDto = match serde_json::from_slice(&resp_bytes) {
            Ok(j) => j,
            Err(e) => {
                {
                    let mut g = state.inner.lock().unwrap();
                    g.send_progress = None;
                }
                state.set_status(format!("Invalid peer response: {}", e));
                return;
            }
        };

        let total_bytes: u64 = items.iter().map(|i| i.size).sum::<u64>().max(1);
        let mut sent_so_far: u64 = 0;

        for item in &items {
            if let Some(token) = prep_resp.files.get(&item.id) {
                let upload_path = format!(
                    "/api/localsend/v2/upload?sessionId={}&fileId={}&token={}",
                    prep_resp.session_id, item.id, token
                );

                let res = if let Some(ref path) = item.path {
                    match File::open(path) {
                        Ok(mut file) => {
                            let len = file.metadata().map(|m| m.len()).unwrap_or(item.size);
                            http_post_reader(
                                &addr,
                                &upload_path,
                                "application/octet-stream",
                                &mut file,
                                len,
                                Duration::from_secs(300),
                                use_tls,
                                client_tls.as_ref(),
                                |chunk_bytes| {
                                    let pct = ((sent_so_far + chunk_bytes) as f32
                                        / total_bytes as f32)
                                        .clamp(0.05, 0.99);
                                    let mut g = state.inner.lock().unwrap();
                                    g.send_progress =
                                        Some((format!("Sending {}...", item.name), pct));
                                },
                            )
                        }
                        Err(e) => Err(format!("Cannot read {}: {}", item.name, e)),
                    }
                } else if let Some(ref txt) = item.text_content {
                    let bytes = txt.as_bytes();
                    let mut cursor = std::io::Cursor::new(bytes);
                    http_post_reader(
                        &addr,
                        &upload_path,
                        "text/plain",
                        &mut cursor,
                        bytes.len() as u64,
                        Duration::from_secs(60),
                        use_tls,
                        client_tls.as_ref(),
                        |_| {},
                    )
                } else {
                    http_post_slice(
                        &addr,
                        &upload_path,
                        "application/octet-stream",
                        &[],
                        Duration::from_secs(60),
                        use_tls,
                        client_tls.as_ref(),
                    )
                };

                match res {
                    Ok((200..=299, _)) => {
                        sent_so_far += item.size;
                    }
                    Ok((code, _)) => {
                        {
                            let mut g = state.inner.lock().unwrap();
                            g.send_progress = None;
                        }
                        state.set_status(format!("Upload failed for {} (HTTP {})", item.name, code));
                        return;
                    }
                    Err(e) => {
                        {
                            let mut g = state.inner.lock().unwrap();
                            g.send_progress = None;
                        }
                        state.set_status(format!("Upload failed for {}: {}", item.name, e));
                        return;
                    }
                }

                let mut g = state.inner.lock().unwrap();
                if g.save_to_history {
                    g.history.insert(
                        0,
                        HistoryEntry {
                            file_name: item.name.clone(),
                            sender_alias: target_ip.clone(),
                            size: item.size,
                            direction: "Sent",
                            saved_path: item.path.clone(),
                            text_preview: item.text_content.clone(),
                            timestamp: now_timestamp(),
                        },
                    );
                }
            }
        }

        {
            let mut g = state.inner.lock().unwrap();
            g.send_progress = None;
        }
        state.set_status(format!("Sent {} item(s) to {}", items.len(), target_ip));
    });
}

fn http_post_slice(
    addr: &str,
    path: &str,
    content_type: &str,
    body: &[u8],
    timeout: Duration,
    use_tls: bool,
    client_tls: Option<&Arc<ClientConfig>>,
) -> Result<(u16, Vec<u8>), String> {
    let mut cursor = std::io::Cursor::new(body);
    http_post_reader(
        addr,
        path,
        content_type,
        &mut cursor,
        body.len() as u64,
        timeout,
        use_tls,
        client_tls,
        |_| {},
    )
}

#[allow(clippy::too_many_arguments)]
fn http_post_reader<R: Read, F: FnMut(u64)>(
    addr: &str,
    path: &str,
    content_type: &str,
    reader: &mut R,
    content_length: u64,
    timeout: Duration,
    use_tls: bool,
    client_tls: Option<&Arc<ClientConfig>>,
    on_progress: F,
) -> Result<(u16, Vec<u8>), String> {
    let stream = TcpStream::connect(addr).map_err(|e| e.to_string())?;
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));

    if use_tls {
        if let Some(cfg) = client_tls {
            let server_name = ServerName::try_from("localhost").map_err(|e| e.to_string())?;
            let conn = ClientConnection::new(cfg.clone(), server_name).map_err(|e| e.to_string())?;
            let mut tls_stream = StreamOwned::new(conn, stream);
            return http_post_over_stream(
                &mut tls_stream,
                addr,
                path,
                content_type,
                reader,
                content_length,
                on_progress,
            );
        }
    }

    let mut plain = stream;
    http_post_over_stream(
        &mut plain,
        addr,
        path,
        content_type,
        reader,
        content_length,
        on_progress,
    )
}

fn http_post_over_stream<S: Read + Write, R: Read, F: FnMut(u64)>(
    stream: &mut S,
    addr: &str,
    path: &str,
    content_type: &str,
    reader: &mut R,
    content_length: u64,
    mut on_progress: F,
) -> Result<(u16, Vec<u8>), String> {
    let header = format!(
        "POST {} HTTP/1.1\r\nHost: {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        path, addr, content_type, content_length
    );
    stream
        .write_all(header.as_bytes())
        .map_err(|e| e.to_string())?;

    let mut buf = [0u8; 65536];
    let mut sent: u64 = 0;
    let mut since_cb: u64 = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        stream.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        sent += n as u64;
        since_cb += n as u64;
        if since_cb >= 262_144 {
            on_progress(sent);
            since_cb = 0;
        }
    }
    on_progress(sent);
    stream.flush().map_err(|e| e.to_string())?;

    let mut buf_reader = BufReader::new(stream);
    let mut status_line = String::new();
    buf_reader
        .read_line(&mut status_line)
        .map_err(|e| e.to_string())?;
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(500);

    let mut resp_len: Option<usize> = None;
    let mut is_chunked = false;
    loop {
        let mut line = String::new();
        let n = buf_reader.read_line(&mut line).map_err(|e| e.to_string())?;
        if n == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            if key == "content-length" {
                resp_len = val.parse::<usize>().ok();
            } else if key == "transfer-encoding" && val.to_ascii_lowercase().contains("chunked") {
                is_chunked = true;
            }
        }
    }

    let mut body = Vec::new();
    if is_chunked {
        loop {
            let mut size_line = String::new();
            if buf_reader.read_line(&mut size_line).map_err(|e| e.to_string())? == 0 {
                break;
            }
            let hex_part = size_line.split(';').next().unwrap_or("").trim();
            let chunk_size = usize::from_str_radix(hex_part, 16).unwrap_or(0);
            if chunk_size == 0 {
                break;
            }
            let mut chunk = vec![0u8; chunk_size];
            buf_reader
                .read_exact(&mut chunk)
                .map_err(|e| e.to_string())?;
            body.extend_from_slice(&chunk);
            let mut crlf = String::new();
            let _ = buf_reader.read_line(&mut crlf);
        }
    } else if let Some(len) = resp_len {
        body.resize(len, 0);
        buf_reader
            .read_exact(&mut body)
            .map_err(|e| e.to_string())?;
    } else {
        let _ = buf_reader.read_to_end(&mut body);
    }

    Ok((status, body))
}
