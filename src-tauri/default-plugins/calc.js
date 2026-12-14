const { spawn } = require('node:child_process');

module.exports = {
    trigger: 'calc',
    title: 'Open Calculator',
    description: 'Start Windows Calculator',
    permissions: ['shell'],

    execute: async () => {
        spawn('cmd', ['/c', 'start', '', 'calc'], { detached: true, stdio: 'ignore', windowsHide: true }).unref();
        return { success: true, output: 'Started Calculator' };
    }
};
