const { execFile } = require('node:child_process');
const { promisify } = require('node:util');

const run = promisify(execFile);

module.exports = {
    trigger: 'flush dns',
    title: 'Flush DNS cache',
    description: 'Clear the Windows DNS resolver cache',
    permissions: ['shell'],

    execute: async () => {
        try {
            const { stdout } = await run('ipconfig', ['/flushdns']);
            return { success: true, output: stdout.trim() };
        } catch (err) {
            // Windows may require an elevated process for this.
            return { success: false, output: (err.stdout || '').trim(), error: err.message };
        }
    }
};
