module.exports = {
    trigger: 'echo',
    title: 'Echo Command',
    description: 'Returns whatever text you type after the trigger',
    permissions: [],
    args: [{ name: 'text', rest: true, optional: true }],

    execute: async (args) => {
        const input = args.join(' ');
        console.log(`Executing echo: ${input}`);

        return {
            success: true,
            output: input
        };
    }
};
