# Jax Send

A fast, lightweight **recreation of [LocalSend](https://localsend.org/) built from scratch in Rust**.

Jax Send lets you share files, folders, and text messages across your local network without internet access, cloud uploads, or external accounts. It implements the **LocalSend v2.1 HTTP discovery and transfer protocol** using a native Windows WebView2 shell (`tao` + `wry`) and a multi-threaded Rust networking backend.

---

## Features

- **LocalSend v2.1 Protocol Compatible (HTTP)**: Discovers peers via UDP multicast (`224.0.0.167:53317`) and transfers files over `/api/localsend/v2/*` endpoints, with manual IP/port fallback.
- **Streaming File Transfers**: Streams files directly from disk in 64 KB chunks—no full-file RAM buffering—with live send and receive progress bars.
- **Native Windows File & Folder Pickers**: Uses `IFileOpenDialog` for multi-file selection, recursive folder sending, and choosing your save directory.
- **Quick Save & Favorites**: Approve incoming transfers manually, auto-accept from starred favorite devices, or enable Quick Save for all peers.
- **Collision-Safe Saving**: Automatically renames incoming duplicates (`file (1).ext`, `file (2).ext`) instead of overwriting existing files.
- **Transfer History**: Inspect sent and received items in the session and open files or their containing folder with one click.
- **Customizable & Persistent UI**: Dark/Light themes, 5 accent color presets, toggleable animations, and persistent settings stored in `%APPDATA%\jax-send\config.json`.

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
├── Cargo.toml
├── Cargo.lock
├── LICENSE
├── README.md
└── src/
    ├── main.rs           # Window, tao/wry event loop, IPC command dispatch
    ├── config.rs         # Persistent JSON configuration
    ├── dialogs.rs        # Native Windows IFileOpenDialog pickers & folder walker
    ├── network.rs        # UDP multicast discovery, multi-threaded HTTP v2 server & streaming client
    ├── protocol.rs       # LocalSend v2.1 DTOs and helpers
    └── ui.html           # Frontend HTML/CSS/JS
```

---

## Notes & Current Limitations

- **HTTP Mode**: Jax Send currently operates in LocalSend HTTP mode (`protocol: http`). When connecting to official LocalSend clients, ensure encryption/HTTPS is disabled on the peer or use HTTP mode.
- **Windows Focus**: Native dialogs and WinSock `SO_REUSEADDR` bindings are currently implemented for Windows.

---

## License

This project is licensed under the [MIT License](LICENSE).
