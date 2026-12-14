const { spawn } = require('node:child_process');

module.exports = {
    trigger: 'task manager',
    title: 'Open Task Manager',
    description: 'See running processes and resource usage',
    permissions: ['shell'],

    execute: async () => {
        spawn('cmd', ['/c', 'start', '', 'taskmgr'], { detached: true, stdio: 'ignore', windowsHide: true }).unref();
        return { success: true, output: 'Started Task Manager' };
    }
};
