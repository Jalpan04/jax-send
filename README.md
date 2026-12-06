# Jax Send

A fast, lightweight **recreation of [LocalSend](https://localsend.org/) built from scratch in Rust**.

Jax Send lets you share files, folders, and text messages across your local network without internet access, cloud uploads, or external accounts. It implements the **LocalSend v2.1 HTTPS & HTTP discovery and transfer protocol** using a native Windows WebView2 shell (`tao` + `wry`) and a multi-threaded Rust networking backend.

![Jax Send Screenshot](docs/screenshot.png)

---

## Features

- **LocalSend v2.1 Protocol Compatible (HTTPS & HTTP)**: Discovers peers via UDP multicast (`224.0.0.167:53317`) and transfers files over `/api/localsend/v2/*` with `rustls` self-signed TLS (plus automatic HTTP/HTTPS detection and manual IP/port fallback).
- **Drag-and-Drop & Native Pickers**: Drag files or folders directly onto the window, or use native Windows `IFileOpenDialog` pickers for multi-file and recursive folder selection.
- **Streaming File Transfers**: Streams files directly from disk in 64 KB chunks—no full-file RAM buffering—with live send and receive progress bars.
- **Quick Text Preview & Copy**: View incoming text message snippets and copy them to the clipboard with one click.
- **Quick Save & Favorites**: Approve incoming transfers manually, auto-accept from starred favorite devices, or enable Quick Save for all peers.
- **Collision-Safe Saving**: Automatically renames incoming duplicates (`file (1).ext`, `file (2).ext`) instead of overwriting existing files.
- **Transfer History**: Inspect sent and received items in the session and open files or their containing folder with one click.
- **Customizable & Persistent UI**: Dark/Light themes, 5 accent color presets, animated flat hexagonal logo, custom Windows `.exe` icon, and persistent settings stored in `%APPDATA%\jax-send\config.json`.

---

## Downloads (Releases)

Pre-built Windows binaries are published on the [Releases](../../releases) page:

1. Download `jax-send-windows-x86_64.exe` from the latest release.
2. Run it directly (requires Windows 10/11 with WebView2 Runtime, pre-installed on modern Windows).

---

## Building from Source (Windows)

### Prerequisites
- [Rust toolchain](https://rustup.rs/) (stable MSVC target)
- Visual Studio 2022 Build Tools (with **Desktop development with C++** / `link.exe`)
- Microsoft Edge WebView2 Runtime

### Build & Run
From **x64 Native Tools Command Prompt for VS 2022**:

```cmd
cargo run --release
```

Or build the standalone release executable:

```cmd
cargo build --release
```

The compiled binary will be at `target\release\lan_share.exe`.

---

## Project Structure

```text
├── .github/
│   └── workflows/
│       └── release.yml   # Automated Windows release build on version tags
├── assets/
│   ├── app.rc            # Windows resource script for .exe icon
│   └── icon.ico          # Multi-resolution flat hexagonal app icon
├── docs/
│   └── screenshot.png    # Application screenshot
├── build.rs              # Embeds Windows icon resource at compile time
├── Cargo.toml
├── Cargo.lock
├── LICENSE
├── README.md
└── src/
    ├── main.rs           # Window, tao/wry event loop, drag-and-drop, IPC dispatch
    ├── config.rs         # Persistent JSON configuration
    ├── dialogs.rs        # Native Windows IFileOpenDialog pickers & folder walker
    ├── network.rs        # UDP multicast discovery, multi-threaded HTTP/HTTPS v2 server & streaming client
    ├── protocol.rs       # LocalSend v2.1 DTOs and helpers
    ├── tls.rs            # Self-signed Ed25519 X.509 cert & rustls server/client config
    └── ui.html           # Frontend HTML/CSS/JS
```

---

## Notes

- **Dual Protocol Server**: Jax Send defaults to HTTPS (`rustls` with an ephemeral self-signed Ed25519 certificate) and automatically detects incoming TLS vs plain HTTP connections on port `53317`.
- **Windows Focus**: Native dialogs, resource icon embedding, and WinSock `SO_REUSEADDR` bindings are implemented for Windows.

---

## License

This project is licensed under the [MIT License](LICENSE).
