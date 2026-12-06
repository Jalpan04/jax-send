use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::IpAddr;
use std::time::Instant;

pub const DEFAULT_PORT: u16 = 53317;
pub const DEFAULT_MULTICAST_ADDR: &str = "224.0.0.167";
pub const PROTOCOL_VERSION: &str = "2.1";
pub const MULTICAST_INTERVAL_SECS: u64 = 5;
pub const PEER_EXPIRY_SECS: u64 = 30;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceType {
    Mobile,
    Desktop,
    Web,
    Headless,
    Server,
}

impl DeviceType {
    pub fn label(&self) -> &'static str {
        match self {
            DeviceType::Desktop => "Desktop",
            DeviceType::Mobile => "Mobile",
            DeviceType::Web => "Web",
            DeviceType::Headless => "Headless",
            DeviceType::Server => "Server",
        }
    }

    pub fn badge(&self) -> &'static str {
        match self {
            DeviceType::Desktop => "PC",
            DeviceType::Mobile => "MOB",
            DeviceType::Web => "WEB",
            DeviceType::Headless => "CLI",
            DeviceType::Server => "SRV",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProtocolType {
    Http,
    Https,
}

impl ProtocolType {
    pub fn as_str(&self) -> &'static str {
        match self {
            ProtocolType::Http => "http",
            ProtocolType::Https => "https",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum QuickSaveMode {
    Off,
    Favorites,
    On,
}

impl QuickSaveMode {
    pub fn label(&self) -> &'static str {
        match self {
            QuickSaveMode::Off => "Off",
            QuickSaveMode::Favorites => "Favorites",
            QuickSaveMode::On => "On",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MulticastAnnouncement {
    pub alias: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_model: Option<String>,
    pub device_type: DeviceType,
    pub fingerprint: String,
    pub port: u16,
    pub protocol: ProtocolType,
    #[serde(default)]
    pub download: bool,
    #[serde(default)]
    pub announce: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoDto {
    pub alias: String,
    pub version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_model: Option<String>,
    pub device_type: DeviceType,
    pub fingerprint: String,
    #[serde(default)]
    pub download: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDto {
    pub id: String,
    pub file_name: String,
    pub size: u64,
    pub file_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareUploadRequestDto {
    pub info: InfoDto,
    pub files: HashMap<String, FileDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareUploadResponseDto {
    pub session_id: String,
    pub files: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct DiscoveredDevice {
    pub fingerprint: String,
    pub alias: String,
    pub ip: IpAddr,
    pub port: u16,
    pub protocol: ProtocolType,
    pub device_model: Option<String>,
    pub device_type: DeviceType,
    pub last_seen: Instant,
    pub favorite: bool,
}

#[derive(Debug, Clone)]
pub struct SelectedItem {
    pub id: String,
    pub name: String,
    pub path: Option<std::path::PathBuf>,
    pub text_content: Option<String>,
    pub size: u64,
    pub mime_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferStatus {
    PendingApproval,
    InProgress,
    Completed,
    Declined,
    Failed(String),
}

#[derive(Debug, Clone)]
pub struct IncomingRequest {
    pub session_id: String,
    pub sender_alias: String,
    pub sender_ip: IpAddr,
    pub files: Vec<FileDto>,
    pub total_size: u64,
    pub received_bytes: u64,
    pub status: TransferStatus,
    pub text_preview: Option<String>,
    pub timestamp: String,
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub file_name: String,
    pub sender_alias: String,
    pub size: u64,
    pub direction: &'static str,
    pub saved_path: Option<std::path::PathBuf>,
    pub text_preview: Option<String>,
    pub timestamp: String,
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

pub fn guess_mime(name: &str) -> String {
    let ext = std::path::Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" => "text/plain",
        "json" => "application/json",
        "zip" => "application/zip",
        "mp4" => "video/mp4",
        "mp3" => "audio/mpeg",
        _ => "application/octet-stream",
    }
    .to_string()
}

pub fn generate_alias() -> String {
    use rand::seq::IndexedRandom;
    const ADJ: &[&str] = &[
        "Amber", "Bright", "Calm", "Crisp", "Gentle", "Mellow", "Nimble", "Quiet", "Silver",
        "Swift",
    ];
    const NOUN: &[&str] = &[
        "Breeze", "Cedar", "Cloud", "Comet", "Harbor", "Meadow", "Pebble", "River", "Sparrow",
        "Willow",
    ];
    let mut rng = rand::rng();
    let a = ADJ.choose(&mut rng).unwrap_or(&"Swift");
    let n = NOUN.choose(&mut rng).unwrap_or(&"River");
    format!("{} {}", a, n)
}

pub fn generate_id(len: usize) -> String {
    use rand::Rng;
    const CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::rng();
    (0..len)
        .map(|_| CHARS[rng.random_range(0..CHARS.len())] as char)
        .collect()
}
