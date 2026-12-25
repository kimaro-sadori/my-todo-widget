# My Todo Widget

<p align="center"><img src="logo.png" width="120" alt="My Todo Widget logo"></p>

A tiny, always-on-top to-do list for your Windows desktop. Light, fast and made to be pretty.

## Features
- **Tasks with subtasks**: click the small arrow beside a task to open its subtasks. Add, check off, rename (double-click) and delete them. Nothing is removed automatically.
- **Add tasks right on the widget**: click **+ Add task** (or **+ Add subtask**), type, **Enter** to add, **Esc** to cancel.
- **Backgrounds**: pick a preset color, type a custom `#RRGGBB`, or choose your own picture (stored locally, shrunk to a few hundred KB). Text stays readable on light and dark backgrounds.
- Accent colors, transparency, screen-edge margin, custom show/hide shortcut (default **Ctrl+Shift+T**), Start with Windows.
- Settings: About (version and where your data is stored), Feedback, Quit app, Uninstall.
- Very light: one small exe, no installer needed, idle CPU is near zero (event driven, no keyboard polling).

## New in 3.0
- **Nested subtasks** at any practical depth (up to 100 levels). A parent is done when all its children are. Drag to reorder among siblings; the subtree moves with it.
- **Timers** on any row: hover, click the clock, then count up, or count down (mm:ss or hh:mm, or a 5 / 15 / 25 / 50 minute preset). Timers follow the wall clock, so they survive restarts and sleep. When a countdown ends the widget appears without taking the keyboard.
- **Width** setting (240 to 520 px) and a **slide animation** towards the nearest screen edge (also off when Windows animations are off).
- **Compatibility mode** (Settings): opaque window, for Remote Desktop, virtual machines or old graphics drivers. The window is always clipped to the rounded card.
- **Safer data**: `config.json.bak` is kept and used automatically if the main file is damaged.

## Antivirus notes
No keyboard hook, no injection, no packer, no admin rights; autostart is a single `HKCU\...\Run` value. Code-signing the exe (optional, needs a certificate) is the most effective way to avoid SmartScreen and antivirus false positives.

## Download
Go to **Releases** and pick one:
- `my-todo-widget.exe`: portable, just double-click it.
- `my-todo-widget-setup-3.0.0.exe`: installer (Start Menu shortcut, optional Desktop shortcut and Start with Windows, clean uninstall).

Windows may say "Windows protected your PC" because the app is not code-signed: click **More info**, then **Run anyway**.

The app needs nothing else installed. It is built with a statically linked C runtime, so the "VCRUNTIME140.dll is missing" error does not occur. Windows 10/11, 64-bit (also runs on ARM PCs through Windows emulation). It needs a working graphics driver with OpenGL 2.0+ (normal on any PC that has its graphics driver installed).

## Your data
Saved in `%APPDATA%\my-todo-widget` (`config.json`, `background.jpg`). Back up by copying that folder while the app is closed. Nothing is ever sent anywhere; Feedback only opens your browser when you click it.

## Build it yourself
Install [Rust](https://rustup.rs) (MSVC toolchain), then:

```powershell
cargo build --release
```

The portable exe is `target\release\my-todo-widget.exe`.

**Installer (optional):** install [Inno Setup 6](https://jrsoftware.org/isdl.php), then

```powershell
iscc installer\my-todo-widget.iss
```

The installer is created in `dist\`. To check size, memory and CPU: `powershell -ExecutionPolicy Bypass -File tools\measure.ps1`.

## Notes
- The shortcut is registered with Windows (`RegisterHotKey`), the same mechanism other apps use for global hotkeys. The app does not watch the keyboard: Windows only tells it when your exact combination (for example Ctrl+Shift+R) is pressed, so typing in other programs is never seen or affected. Set it in the settings (gear): click the shortcut box and press the combination once; it is saved automatically.
- To fully exit: Settings, **Quit app** (or end `my-todo-widget.exe` in Task Manager).
- Windows only.

## License
MIT
