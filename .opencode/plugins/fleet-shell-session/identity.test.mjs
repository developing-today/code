import assert from "node:assert/strict";
import { test } from "node:test";
import { isolateShellSession } from "./identity.mjs";

// Oracle: invocation identity, never inherited server/root identity, owns a PTY.
test("concurrent callers replace foreign identities without mutating shared input", async () => {
  const input = { command: "fleet agent next", env: { KEEP: "value", FLEET_SESSION_ID: "ses_foreign", OPENCODE_SESSION_ID: "ses_root" } };
  const before = structuredClone(input);
  const results = await Promise.all(Array.from({ length: 100 }, async (_, n) => {
    const event = { tool: "shell_start", sessionID: `ses_lane${n}`, input };
    isolateShellSession(event);
    assert.equal(event.input.env.FLEET_SESSION_ID, event.sessionID);
    assert.equal(event.input.env.OPENCODE_SESSION_ID, event.sessionID);
    assert.equal(event.input.env.FLEET_SESSION_EPHEMERAL, "1");
    assert.equal(event.input.env.KEEP, "value");
    return event.input.env;
  }));
  assert.equal(new Set(results.map(env => env.FLEET_SESSION_ID)).size, 100);
  assert.deepEqual(input, before);
});

// Oracle: unbound/invalid callers retain Fleet's normal fail-closed resolver.
test("only bound shell starts are changed; defaults and other tools stay intact", () => {
  for (const sessionID of [undefined, "", "ses_", "ses_invalid-id"]) {
    const event = { tool: "shell_start", sessionID, input: { command: "fleet queue health" } };
    const before = structuredClone(event);
    isolateShellSession(event);
    assert.deepEqual(event, before);
  }
  const other = { tool: "shell_restart", sessionID: "ses_other", input: { id: "existing" } };
  const before = structuredClone(other);
  isolateShellSession(other);
  assert.deepEqual(other, before); // restart retains its originally stamped per-shell env
  const event = { tool: "shell_start", sessionID: "ses_valid", input: { command: "fleet agent next" } };
  isolateShellSession(event);
  assert.equal(event.input.env.FLEET_SESSION_ID, "ses_valid");
});
