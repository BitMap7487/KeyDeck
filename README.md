<p align="center">
  <img src="assets/demo.svg" width="848" alt="KeyDeck, a keyboard launcher for Windows: press Alt + Space, type, run. A pixel art dachshund sits on the launcher.">
</p>

> [!IMPORTANT]
> KeyDeck is a keyboard launcher for Windows, built with Rust, Tauri, React and TypeScript. Get the installer from the [latest release](https://github.com/BitMap7487/KeyDeck/releases/latest); after that, KeyDeck updates itself.

## <img src="assets/title-features.svg" width="848" alt="Features">

<img src="assets/features.svg" width="848" alt="Fuzzy search: Type dckr rstrt, get docker restart. Apps and programs: Start Menu, Store apps and everything on PATH. Learns your habits: What you use often and recently moves up. Aliases and history: Make dr mean docker restart. Press Up to recall. Drop-in plugins: One .js file in a folder. No registration step. Stays out of the way: Tray icon, small notifications, launch at login.">

<details>
<summary>All features in detail</summary>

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
- **Built-in commands:** KeyDeck's own tray actions are also in the launcher: `config` (open config file), `alias` (add an alias), `unalias` (remove one), `aliases` (list them), `reload`, `refresh` (rescan apps now), `clear` (clear history and frequently used), `plugins` (open plugins folder), `logs`, `welcome` (the welcome tour), `autostart` (toggle launch at login) and `quit`. They match whole words only (`conf` finds `config`, `chrome` does not) and always rank above plugins and apps. They are not remembered in history, so `!!` never repeats `quit`
- Result list that grows the window downward, with `Up`/`Down` to select and `Enter` to run
- `Enter` closes the launcher instantly and runs the plugin in the background; whatever it prints and returns is logged
- Plugins are plain Node.js files, auto-loaded from a folder: no registration step. New and edited plugins are picked up automatically, even while the launcher is open
- **Settings window:** change the hotkey (click Change and press the keys), switch plugins on or off, edit aliases, quicklinks and hidden apps, and turn launch at login, programs on `PATH`, file search and the update check on or off. Open it from the tray menu, the tray panel or by typing `settings`. Changes are saved to `config.json` right away
- **Tray panel:** left-click the tray icon for the quick switches, the hotkey, links into the settings window, Check for updates and Quit. Right-click still shows the tray menu with Open KeyDeck, hotkey status, Settings, Welcome tour, Open plugins folder, View logs and Quit
- **Welcome tour:** the very first start opens a short tour: the hotkey (change it right there), the tray icon, plugins and settings. It shows once; open it again from the tray menu (Welcome tour) or by typing `welcome`
- **Updates:** KeyDeck looks for a newer release when it starts and says so; Check for updates (tray, panel, settings or `update` in the launcher) installs it and restarts
- After a plugin runs, a small notification in the bottom-right corner shows its output or why it failed, with a Copy button. Up to three notifications stack, newest at the bottom, each with its own timer; a fourth pushes the oldest out. They never take focus, and plugins that return nothing stay quiet
- If `Alt + Space` cannot be registered (another program owns it), the tray menu and a notification say so, and the log has the reason
- Settings live in `%APPDATA%\KeyDeck\config.json`, created on first start. `hotkey` rebinds the shortcut (for example `"Ctrl+Shift+K"`); the tray has Open config file and Reload config
- **Launch at login** is a check item in the tray menu (it adds or removes KeyDeck in the Windows startup list). In `tauri dev` it registers the debug build, so switch it off again when you are done
- **Node.js included:** the installer ships its own Node.js, used only when none is installed on your `PATH`. If there is none at all (the portable `KeyDeck.exe`), the launcher shows a help panel with a **Get Node.js** button and **Check again**, which reloads the plugins without a restart. On the very first start a short tip says what to try
- The launcher opens centered on the monitor that has the mouse cursor, at the same size on every screen
- Only one instance runs: starting KeyDeck again opens the launcher of the running one
- Arguments after the trigger are passed to the plugin: `echo hello "big world"` runs `echo` with `["hello", "big world"]`. Plugins that declare their arguments show a hint while you type (`base64 <text>`)
- **Quick answers:** sums (`12 * (3 + 4)`, `2^10`) and unit conversions (`10 km to mi`, `100 c to f`, `1 gib to mb`) are answered on top of the list. `Enter` copies the answer
- **Quicklinks:** `g cats` searches Google, and `ddg`, `yt`, `wiki` and `gh` work the same way. Add your own in `config.json`
- **File search:** `f roadmap` finds files and folders by name; `Enter` opens one, and files you open often rank higher. Every other search ends with a **Search files for “…”** row that switches to `f`. It uses [Everything](https://www.voidtools.com) when its command-line tool `es.exe` is on your `PATH` or in Everything's folder and Everything is running (every file on your drives), and otherwise the Windows Search index (the folders Windows indexes, by default your user folders), through a hidden PowerShell process that closes after five idle minutes. With file search on, `f` is no longer free as an alias or plugin trigger; switch it off in the settings or with `fileSearch` in `config.json`
- **Actions:** `Tab` (or `Ctrl + K`) opens a menu for the selected result: run a plugin and copy its output, show a plugin, app or file in Explorer, run an app as administrator, copy a quicklink or a file's path

</details>

## <img src="assets/title-plugins.svg" width="848" alt="Plugins">

**Write one in a minute.**

Drop a `.js` file in `%APPDATA%\KeyDeck\plugins` and it shows up, even while the launcher is open.

```js
const keydeck = require('keydeck');

module.exports = {
    trigger: 'base64',
    title: 'Base64 encode',
    args: ['text'],
    permissions: [],

    execute: async (args, { text }) => {
        keydeck.clipboard.write(Buffer.from(text).toString('base64'));
        return keydeck.ok('Copied to the clipboard');
    },
};
```

> [!WARNING]
> A plugin can only do what its `permissions` list asks for, and you approve that before its first run. That keeps plugins from overstepping by mistake, but it is not a sandbox for code you do not trust: `shell` is as good as full access. The starter `docker restart` plugin restarts **every running container** on your machine.

<details>
<summary>How plugins work</summary>

A plugin is one `.js` file (or a folder with an `index.js`) in the plugins folder. It describes itself and exports an async `execute`, so there is nothing to register:

- **Folder:** `%APPDATA%\KeyDeck\plugins`. It is created on first launch and filled with a few starter plugins (including one, `plugins`, that opens the folder). Set `KEYDECK_PLUGINS_DIR` to use a different one. An existing folder is never overwritten.
- **Loading:** every `.js`, `.cjs` and `.mjs` file is loaded (CommonJS and ES modules both work). Files starting with `.` or `_` are skipped, so `_helpers.js` is a safe place for shared code. A plugin that is broken or missing `trigger`/`execute` is reported in the launcher and the rest keep working.
- **`trigger`** is what you type to run it. A trigger of two words like `docker restart` is matched as a whole, anything typed after it becomes `args`. `title` and `description` are shown in the result list.
- **Arguments** are split on spaces, and quotes keep words together. They arrive as a list in `execute(args)`.
- **Declared arguments** (optional): `args: ['text', { name: 'count', type: 'number', optional: true }, { name: 'words', rest: true }]`. The launcher shows them as a hint (`<text> [count] <words...>`), KeyDeck checks them before the plugin runs (a missing argument or a number that is not a number gives a usage message), and `execute(args, input)` gets them by name in `input`, with numbers converted and a `rest` argument as a list.
- **Permissions:** `permissions: ['shell', 'files', 'network', 'clipboard']` says what the plugin needs. With none of them (`permissions: []`) it can read its own folder and nothing else, which is enough for plugins that work with what you type. `shell` lets it start programs (and with that, do anything you can), `files` lets it read and change files anywhere, `network` lets it use the internet, and `clipboard` hands it what you copied last (`await clipboard.read()`). The first time you run a plugin that asks for something, the launcher shows what and asks you to allow it; it asks again only if the plugin asks for more later. A plugin with no `permissions` list at all asks for full access. The starter plugins are allowed as long as they are unchanged. The settings window shows what each plugin asks for, and **Revoke** takes an approval back. Trying something that was not asked for fails with a message that says which permission is missing.
- **How it is enforced:** plugins run with the [Node.js permission model](https://nodejs.org/api/permissions.html) (`--permission`), which needs Node.js 22.13 or later; with an older one the launcher says so and plugins run with full access. Network access can only be blocked by Node.js 25 and later; with an older one `network` is asked for and shown but not enforced. The Node.js the installer bundles is new enough for both. Loading the plugin list runs every plugin's top-level code with no permissions at all, so do the real work inside `execute`.
- **Result:** `execute` returns `{ success, output }` (or just a value). It is logged and shown in the notification; `success: false` or a thrown error is shown as a failure. Return `copy: 'text'` to put text on the clipboard.
- **SDK:** `require('keydeck')` (or `import keydeck from 'keydeck'`) gives `ok(output)` and `fail(error)` to build a result, `log` and `warn`, `clipboard.write(text)` (set when the plugin is done) and `await clipboard.read()` (needs `clipboard`), and `pluginsDir`. It is written next to the plugins folder on every start.
- **Environment:** plugins run in the background with no window. `process.env.KEYDECK_PLUGINS_DIR` is set to the plugins folder.
- **Logs:** Rust and plugin output is written to the terminal in `tauri dev`, and to `%LOCALAPPDATA%\com.keydeck.app\logs\KeyDeck.log`.
- **Node.js:** plugins run with the [Node.js](https://nodejs.org) installed on your `PATH`, or else with the one the installer puts in `node\` next to `KeyDeck.exe` (the current LTS at build time, with its license). The bundled one is also used when the installed one is too old to hold plugins to their permissions. The portable `KeyDeck.exe` has none, so it needs Node.js installed; the launcher explains how.
- The starter `docker restart` plugin restarts **every running container** on your machine.

</details>

## <img src="assets/title-run.svg" width="848" alt="Run it">

You need [Node.js](https://nodejs.org), [Rust](https://rustup.rs) (stable), Visual Studio 2022 or Build Tools with **Desktop development with C++** and a Windows SDK, and WebView2 (included in Windows 11).

```bash
npm install
npm run tauri dev
```

Test with `cargo test` in `src-tauri`, build with `npm run tauri build`. To bundle Node.js like the GitHub build does, put `node.exe` and its `LICENSE` in `src-tauri/node/` and add `--config src-tauri/tauri.node.conf.json`.

<details>
<summary>Configuration</summary>

`%APPDATA%\KeyDeck\config.json` is created with the defaults the first time KeyDeck starts (set `KEYDECK_CONFIG` to use another path). Every key is optional.

```json
{
  "hotkey": "Alt+Space",
  "aliases": {
    "dr": "docker restart",
    "np": "notepad"
  },
  "pathPrograms": true,
  "hide": ["git-*"],
  "quicklinks": {
    "g": "https://www.google.com/search?q={query}",
    "mail": "https://outlook.live.com/mail/"
  },
  "disabledPlugins": ["echo"],
  "checkUpdates": true
}
```

- **`hotkey`:** the global shortcut that opens the launcher, such as `Alt+Space` or `Ctrl+Shift+K`. It needs at least one modifier. An invalid value falls back to `Alt+Space` and says so.
- **`aliases`:** short names for longer commands. With `"dr": "docker restart"`, typing `dr web` runs `docker restart web`. Only the first word is replaced, ignoring case, and a name must be a single word. Command history keeps what you typed (`dr web`). The built-in `alias <name> <command>` command writes the alias into `config.json` for you (keeping everything else in the file) and applies it at once.
- **`pathPrograms`:** set to `false` to leave programs found on `PATH` (`git`, `ping`, ...) out of the results entirely. Default `true`.
- **`hide`:** names of apps and programs to never show, not case-sensitive. `*` matches any run of characters and `?` one character, so `"git-*"` hides `git-gui` and `git-lfs`, and `"Discord"` hides exactly that app. Plugins and KeyDeck's own commands are never hidden.
- **`quicklinks`:** a keyword and the URL it opens. `{query}` is replaced by what you type after the keyword (`g cats`), and a URL without it is a bookmark. Typing only the keyword of a search opens the site. Your list replaces the default one (`g`, `ddg`, `yt`, `wiki`, `gh`), so copy the ones you want to keep. A keyword must be a single word and the URL must start with `https://` or `http://`.
- **`disabledPlugins`:** triggers of plugins that stay in the folder but never show up. The settings window fills this in when you switch a plugin off.
- **`checkUpdates`:** set to `false` to stop KeyDeck looking for a newer version when it starts. Default `true`.
- **`fileSearch`:** set to `false` to turn off `f <name>` and the **Search files for** row. Default `true`.
- The log shows the hotkey and the number of aliases loaded at startup, and **Reload config** shows them in a notification. Use **Reload config** in the tray menu to apply changes without restarting. A broken file never stops KeyDeck from starting; it falls back to the defaults and shows what is wrong.

</details>

## <img src="assets/title-roadmap.svg" width="848" alt="Roadmap">

<img src="assets/roadmap.svg" width="848" alt="v0.1 Trustworthy: 9 of 9 done. v0.2 Daily driver: 9 of 10 done. v0.3 Shareable: 4 of 9 done.">

[Full roadmap](ROADMAP.md)

## <img src="assets/title-license.svg" width="848" alt="License">

[MIT](LICENSE)

<p align="center">
  <a href="https://github.com/BitMap7487"><img src="assets/footer.svg" width="360" alt="More on my profile"></a>
</p>
