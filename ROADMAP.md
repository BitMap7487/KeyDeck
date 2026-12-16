# Roadmap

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

- [x] **Must: Plugin SDK (first cut).** A small helper plugins can import: arguments, logging, returning a result, and **clipboard read/write**. Clipboard is the most basic primitive (`uuid` copying a new UUID), so it ships with the SDK rather than as a separate feature.
- [x] **Must: Declared arguments.** Plugins describe their arguments (`name`, `type`, `optional`) so the UI shows a hint like `base64 <text>`.
- [x] **Should: Quick answers.** Inline math and unit conversion as a result row you can copy with `Enter`. Timezones are left for later: they need a timezone database.
- [x] **Should: Quicklinks and web search.** `g query`, `yt query`, and custom URL templates with `{query}`. Cheap to build and used constantly.
- [x] **Should: Result actions.** `Tab` or `Ctrl+K` opens a secondary action menu (copy output, run as admin, reveal in Explorer).
- [ ] **Could: Plugin scaffolding.** `keydeck new plugin` and a dev mode that shows plugin console output in the UI.

### v0.3 "Shareable": other people can install it

**Goal:** someone who is not you can install KeyDeck without Rust or Node toolchain knowledge, and it keeps itself up to date.

**Sprint 5: Packaging**

- [ ] **Must: Installer and portable `.exe`.** Produced by `tauri build` in CI, with a versioned release.
- [x] **Must: Decide on the Node.js dependency.** Decided: the installer bundles the current Node.js LTS, which is used only when no Node.js is installed. Plugins and the SDK stay exactly as they are. Deno or Bun would be just as big and less compatible, and an engine inside Rust would take away what plugins need (files, processes).
- [x] **Should: Auto-update** through the Tauri updater. Releases come from the Release workflow (push a `v*` tag); installed copies check `latest.json` of the newest release, signed with the update key.
- [x] **Should: Settings GUI.** A settings window (hotkey, plugins on or off, aliases, quicklinks, hidden apps, launch at login, update check) and a quick panel on the tray icon. Both save to the config file from Sprint 2.

**Sprint 6: Safe plugins and speed**

- [x] **Should: Plugin permissions.** Plugins declare what they need (`shell`, `files`, `network`, `clipboard`) and you approve it before the first run, and again only when a plugin asks for more. Node.js's permission model holds them to it, and loading the list runs every plugin with no permissions. Plugins without a list ask for full access, so existing ones keep working. Limits: `shell` is as good as full access, network can only be blocked from Node.js 25, and Node.js calls this a seat belt, not a sandbox for hostile code.
- [ ] **Should: Warm Node process.** Keep a long-lived worker so a run does not pay Node startup (roughly 50-100 ms). Measure first, and only do this if latency is actually noticeable.
- [ ] **Should: Persistent plugin state.** A per-plugin key-value store, with secrets and API keys kept in the Windows Credential Manager.
- [x] **Should: File search.** `f <name>`, with a "Search files for" row under every search. Everything (Voidtools) through `es.exe` when it is installed and running, the Windows Search index otherwise.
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
