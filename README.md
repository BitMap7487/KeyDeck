# KeyDeck

A global keystroke launcher for Windows, in the spirit of Spotlight and PowerToys Run. Press `Alt + Space` anywhere, type, and run.

**Stack:** Rust + Tauri v2, Vite + React + TypeScript, Tailwind CSS, `tauri-plugin-global-shortcut`.

## Current prototype

- Frameless, transparent, always-on-top window that starts hidden
- `Alt + Space` toggles the window; the toggle runs entirely in the Rust backend for low latency
- Window hides automatically when it loses focus
- Search input is focused as soon as the window appears
- `Esc` hides the window
- Fuzzy search (Rust, [`nucleo-matcher`](https://crates.io/crates/nucleo-matcher)) over your plugins, so `dckr rstrt` finds `docker restart`
- Result list that grows the window downward, with `Up`/`Down` to select and `Enter` to run
- `Enter` closes the launcher instantly and runs the plugin in the background; whatever it prints and returns is logged
- Plugins are plain Node.js files, auto-loaded from a folder: no registration step. New and edited plugins are picked up the next time the launcher opens
- Arguments after the trigger are passed to the plugin: `echo hello "big world"` runs `echo` with `["hello", "big world"]`

## Writing plugins

A plugin is one `.js` file (or a folder with an `index.js`) in the plugins folder. It describes itself and exports an async `execute`, so there is nothing to register:

```js
module.exports = {
    trigger: 'echo',
    title: 'Echo Command',
    description: 'Returns whatever text you type after the trigger',

    execute: async (args) => {
        const input = args.join(' ');
        console.log(`Executing echo: ${input}`);

        return {
            success: true,
            output: input
        };
    }
};
```

- **Folder:** `%APPDATA%\KeyDeck\plugins`. It is created on first launch and filled with a few starter plugins (including one, `plugins`, that opens the folder). Set `KEYDECK_PLUGINS_DIR` to use a different one. An existing folder is never overwritten.
- **Loading:** every `.js`, `.cjs` and `.mjs` file is loaded (CommonJS and ES modules both work). Files starting with `.` or `_` are skipped, so `_helpers.js` is a safe place for shared code. A plugin that is broken or missing `trigger`/`execute` is reported in the launcher and the rest keep working.
- **`trigger`** is what you type to run it. A trigger of two words like `docker restart` is matched as a whole, anything typed after it becomes `args`. `title` and `description` are shown in the result list.
- **Arguments** are split on spaces, and quotes keep words together.
- **Result:** `execute` returns `{ success, output }` (or just a value). For now it is only logged; `success: false` is logged as a failure. A thrown error is logged too.
- **Environment:** plugins run in the background with no window. `process.env.KEYDECK_PLUGINS_DIR` is set to the plugins folder.
- **Logs:** Rust and plugin output is written to the terminal in `tauri dev`, and to `%LOCALAPPDATA%\com.keydeck.app\logs\KeyDeck.log`.
- **Requires [Node.js](https://nodejs.org)** on your `PATH`. If it is missing, the launcher says so.
- The starter `docker restart` plugin restarts **every running container** on your machine.

## Getting started

### Prerequisites

- [Node.js](https://nodejs.org) and npm (Node is also needed at runtime to run plugins)
- [Rust](https://rustup.rs) (stable)
- Visual Studio 2022 (or Build Tools) with the **Desktop development with C++** workload and a Windows SDK
- WebView2 runtime (included with Windows 11)

### Run

```bash
npm install
npm run tauri dev
```

### Test

```bash
cd src-tauri
cargo test
```

### Build

```bash
npm run tauri build
```

## Roadmap

### Phase 1: The Core Experience (Must Haves)

- [x] **Fuzzy searching engine:** Exact matches are frustrating. You need a fast fuzzy search (like Fuse.js or a Rust equivalent like `nucleo`) so typing `dckr rstrt` still finds `docker restart`.
- [x] **The result list UI:** The text box needs to expand downward to show a scrollable list of results. You'll need keyboard navigation (`Up`/`Down` arrows to select, `Enter` to execute).
- [x] **Plugin registration system:** A way for the app to know what commands exist. Initially, this could just be a hardcoded array of JSON objects containing a `trigger` keyword, a `title`, and a `script_path`.
- [x] **Asynchronous execution:** When you hit enter on a command like `> docker restart`, the UI should close instantly while the script runs in the background. You don't want the launcher hanging while it waits for a process to finish.

### Phase 2: Workflow & Automation (The Good Stuff)

- [x] **Argument parsing:** Allowing commands to take dynamic inputs. For example, if you type `> base64 "hello world"`, the launcher needs to parse `"hello world"` as a variable and pass it to the base64 plugin.
- [ ] **Rich preview panels:** If a user selects a result, show a preview on the right side. This could render Markdown, show a JSON tree, or display the current status of a local server before you run the command.
- [ ] **Clipboard interaction:** The ability for plugins to read from and write directly to the system clipboard (e.g., typing `> uuid` automatically copies the new UUID to your clipboard).
- [ ] **File system indexing (optional but useful):** Hooking into the Windows Search Index or using "Everything" (Voidtools) via CLI so you can quickly search for local files alongside your custom commands.

### Phase 3: Advanced Integrations & Extensibility

- [x] **"Drop-in" plugin folder:** Instead of hardcoding plugins, the launcher scans a specific directory (`%APPDATA%\KeyDeck\plugins`) and loads every plugin automatically. Plugins describe themselves (`trigger`, `title`, `description`, `execute`), so no `manifest.json` is needed. Currently Node.js (`.js`, `.cjs`, `.mjs`) only.
- [ ] **Python and executable plugins:** Load `.py` plugins the same way (module-level `trigger`/`title`/`description` and an `execute(args)`), and standalone `.exe` plugins.
- [ ] **Plugin SDK:** A small helper library plugins can import for common things: reading arguments, the clipboard, showing a result or preview, logging.
- [ ] **Packaging and install location:** Ship KeyDeck as an installer or portable `.exe`, with an easy way to open the plugins folder from the tray icon, and a decision on whether to bundle Node.js or require it.
- [ ] **Show plugin output:** Surface `output` and failures in the launcher (toast, clipboard or preview) instead of only logging them.
- [ ] **Settings GUI:** A dedicated window to remap the global hotkey, toggle specific plugins on/off, and manage API keys for integrations.
- [ ] **System tray icon:** A small icon in the Windows taskbar to manually open settings, check for updates, or exit the application completely.
