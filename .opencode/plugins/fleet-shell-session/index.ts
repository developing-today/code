import { isolateShellSession } from "./identity.mjs";

// No process-global environment writes: every tool invocation has its own ID.
export default {
  id: "fleet-shell-session",
  async setup(ctx: {
    tool: { hook(name: "execute.before", hook: typeof isolateShellSession): Promise<unknown> };
  }) {
    await ctx.tool.hook("execute.before", isolateShellSession);
  },
  // Compatibility with the installed Cockpit/V1 bridge. V2 ignores server().
  async server() {
    return {
      "tool.execute.before": async (
        input: { tool: string; sessionID: string },
        output: { args: unknown },
      ) => {
        const event = { ...input, input: output.args };
        isolateShellSession(event);
        output.args = event.input;
      },
    };
  },
};
