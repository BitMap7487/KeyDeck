# KeyDeck

A global keystroke launcher for Windows, in the spirit of Spotlight and PowerToys Run. Press `Alt + Space` anywhere, type, and run.

**Stack:** Rust + Tauri v2, Vite + React + TypeScript, Tailwind CSS, `tauri-plugin-global-shortcut`.

## Current prototype

- Frameless, transparent, always-on-top window that starts hidden
- `Alt + Space` toggles the window; the toggle runs entirely in the Rust backend for low latency
- Window hides automatically when it loses focus
- Search input is focused as soon as the window appears
- `Esc` hides the window
- Fuzzy search (Rust, [`nucleo-matcher`](https://crates.io/crates/nucleo-matcher)) over your plugins, apps and programs, so `dckr rstrt` finds `docker restart`
- **App launcher:** Start Menu shortcuts, Microsoft Store apps and programs on `PATH` show up next to your plugins (`chrome`, `calc`, `vs code`). Programs on `PATH` take arguments (`code .`, `git status`) and rank below apps and plugins on equal matches, and at most three are listed per search (turn them off or hide some in `config.json`). The list is built in the background at startup and refreshed every 10 minutes or so
- **Frecency:** results you pick often and recently rank higher (picks fade with a 14-day half-life), and an empty box shows your top picks. Usage is kept in `%APPDATA%\KeyDeck\state.json`
- **Command history:** `Up` in an empty box recalls the last command you ran, and `Up`/`Down` walk through older and newer ones. Typing `!!` offers to rerun the last command (press `Enter`)
- **Aliases:** define short names for commands in `config.json` (`"dr": "docker restart"`), or manage them from the launcher: `alias dr docker restart` adds one and `unalias dr` removes it. Type `aliases` to list them (add words to narrow the list); pressing `Enter` on one runs it. If a new alias has the same name as a plugin, app or program, the confirmation warns that it now hides it
- **Built-in commands:** KeyDeck's own tray actions are also in the launcher: `config` (open config file), `alias` (add an alias), `unalias` (remove one), `aliases` (list them), `reload`, `refresh` (rescan apps now), `clear` (clear history and frequently used), `plugins` (open plugins folder), `logs`, `autostart` (toggle launch at login) and `quit`. They match whole words only (`conf` finds `config`, `chrome` does not) and always rank above plugins and apps. They are not remembered in history, so `!!` never repeats `quit`
- Result list that grows the window downward, with `Up`/`Down` to select and `Enter` to run
- `Enter` closes the launcher instantly and runs the plugin in the background; whatever it prints and returns is logged
- Plugins are plain Node.js files, auto-loaded from a folder: no registration step. New and edited plugins are picked up automatically, even while the launcher is open
- System tray icon with Open KeyDeck, hotkey status, Open plugins folder, View logs and Quit. Left-click opens the launcher
- After a plugin runs, a small notification in the bottom-right corner shows its output or why it failed, with a Copy button. Up to three notifications stack, newest at the bottom, each with its own timer; a fourth pushes the oldest out. They never take focus, and plugins that return nothing stay quiet
- If `Alt + Space` cannot be registered (another program owns it), the tray menu and a notification say so, and the log has the reason
- Settings live in `%APPDATA%\KeyDeck\config.json`, created on first start. `hotkey` rebinds the shortcut (for example `"Ctrl+Shift+K"`); the tray has Open config file and Reload config
- **Launch at login** is a check item in the tray menu (it adds or removes KeyDeck in the Windows startup list). In `tauri dev` it registers the debug build, so switch it off again when you are done
- If Node.js is missing, the launcher shows a help panel with a **Get Node.js** button and **Check again**, which reloads the plugins without a restart. On the very first start a short tip says what to try
- The launcher opens centered on the monitor that has the mouse cursor, at the same size on every screen
- Only one instance runs: starting KeyDeck again opens the launcher of the running one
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
- **Result:** `execute` returns `{ success, output }` (or just a value). It is logged and shown in the notification; `success: false` or a thrown error is shown as a failure.
- **Environment:** plugins run in the background with no window. `process.env.KEYDECK_PLUGINS_DIR` is set to the plugins folder.
- **Logs:** Rust and plugin output is written to the terminal in `tauri dev`, and to `%LOCALAPPDATA%\com.keydeck.app\logs\KeyDeck.log`.
- **Requires [Node.js](https://nodejs.org)** on your `PATH`. If it is missing, the launcher explains how to fix it.
- The starter `docker restart` plugin restarts **every running container** on your machine.

## Configuration

`%APPDATA%\KeyDeck\config.json` is created with the defaults the first time KeyDeck starts (set `KEYDECK_CONFIG` to use another path). Every key is optional.

```json
{
  "hotkey": "Alt+Space",
  "aliases": {
    "dr": "docker restart",
    "np": "notepad"
  },
  "pathPrograms": true,
  "hide": ["git-*"]
}
```

- **`hotkey`:** the global shortcut that opens the launcher, such as `Alt+Space` or `Ctrl+Shift+K`. It needs at least one modifier. An invalid value falls back to `Alt+Space` and says so.
- **`aliases`:** short names for longer commands. With `"dr": "docker restart"`, typing `dr web` runs `docker restart web`. Only the first word is replaced, ignoring case, and a name must be a single word. Command history keeps what you typed (`dr web`). The built-in `alias <name> <command>` command writes the alias into `config.json` for you (keeping everything else in the file) and applies it at once.
- **`pathPrograms`:** set to `false` to leave programs found on `PATH` (`git`, `ping`, ...) out of the results entirely. Default `true`.
- **`hide`:** names of apps and programs to never show, not case-sensitive. `*` matches any run of characters and `?` one character, so `"git-*"` hides `git-gui` and `git-lfs`, and `"Discord"` hides exactly that app. Plugins and KeyDeck's own commands are never hidden.
- The log shows the hotkey and the number of aliases loaded at startup, and **Reload config** shows them in a notification. Use **Reload config** in the tray menu to apply changes without restarting. A broken file never stops KeyDeck from starting; it falls back to the defaults and shows what is wrong.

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

The roadmap is prioritised with [MoSCoW](https://en.wikipedia.org/wiki/MoSCoW_method) and cut into small sprints. The question for each item is "does this make KeyDeck something I would use every day, and can I trust it?", not "is it cool?".

- **Must:** without it the release is not worth shipping.
- **Should:** important and next in line, but the release still works without it.
- **Could:** nice to have. Only picked up when it is cheap or something else needs it.
- **Won't (yet):** deliberately parked, so it stops competing for attention. Revisit after v1.0.

How to read it: the **Done** section is what exists today. Each release has a goal, and each sprint inside it is roughly a week of work. Within a release, anything that is not a Must can slip to the next one.

### Done

- [x] **Global hotkey and window:** `Alt + Space` toggle in Rust, frameless always-on-top window, hides on blur and `Esc`.
- [x] **Fuzzy search:** `nucleo-matcher` in Rust, so `dckr rstrt` finds `docker restart`.
- [x] **Result list UI:** The window grows downward, `Up`/`Down` to select, `Enter` to run.
- [x] **Asynchronous execution:** `Enter` closes the launcher instantly and the plugin runs in the background.
- [x] **Drop-in plugin folder:** Plugins describe themselves (`trigger`, `title`, `description`, `execute`) and are auto-loaded from `%APPDATA%\KeyDeck\plugins`. No manifest. Node.js only (`.js`, `.cjs`, `.mjs`).
- [x] **Argument parsing:** Quoted arguments are split and passed to `execute`.
- [x] **Starter plugins and logging:** A few default plugins are seeded on first run, and broken plugins are reported without taking the rest down.

### v0.1 "Trustworthy": it is safe to leave running

**Goal:** KeyDeck can run in the background all day. You can tell what it did, and you can always quit it. Right now there is no tray icon, so the only way to exit is Task Manager, and a failed run is invisible.

**Sprint 1: Feedback and lifecycle**

- [x] **Must: System tray icon.** Open the launcher, open the plugins folder, view logs, and **Quit**. Without this the app cannot be exited cleanly.
- [x] **Must: Show plugin output and failures.** Surface `output` and errors as a toast near the tray or the launcher location, with a way to copy the text. This is the biggest usability gap: `Enter` currently gives zero feedback.
- [x] **Must: Hotkey conflict handling.** `Alt + Space` collides with the Windows system menu and other tools. If registration fails, say so in the tray and the log instead of failing silently.
- [x] **Must: Single instance.** A second launch focuses the running instance instead of starting a duplicate that fights over the hotkey.

**Sprint 2: Configuration and first run**

- [x] **Must: Config file with a rebindable hotkey.** A plain `config.json` in `%APPDATA%\KeyDeck` is enough. A GUI comes later.
- [x] **Must: Launch at login,** toggled from the tray.
- [x] **Must: Clear first-run and missing-Node experience.** If Node.js is not found, the launcher shows how to fix it, rather than only logging.
- [x] **Should: Hot reload of plugins.** Watch the plugins folder instead of re-scanning on every open. Not needed for correctness, but it makes writing plugins much nicer.
- [x] **Could: Multi-monitor placement.** Open on the monitor with the cursor and handle DPI scaling.

### v0.2 "Daily driver": it replaces the Start menu

**Goal:** you stop opening the Start menu. Launching apps and repeating common actions is faster in KeyDeck.

**Sprint 3: Finding things**

- [x] **Must: App launcher.** Index Start Menu shortcuts, UWP apps and `PATH` executables as built-in results. Without this KeyDeck only knows the commands you wrote yourself.
- [x] **Must: Frecency ranking.** Boost results you pick often or recently, and show your top picks when the query is empty. This matters more than any single feature once there are hundreds of results.
- [x] **Should: Command history.** `Up` in an empty box recalls the last query, and `!!` reruns the last command.
- [x] **Should: Aliases.** User-defined shortcuts in the config, such as `dr` for `docker restart`.

**Sprint 4: Plugins get capable**

- [ ] **Must: Plugin SDK (first cut).** A small helper plugins can import: arguments, logging, returning a result, and **clipboard read/write**. Clipboard is the most basic primitive (`uuid` copying a new UUID), so it ships with the SDK rather than as a separate feature.
- [ ] **Must: Declared arguments.** Plugins describe their arguments (`name`, `type`, `optional`) so the UI shows a hint like `base64 <text>`.
- [ ] **Should: Quick answers.** Inline math, unit conversion and timezones as a result row you can copy with `Enter`.
- [ ] **Should: Quicklinks and web search.** `g query`, `yt query`, and custom URL templates with `{query}`. Cheap to build and used constantly.
- [ ] **Should: Result actions.** `Tab` or `Ctrl+K` opens a secondary action menu (copy output, run as admin, reveal in Explorer).
- [ ] **Could: Plugin scaffolding.** `keydeck new plugin` and a dev mode that shows plugin console output in the UI.

### v0.3 "Shareable": other people can install it

**Goal:** someone who is not you can install KeyDeck without Rust or Node toolchain knowledge, and it keeps itself up to date.

**Sprint 5: Packaging**

- [ ] **Must: Installer and portable `.exe`.** Produced by `tauri build` in CI, with a versioned release.
- [ ] **Must: Decide on the Node.js dependency.** Either bundle a Node binary or move to a single-binary runtime such as Deno or Bun. Requiring a separate Node install is the most likely first-run failure for anyone else.
- [ ] **Should: Auto-update** through the Tauri updater.
- [ ] **Should: Settings GUI.** Hotkey, enable/disable individual plugins, launch at login. Builds on the config file from Sprint 2.

**Sprint 6: Safe plugins and speed**

- [ ] **Should: Plugin permissions.** Plugins declare what they need (network, filesystem, shell), and the user is told before a new plugin runs. Plugins currently run with full user rights, so this has to land before any plugin sharing.
- [ ] **Should: Warm Node process.** Keep a long-lived worker so a run does not pay Node startup (roughly 50-100 ms). Measure first, and only do this if latency is actually noticeable.
- [ ] **Should: Persistent plugin state.** A per-plugin key-value store, with secrets and API keys kept in the Windows Credential Manager.
- [ ] **Should: File search.** Windows Search Index, or "Everything" (Voidtools) via CLI, alongside commands.
- [ ] **Could: Plugin install.** `keydeck install <git-url>` for one-command install and update. Depends on permissions being in place.

### v0.4 "Polish and reach": nice things once the base is solid

**Goal:** make it feel good and extend what plugins can do. Everything here is Could, picked up by value and effort.

- [ ] **Could: Interactive (drill-down) plugins.** `execute` returns a list that becomes the next result list, e.g. `kill <process>` or `git branch`. A big change to the plugin API, so it comes after the SDK is stable.
- [ ] **Could: Live results as you type.** A debounced plugin-side `search(query)` hook.
- [ ] **Could: Rich preview panels.** Markdown, JSON tree or live status shown to the right of the selected result. Depends on interactive plugins.
- [ ] **Could: Theming.** User themes, a light mode, and an optional blur or acrylic backdrop.
- [ ] **Could: Accessibility.** Screen-reader labels on the result list and a high-contrast mode. Move this up if anyone needs it.
- [ ] **Could: Python and executable plugins.** `.py` plugins loaded the same way, and standalone `.exe` plugins.
- [ ] **Could: Progress for long-running tasks.** A status strip or tray badge for running jobs, with cancel.
- [ ] **Could: Dev tools pack.** UUID, base64, hash, JWT decode, JSON format and timestamp conversion, shipped as plugins.
- [ ] **Could: System commands.** Lock, sleep, toggle Wi-Fi or Bluetooth, empty the recycle bin (with confirmation), volume and brightness.
- [ ] **Could: Window switcher.** A `win <name>` command to focus or snap windows.
- [ ] **Could: Snippets and text expansion.** Type `;sig` to paste a stored snippet.
- [ ] **Could: Clipboard history.** A searchable history, including images. Needs a decision on privacy (what is never stored).

### Won't (yet): parked until after v1.0

These are good ideas that would pull focus from getting the core right. Each one needs a clear reason to move out of this list.

- **Plugin store and marketplace:** needs a user base and a trust model first.
- **AI plugin** (natural language to command, "ask Claude"): a plugin, not core. It can be built on the SDK and secret storage once those exist.
- **Workflows** (chaining plugins): wait until interactive plugins show what chaining should look like.
- **Scheduler:** KeyDeck is a launcher, not a task runner, and Windows Task Scheduler already exists.
- **Cloud and CI integrations** (GitHub, kubectl, SSH hosts): ideal community plugins.
- **Deep links** (`keydeck://run?cmd=...`): revisit when a concrete integration needs it.
- **Notes, todos, emoji and color pickers, password-manager bridge:** separate tools that already do this well.
- **macOS and Linux:** the plugin runner is portable, but the shell, tray and app indexing are Windows-specific.

### Why this order

1. **Trust before features.** A launcher that cannot be quit, hides failures, or silently loses its hotkey gets uninstalled. That is v0.1.
2. **Replace the habit, not the tool.** App launching and frecency are what move you off the Start menu. Custom plugins alone do not. That is v0.2.
3. **SDK before bigger plugin features.** Drill-down, previews and live search all change the plugin API. Settle the basics (arguments, clipboard, results) first so those changes are additive.
4. **Permissions before sharing.** Plugin install and any store should not exist while plugins run unrestricted.
5. **Measure before optimising.** The warm Node process is only worth its complexity if startup latency is actually felt.

### Moved from the old roadmap

- Show plugin output, system tray and the hotkey remap went from the last phase to **v0.1 Must**, because the app is not usable day to day without them.
- Clipboard interaction was folded into the **Plugin SDK**, since it is an SDK primitive.
- Rich previews and Python/exe plugins moved from "Good Stuff" to **v0.4 Could**: valuable, but they depend on a settled plugin API.
- File system indexing moved to **v0.3 Should**, after the app launcher covers the more common need.
