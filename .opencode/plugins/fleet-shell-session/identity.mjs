// Cockpit owns its PTY environment, bypassing OpenCode's native shell env.
// Never put per-call identity in process.env: concurrent lanes share a server.
export function isolateShellSession(event) {
  if (event.tool !== "shell_start" || !/^ses_[A-Za-z0-9]+$/.test(event.sessionID ?? "")) return;
  if (!event.input || typeof event.input !== "object" || Array.isArray(event.input)) return;
  event.input = {
    ...event.input,
    env: {
      ...event.input.env,
      FLEET_SESSION_ID: event.sessionID,
      OPENCODE_SESSION_ID: event.sessionID,
      FLEET_SESSION_EPHEMERAL: "1",
    },
  };
}
