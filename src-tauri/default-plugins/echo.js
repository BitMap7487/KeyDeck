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
