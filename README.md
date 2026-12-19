# Task Manager for Linux

**A Windows 11 Task Manager–style system monitor for Ubuntu, written in Rust on [GPUI Kit](https://gpui-kit.com).**

[![CI](https://github.com/aybouzekouk/task-manager/actions/workflows/ci.yml/badge.svg)](https://github.com/aybouzekouk/task-manager/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust 1.100+](https://img.shields.io/badge/rust-1.100%2B-orange.svg)](https://www.rust-lang.org)
[![Platform: Ubuntu 24.04](https://img.shields.io/badge/platform-Ubuntu%2024.04-lightgrey.svg)](#requirements)
[![Built with GPUI Kit](https://img.shields.io/badge/built%20with-GPUI%20Kit%201.0-0a84e0.svg)](https://gpui-kit.com)

![Task Manager — Processes page](docs/screenshots/processes.png)

> Every number in the screenshots is real data from `/proc`, `/sys`, `systemd` and `nvidia-smi` on Ubuntu 24.04 (Intel iGPU and NVIDIA GeForce RTX 3090).

## Table of contents

- [Screenshots](#screenshots)
- [Features](#features)
- [Requirements](#requirements)
- [Install](#install)
- [Usage](#usage)
- [How it works](#how-it-works)
- [Built with GPUI Kit](#built-with-gpui-kit)
- [Permissions and limits](#permissions-and-limits)
- [Testing](#testing)
- [Contributing](#contributing)
- [License](#license)
- [Credits](#credits)

## Screenshots

| Performance — CPU | Performance — GPU (dark) |
|---|---|
| ![CPU performance](docs/screenshots/performance-cpu.png) | ![GPU performance](docs/screenshots/performance-gpu-dark.png) |

| NVIDIA GPU (dark) | NVIDIA GPU (light) |
|---|---|
| ![NVIDIA GPU performance dark](docs/screenshots/nvidia-gpu-dark.png) | ![NVIDIA GPU performance light](docs/screenshots/nvidia-gpu.png) |

| Processes (dark) | Details |
|---|---|
| ![Processes dark](docs/screenshots/processes-dark.png) | ![Details](docs/screenshots/details.png) |

| Services (dark) | Startup apps |
|---|---|
| ![Services](docs/screenshots/services-dark.png) | ![Startup apps](docs/screenshots/startup-apps.png) |

| Settings | Run new task |
|---|---|
| ![Settings](docs/screenshots/settings.png) | ![Run new task](docs/screenshots/run-new-task.png) |

| Memory | Compact 1024×700 layout |
|---|---|
| ![Memory](docs/screenshots/performance-memory.png) | ![Compact layout](docs/screenshots/compact-1024.png) |

| Context menu | Properties (dark) |
|---|---|
| ![Context menu](docs/screenshots/processes-context-menu.png) | ![Properties](docs/screenshots/properties-dark.png) |

| Custom columns (Memory before CPU) | Custom columns on Details |
|---|---|
| ![Custom processes columns](docs/screenshots/custom-columns.png) | ![Custom details columns](docs/screenshots/custom-columns-details.png) |

More: [App history](docs/screenshots/app-history.png) · [Users](docs/screenshots/users.png) · [Performance dark](docs/screenshots/performance-dark.png) · [Processes with NVIDIA GPU usage](docs/screenshots/nvidia-processes-dark.png)

## Features

### Processes
- Five live summary tiles (CPU, Memory, Disk, Network, GPU) with canvas sparklines;
  click one to open its Performance view.
- Heat-mapped table grouped into **Apps**, **Background processes** and **System processes**.
- **Apps** are grouped from real systemd user-session scopes (`app-*.slice`,
  `app-*.scope`, Snap and Flatpak scopes) and resolved to names, descriptions and
  icons through XDG `.desktop` files. Expand an app to see its processes.
- Sorting on every column, and full-text search across name, command line,
  executable, user, systemd unit and PID.
- **Customizable columns** (also on Details): drag the divider between headers to
  resize a column, drag a header to reorder columns, double-click a divider to
  reset that column's width, or right-click a header to toggle any column in a
  checklist (hide CPU, show the optional GPU engine column, …), reset one column
  or reset the whole table. Order, widths and visibility persist across restarts.
  Tables scroll horizontally when the columns no longer fit.
- **GPU engine column** (optional, enable it from the column checklist): shows the
  busiest GPU engine for each process and app — e.g. `3D`, `Copy`,
  `Video Decode`, `Video Encode`, `Compute`, `Optical Flow` — sourced from DRM
  `fdinfo` engine counters on Intel/AMD and from `nvidia-smi pmon` on NVIDIA.
- Right-click menu: **End task**, **Efficiency mode**, **Suspend / Resume**,
  **Go to details**, **Properties**, **Open file location**, **Search online**,
  **Copy command line**, **Copy PID**.

### Performance
- Resource tiles for CPU, Memory, Disk, Wi‑Fi/Ethernet and GPU with live mini graphs.
- Detail graphs use GPUI Kit's `AreaChart` (pinned 0–100 axis, 120-sample ring
  buffer, hover crosshair and unit-aware tooltips):
  - **CPU** — utilization, speed, processes, threads, handles, up time, base speed,
    virtualization, and a live graph for every logical processor.
  - **Memory** — usage graph, composition bar (in use / cached / free), committed,
    paged & non-paged pool, swap.
  - **Disk** — active time, read/write transfer rate, capacity, model, IOPS,
    temperature, response time.
  - **Network** — send/receive throughput, adapter details, link speed, totals.
  - **GPU** — utilization and real memory-usage graphs plus per-engine busy bars.
    Intel/AMD GPUs are read from DRM `fdinfo` (`render`, `copy`, `video`,
    `video-enhance`, `compute`); NVIDIA GPUs on the proprietary driver are
    queried through `nvidia-smi` and add dedicated VRAM, graphics/memory/encoder/
    decoder engines, temperature, power draw and core/memory clocks, with
    per-process GPU usage from `nvidia-smi pmon` and compute-app memory accounting.

### More pages
- **App history** — cumulative CPU time per app since Task Manager started.
- **Startup apps** — XDG autostart inventory (`/etc/xdg/autostart`,
  `~/.config/autostart`, Flatpak/Snap export dirs) with real enable/disable toggling.
- **Users** — signed-in users, resource totals and expandable process lists.
- **Details** — dense sortable table with PID, status, user, CPU, memory,
  description, handles (open file descriptors), threads and priority. Context menu
  adds **End task tree**, priority changes and a **processor affinity** dialog.
- **Services** — `systemd` services with state, group, startup type and logon user;
  Start / Stop / Restart through `systemctl` (polkit prompts through `pkexec`).
- **Settings** — Light / Dark / System theme, real-time update speed (High 0.5 s,
  Normal 1 s, Low 4 s, Paused), startup page, confirmation and compact-rail
  preferences, about card. Settings persist in `~/.config/task-manager/settings.json`.

### Desktop experience
- Windows 11–inspired visual language: Mica-like window background, rounded
  content panel, hairline cards, Fluent blue accent, amber heat-map cells, custom
  title bar with window controls, expandable navigation rail and a status bar.
- Full light and dark palettes; GPUI Kit components are re-themed to match.
- Toasts for every action result; dialogs for new tasks, properties, affinity and
  confirmation.

## Requirements

- **OS:** Ubuntu 24.04 (or a similar modern distribution) with a Wayland or X11
  session and a working Vulkan driver (Mesa on Intel/AMD, NVIDIA proprietary).
  NVIDIA GPU telemetry uses `nvidia-smi` from the driver package.
- **Toolchain:** Rust **1.100 or newer** (required by GPUI Kit 1.0).
- **Build packages** (per the [GPUI Kit installation guide](https://gpui-kit.com/docs/installation)):

```bash
sudo apt update
sudo apt install -y gcc g++ clang pkg-config libfontconfig-dev libwayland-dev \
  libxkbcommon-x11-dev libx11-xcb-dev libssl-dev libzstd-dev libasound2-dev \
  libvulkan1
```

## Install

### Option A — install script (recommended)

```bash
git clone https://github.com/cnuf791/task-manager.git
cd task-manager
./scripts/install.sh
```

The script builds a release binary (if needed) and installs:

| What | Where |
|---|---|
| Binary | `~/.local/bin/task-manager` |
| App-grid launcher | `~/.local/share/applications/task-manager.desktop` |
| Icon | `~/.local/share/icons/hicolor/scalable/apps/task-manager.svg` |

Afterwards, open **Task Manager** from your app grid or run `task-manager`.

### Option B — run from source

```bash
cargo run --release
```

The first build takes several minutes because GPUI Kit compiles GPUI, the
component library and its dependencies.

> **No root?** If you cannot install the `-dev` packages system-wide, extract the
> matching `.deb` packages into a local prefix and point `PKG_CONFIG_PATH` at it.
> See [`.cargo/config.toml.example`](.cargo/config.toml.example) for a ready-to-adapt recipe.

### Option C — packaged release

Tagged releases (`v*`) are built by the [release workflow](.github/workflows/release.yml).
Each release attaches `task-manager-x86_64-linux.tar.gz` containing the binary,
launcher, icon and license. Download it from the
[Releases](https://github.com/cnuf791/task-manager/releases) page.

## Usage

| Shortcut | Action |
|---|---|
| `Ctrl + F` | Focus the search box |
| `Esc` | Clear search and return focus to the list |
| `↑` / `↓` / `Home` / `End` | Move the selection in Processes, Details and Services |
| `Enter` / `Space` | Expand or collapse the selected app |
| `Delete` | End the selected task |
| `Ctrl + Tab` / `Ctrl + Shift + Tab` | Next / previous page |
| `F5` or `Ctrl + R` | Refresh services and startup apps |
| `Ctrl + B` | Collapse or expand the navigation rail |

- **Double-click** an app to expand it; double-click a process on Details to open
  its properties; double-click a startup app or service to toggle it.
- **Right-click** any process, app, startup entry or service for its context menu.
- **Columns** (Processes and Details): drag a header divider to resize, drag a
  header to reorder, double-click a divider to reset its width, or right-click a
  header for the column checklist (show/hide columns, including the optional
  **GPU engine** column) and reset actions. Order, widths and visibility are
  saved to `~/.config/task-manager/settings.json`.
- The **⋮** button in the title bar opens refresh, settings, shortcuts and about.

## How it works

```
src/
├── main.rs            window creation, key bindings, entry point
├── app.rs             TaskManagerApp state, polling, commands, dialogs
├── columns.rs         customizable table columns: model, ordering, widths
├── view.rs            title bar, navigation rail, status bar, page dispatch
├── pages_processes.rs Processes page (cards, table, virtual rows, context menus)
├── pages_perf.rs      Performance page (tiles + GPUI Kit AreaChart details)
├── pages_tables.rs    Details / App history / Startup / Users / Services
├── pages_settings.rs  Settings page
├── ui.rs              shared widgets: app icons, canvas sparklines, stat grid
├── theme.rs           light/dark palette + GPUI Kit Theme synchronisation
├── settings.rs        persisted preferences
└── sys/
    ├── mod.rs         snapshot types, Sampler thread, ring-buffer history
    ├── procfs.rs      /proc + /sys collector (CPU, memory, disk, net, GPU, processes)
    │                  plus `nvidia-smi` queries for NVIDIA GPU telemetry
    ├── desktop.rs     .desktop database, icons, autostart toggling
    ├── services.rs    systemd service inventory
    ├── nethogs.rs     optional per-process network sampler via `nethogs -t`
    └── actions.rs     signals, nice, efficiency mode, affinity, launch, systemctl
```

**Data path.** A dedicated `tm-sampler` thread samples `/proc` and `/sys`, computes
deltas against its previous sample, updates a double-buffered `Arc<Snapshot>`
(plain data, cheap to clone) and marks it dirty. The UI thread wakes every 120 ms,
picks up a new snapshot only when the sampler produced one, rebuilds the row
lists and calls `cx.notify()`; nothing repaints between samples, so the app idles
at 0 % CPU when paused. "Paused" stops sampling entirely.

**Performance choices.**
- `v_virtual_list` (GPUI Kit) renders only the visible rows of the process,
  details, services, users, startup and history tables; row lists store plain
  keys, so a data refresh does not rebuild element subtrees.
- Mini graphs and every logical-processor graph are single `canvas` elements that
  paint a gradient-filled path directly on the GPU — no layout overhead.
- The performance detail graphs use GPUI Kit's cached-path `AreaChart`.
- Per-process static metadata (executable, command line, cgroup, desktop identity)
  is cached by `(pid, starttime)`; only counters are re-read each tick.
- Delta work is skipped on the first sample and on paused ticks.

## Built with GPUI Kit

This project is built entirely on [GPUI Kit 1.0](https://gpui-kit.com) — one
dependency (`gpui-kit = "1.0.0"`) that brings GPUI, GPUI Base and the GPUI
Component library together.

| Layer | Used for |
|---|---|
| `component::TitleBar` | Custom title bar, dragging, window controls |
| `button::Button`, `WindowExt::open_dialog`, `Dialog` | Toolbar actions, dialogs, footers |
| `input::{Input, InputState}` | Title-bar search, new-task and affinity inputs |
| `checkbox::Checkbox`, `switch::Switch` | Admin-task checkbox, settings switches |
| `menu::{ContextMenuExt, PopupMenu, DropdownMenu}` | Row context menus, title-bar menu |
| `WindowExt::push_notification` | Success / info / error toasts |
| `chart::AreaChart` | Performance detail graphs with hover tooltips |
| `v_virtual_list`, `VirtualListScrollHandle` | All large lists and tables |
| `scroll::Scrollbar` | Custom scrollbars on virtual lists |
| `Theme`, `ThemeMode`, `ActiveTheme` | Base theme kept in sync with the app palette |
| `assets::AllAssets`, `assets::IconName` | 1,800+ bundled Lucide icons |
| `gpui_kit::driver` (optional, dev builds) | Scripted clicks, typing and captures used to verify the UI |

Docs: [gpui-kit.com](https://gpui-kit.com) · [Components](https://gpui-kit.com/component) · [Documentation](https://gpui-kit.com/docs).

## Permissions and limits

- Ending, suspending or renicing processes owned by other users (most System
  processes) returns *Access is denied* — the same protection Windows applies
  without elevation. Processes you own work directly.
- Efficiency mode sets the process to `nice 19`; raising priority above normal and
  realtime scheduling need `CAP_SYS_NICE` and report access denied otherwise.
- On Intel/AMD, GPU utilization is derived from DRM client `fdinfo` counters,
  which are only readable for your own processes, so the GPU figure is a lower
  bound. On NVIDIA, the proprietary driver does not expose those counters; the
  sampler instead queries `nvidia-smi` for device-wide utilization, dedicated
  VRAM, engines, temperature, clocks and power draw, and `nvidia-smi pmon` /
  compute-app accounting for per-process GPU usage. Per-process utilization is
  sampled, so short bursts can be missed, and graphics-only processes may not
  report memory usage.
- Linux does not expose per-process network throughput without eBPF/tcp_diag, so
  the per-process Network column shows `—`; adapter throughput is real.
- Service start/stop/restart runs `pkexec systemctl …`, so polkit may ask for
  authentication.
- Enabling or disabling a startup app writes or edits a file in
  `~/.config/autostart`; the original user entry is restored when re-enabled.
- Verified on GNOME (Wayland and X11) with an Intel iGPU and an NVIDIA GeForce
  RTX 3090 (proprietary driver 595). Other desktops and dGPUs should work
  through the same interfaces, but are less tested.

## Testing

```bash
cargo test            # 11 unit + backend integration tests
cargo fmt --check     # formatting
cargo build --release # release binary
```

The test suite covers formatting helpers, CPU-list parsing, desktop `Exec=`
parsing, the desktop database, action guards, ending a real child process, and a
multi-sample backend test that verifies CPU/memory invariants, that per-process
CPU sums to total CPU, app grouping, history recording and service/startup data.
CI runs the same checks on every push and pull request.

For interactive UI checks, GPUI Kit's built-in driver can be enabled in a debug
build:

```bash
cargo build --features driver
GPUI_KIT_DRIVER=socket:/tmp/task-manager.sock ./target/debug/task-manager &
printf 'windows\nclick 88 168\nwait 1000\n' | nc -U /tmp/task-manager.sock
```

## Contributing

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for the
development setup, project layout and pull-request checklist. In short: fork,
branch from `main`, run `cargo fmt` and `cargo test`, and open a pull request.

If you find a bug, please open an issue with your Ubuntu version, desktop
session (Wayland/X11) and the output of `task-manager` from a terminal. Feature
requests and design suggestions are welcome too.

## License

[MIT](LICENSE) © 2026 [Ayoub Bouzekouk](https://github.com/aybouzekouk).

Third-party components keep their own licenses: GPUI Kit and GPUI are
Apache-2.0, and the bundled [Lucide](https://lucide.dev) icons are ISC.

## Credits

- [GPUI Kit](https://gpui-kit.com) by Longbridge — components, themes, charts,
  virtual lists, icons and the driver.
- [GPUI](https://gpui.rs) by Zed Industries — the GPU-accelerated UI framework.
- [Lucide](https://lucide.dev) — icon set.
- Built and tested on Ubuntu 24.04 with GNOME.
