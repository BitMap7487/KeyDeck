const { execFile } = require('node:child_process');
const { promisify } = require('node:util');

const run = promisify(execFile);

module.exports = {
    trigger: 'docker restart',
    title: 'Docker: Restart containers',
    description: 'Restart the containers you name, or every running one',
    permissions: ['shell'],
    args: [{ name: 'containers', rest: true, optional: true }],

    execute: async (args) => {
        try {
            if (args.length > 0) {
                await run('docker', ['restart', ...args]);
                return { success: true, output: `Restarted ${args.join(', ')}` };
            }
            const { stdout } = await run('docker', ['ps', '-q']);
            const ids = stdout.split(/\s+/).filter(Boolean);
            if (ids.length === 0) {
                return { success: true, output: 'No running containers' };
            }
            await run('docker', ['restart', ...ids]);
            return { success: true, output: `Restarted ${ids.length} container(s)` };
        } catch (err) {
            return { success: false, error: err.message };
        }
    }
};
