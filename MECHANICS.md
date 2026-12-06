# Mechanics & Protocol Specification

Observed from `C:\Program Files\LocalSend\localsend_app.exe` and `C:\Program Files\LocalSend\data\app.so`.

## Network & Discovery
- **Default Port**: `53317` (observed in `app.so` string `"default: 53317"`). Used for both UDP multicast discovery and the HTTP transfer server.
- **Default Multicast Group**: `224.0.0.167` (observed in `app.so` string `"default: 224.0.0.167"`).
- **Protocol**: LocalSend HTTP v2 API (`/api/localsend/v2/...`):
  - `POST /api/localsend/v2/register` — announce/register device presence
  - `GET /api/localsend/v2/info` — query device metadata (alias, version, deviceModel, deviceType, fingerprint, port, protocol, download)
  - `POST /api/localsend/v2/prepare-upload` — negotiate file transfer session and receive per-file tokens
  - `POST /api/localsend/v2/upload` — stream file bytes for a sessionId, fileId, and token
  - `POST /api/localsend/v2/cancel` — cancel an active transfer session
  - `POST /api/localsend/v2/show` — bring receiver window/notification to attention
  - `POST /api/localsend/v2/prepare-download` & `GET /api/localsend/v2/download` — browser link download mode
- **Multicast Announcement Interval**: `5` seconds (estimated).
- **Peer Expiry Timeout**: `30` seconds (estimated).

## Core UI Structure (observed in `package:localsend_app/pages/`)
- **Navigation Tabs**:
  1. `Receive` (`receive_tab.dart`): displays current device alias, Quick Save mode (`Off`, `Favorites`, `On`), local IP & port info, incoming transfer requests, and receive history.
  2. `Send` (`send_tab.dart`): file/folder/text selection (`Selection`), `Nearby devices` list with manual IP entry (`Manual sending`), and send progress.
  3. `Settings` (`settings_tab.dart`): General (theme mode), Receive (Quick Save, save folder), Network (device name, device type, port `53317`, multicast group `224.0.0.167`, HTTP/HTTPS protocol toggle).

## Window & Visuals (estimated)
- **Default Window Size**: `920 x 640` px (estimated).
- **Theme**: Clean Material-inspired dark/light theme with teal accent (`#00897B`, estimated).
- **Screenshot Mode**: `--screenshot <file.png>` renders ~120 frames without taking focus (and `WindowLevel::AlwaysOnBottom` on Windows), captures the framebuffer as PNG, saves to `<file.png>`, and exits.
