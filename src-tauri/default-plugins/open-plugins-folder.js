const { spawn } = require('node:child_process');

module.exports = {
    trigger: 'plugins',
    title: 'Open plugins folder',
    description: 'Show the folder KeyDeck loads commands from',
    permissions: ['shell'],

    execute: async () => {
        // KeyDeck passes its plugins folder to every plugin.
        const dir = process.env.KEYDECK_PLUGINS_DIR;
        spawn('explorer.exe', [dir], { detached: true, stdio: 'ignore' }).unref();
        return { success: true, output: dir };
    }
};
