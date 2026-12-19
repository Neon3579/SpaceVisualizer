<div align="center">

# SpaceVisualizer

**A fast, native Rust Windows disk space analyzer combining a SpaceSniffer-style nested Squarified treemap with a TreeSize Free-style folder tree in a sleek Obsidian + Aurora Glass UI.**

[![Release](https://img.shields.io/github/v/release/Neon3579/SpaceVisualizer?style=flat-square&color=5b8def)](https://github.com/Neon3579/SpaceVisualizer/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Windows%2010%2F11%20(64--bit)-0078D6?style=flat-square)](https://github.com/Neon3579/SpaceVisualizer/releases/tag/v0.3.0)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?style=flat-square&logo=rust&logoColor=white)](Cargo.toml)

**English** | [한국어](README.ko.md)

</div>

---

## Download

Grab the portable single-file executable from the [Releases page](https://github.com/Neon3579/SpaceVisualizer/releases/tag/v0.3.0) — no installer required.

- **Latest executable**: [space_visualizer.exe (v0.3.0)](https://github.com/Neon3579/SpaceVisualizer/releases/download/v0.3.0/space_visualizer.exe)
- **Zero external DLL dependencies**: Built for `x86_64-pc-windows-gnullvm` with `link-self-contained=yes`; relies only on built-in Windows 10/11 system DLLs and UCRT (no `libgcc`, `libwinpthread`, or VC++ Redistributable needed).
- **System requirements**: Windows 10 / 11 (64-bit) and an OpenGL-capable graphics driver.
- **SHA-256 (`v0.3.0`)**: `EE5F6AEDF685BB9BEBEDA624801B871F1F712992ADE61FB070FD8D59C9469515`

## Features

- **High-Speed Parallel Scanner (`rayon` + `crossbeam-channel`)**
  - Multi-core directory traversal with live treemap previews during scans
  - Safeguards against infinite loops and double-counting on Windows NTFS symlinks and junctions (reparse points)
  - Safely skips restricted system folders and supports configurable exclusion patterns (e.g., `node_modules`, `.git`, `target`)
- **Modern Drive Dashboard & Drag-and-Drop**
  - Donut-gauge drive cards powered by Win32 APIs (`GetDiskFreeSpaceExW`, `GetVolumeInformationW`)
  - Drag and drop any folder from File Explorer directly onto the window to scan immediately
  - Quick-scan shortcuts for common folders (Downloads, Documents, Desktop, AppData, etc.), including OneDrive Known Folder Move environments
- **Interactive Nested Treemap & Smooth Motion**
  - Bruls–Huizing–van Wijk Squarified Treemap with GPU mesh cushion shading
  - Smooth 60fps+ animations (zoom morphing, gliding hover/selection rings, rotating chevrons, donut sweeps) that can be toggled in Settings
  - **Multi-selection**: Marquee drag-select on the treemap, `Ctrl + Click` toggle, `Shift + Click` range select, and `Ctrl + A` select all
- **Unified Left Rail (Folder Tree · File Types · Top 50 Largest Files)**
  - Consistent `Ctrl`/`Shift` click and `↑/↓` (+ `Shift`) keyboard multi-selection across lists
  - Right-click batch context menu, floating multi-selection dock, bulk path copy (`Ctrl + C`), and **bulk move to Recycle Bin (`Delete`)**
- **Inline Search & Filtering**
  - Combine glob, size, and type filters right in the search bar (e.g., `*.mp4`, `>100MB`)
- **Settings & Localization (English / 한국어 / 日本語)**
  - Auto-detects the Windows display language on first launch (`GetUserDefaultUILanguage`)
  - Saves preferences automatically to `%APPDATA%\SpaceVisualizer\settings.json`
  - Customizable size units (Windows / IEC / SI), theme (Dark / Light), color palette, tile density, corner style, thread count, and preferred terminal

## Build from Source

```powershell
git clone https://github.com/Neon3579/SpaceVisualizer.git
cd SpaceVisualizer

# Build release binary
cargo build --release

# Run (opens Home Dashboard)
.\target\x86_64-pc-windows-gnullvm\release\space_visualizer.exe

# Run and scan a specific folder immediately
.\target\x86_64-pc-windows-gnullvm\release\space_visualizer.exe "C:\Users"
```

> `.cargo/config.toml` targets `x86_64-pc-windows-gnullvm` with `rust-lld` and `-C link-self-contained=yes` to produce a standalone Windows executable.

## Keyboard Shortcuts

| Shortcut | Action |
| --- | --- |
| `Drag` / `Ctrl + Click` / `Shift + Click` | Multi-select or range-select in treemap and lists |
| `Ctrl + A` / `Ctrl + C` / `Delete` | Select all / Copy selected path(s) / Move selection to Recycle Bin |
| `Ctrl + F` / Folder drag-and-drop | Focus search bar / Drop a folder on the window to scan immediately |
| `Double-click` / `Enter` | Drill down into folder or open in File Explorer |
| `↑` `↓` `←` `→` (with optional `Shift`) | Navigate list · Expand/collapse folders · Extend selection |
| `Backspace` / `Alt + ↑` | Go to parent folder |
| `Alt + ←` / `Alt + →` (or mouse side buttons) | Navigate history back / forward |
| `F5` | Rescan current root |
| `Ctrl + ,` | Toggle Settings |
| `Esc` | Close popover / Clear active filter / Clear selection |

## Tech Stack

| Layer | Crates / APIs |
| --- | --- |
| UI & Rendering | `eframe` / `egui` 0.31 (`glow` OpenGL backend) |
| Concurrency | `rayon` 1.10, `crossbeam-channel` 0.5 |
| Windows Integration | `windows-sys` 0.59, `rfd` 0.15, `trash` 5.2 |
| Serialization & Time | `serde` / `serde_json`, `chrono` |
