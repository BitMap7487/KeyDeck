const { spawn } = require('node:child_process');

module.exports = {
    trigger: 'notepad',
    title: 'Open Notepad',
    description: 'Start a new Notepad window',
    permissions: ['shell'],

    execute: async () => {
        // `start` goes through the Windows shell, so apps like Notepad launch normally.
        spawn('cmd', ['/c', 'start', '', 'notepad'], { detached: true, stdio: 'ignore', windowsHide: true }).unref();
        return { success: true, output: 'Started Notepad' };
    }
};
