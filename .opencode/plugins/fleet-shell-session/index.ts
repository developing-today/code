import { isolateShellSession } from "./identity.mjs";

type ToolBefore = {
  tool: string;
  sessionID: string;
  input: unknown;
};

// No process-global environment writes: every tool invocation has its own ID.
export default {
  id: "fleet-shell-session",
  async setup(ctx: {
    tool: { hook(name: "execute.before", hook: (event: ToolBefore) => void): Promise<unknown> };
  }) {
    await ctx.tool.hook("execute.before", isolateShellSession);
  },
};
