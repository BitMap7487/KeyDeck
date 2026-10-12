# KeyDeck

A global keystroke launcher for Windows, in the spirit of Spotlight and PowerToys Run. Press `Alt + Space` anywhere, type, and run.

**Stack:** Rust + Tauri v2, Vite + React + TypeScript, Tailwind CSS, `tauri-plugin-global-shortcut`.

## Current prototype

- Frameless, transparent, always-on-top window that starts hidden
- `Alt + Space` toggles the window; the toggle runs entirely in the Rust backend for low latency
- Window hides automatically when it loses focus
- Search input is focused as soon as the window appears
- `Esc` hides the window

## Getting started

### Prerequisites

- [Node.js](https://nodejs.org) and npm
- [Rust](https://rustup.rs) (stable)
- Visual Studio 2022 (or Build Tools) with the **Desktop development with C++** workload and a Windows SDK
- WebView2 runtime (included with Windows 11)

### Run

```bash
npm install
npm run tauri dev
```

### Build

```bash
npm run tauri build
```

## Roadmap

### Phase 1: The Core Experience (Must Haves)

- [ ] **Fuzzy searching engine:** Exact matches are frustrating. You need a fast fuzzy search (like Fuse.js or a Rust equivalent like `nucleo`) so typing `dckr rstrt` still finds `docker restart`.
- [ ] **The result list UI:** The text box needs to expand downward to show a scrollable list of results. You'll need keyboard navigation (`Up`/`Down` arrows to select, `Enter` to execute).
- [ ] **Plugin registration system:** A way for the app to know what commands exist. Initially, this could just be a hardcoded array of JSON objects containing a `trigger` keyword, a `title`, and a `script_path`.
- [ ] **Asynchronous execution:** When you hit enter on a command like `> docker restart`, the UI should close instantly while the script runs in the background. You don't want the launcher hanging while it waits for a process to finish.

### Phase 2: Workflow & Automation (The Good Stuff)

- [ ] **Argument parsing:** Allowing commands to take dynamic inputs. For example, if you type `> base64 "hello world"`, the launcher needs to parse `"hello world"` as a variable and pass it to the base64 plugin.
- [ ] **Rich preview panels:** If a user selects a result, show a preview on the right side. This could render Markdown, show a JSON tree, or display the current status of a local server before you run the command.
- [ ] **Clipboard interaction:** The ability for plugins to read from and write directly to the system clipboard (e.g., typing `> uuid` automatically copies the new UUID to your clipboard).
- [ ] **File system indexing (optional but useful):** Hooking into the Windows Search Index or using "Everything" (Voidtools) via CLI so you can quickly search for local files alongside your custom commands.

### Phase 3: Advanced Integrations & Extensibility

- [ ] **"Drop-in" plugin folder:** Instead of hardcoding plugins, the launcher scans a specific directory (`~/.config/keydeck/plugins`) on startup. Any folder with a `manifest.json` and an executable script (`.js`, `.py`, `.exe`) is automatically loaded.
- [ ] **Settings GUI:** A dedicated window to remap the global hotkey, toggle specific plugins on/off, and manage API keys for integrations.
- [ ] **System tray icon:** A small icon in the Windows taskbar to manually open settings, check for updates, or exit the application completely.
