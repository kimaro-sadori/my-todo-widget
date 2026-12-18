# My Todo Widget
<p align="center"><img src="logo.png" width="120" alt="My Todo Widget logo"></p>

A tiny, always-on-top to-do list for your Windows desktop. Light, fast and made to be pretty. Pick your own color in Settings.

## Features

* Compact task list that floats above your other windows. Drag it anywhere.
* Tasks are never removed by accident: check one off and it stays (struck through), click the circle again to undo, or press **x** to delete it.
* Hover the widget and click the settings icon: transparency, screen-edge margin, accent color (Ocean, Violet, Rose, Mint, Sunset, Graphite), show/hide shortcut, Start with Windows, and **Add a task**.
* Settings close the moment your mouse leaves the widget.
* Global show/hide shortcut (default **Ctrl+Shift+T**). It only reacts to the exact shortcut, and the widget never steals focus from what you are typing.
* Only one copy can run at a time. Very low CPU use: it sleeps when nothing is happening.
* Your tasks and settings are saved locally; nothing leaves your computer.

## Download

Grab `my-todo-widget.exe` from the **Releases** page and double-click it. No installer needed.

## Build it yourself

Install [Rust](https://rustup.rs), then:

```powershell
cargo build --release
```

The program is created at `target\\\\\\\\release\\\\\\\\my-todo-widget.exe`.

To publish a release on GitHub, push a tag such as `v1.0.0`; the included workflow builds the exe and attaches it automatically.

## Notes

* The shortcut works while the program is running, even when the widget is hidden. Enable **Start with Windows** so it is always ready. This is on by default and can be switched off in Settings.
* To fully exit, end `my-todo-widget.exe` in Task Manager.
* Data lives in `%APPDATA%\\\\\\\\my-todo-widget\\\\\\\\config.json`.
* Windows only.

## License

MIT
<img width="959" height="436" alt="Screenshot 2026-12-18 225319" src="https://github.com/user-attachments/assets/f4670347-7473-4851-b018-147a6187d725" />

