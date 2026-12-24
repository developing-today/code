/**
 * CLI-to-web command coverage matrix over the shell contract (#26269).
 *
 * TODO.md requires 1:1 capability between the CLI and the website, and
 * `contract/shell-contract.v1.json` is the command surface both shells
 * speak. Every client frame in the contract must therefore be either
 * reachable from the web shell -- named as a string literal in a
 * non-test module under `src/` -- or carry an explicit, reviewed
 * exclusion below with the reason the web shell does not send it.
 * A new contract command lands red here until one of the two is true,
 * and an exclusion for a frame the web shell has since learned to send
 * (or that left the contract) also fails, so the matrix cannot rot.
 */

import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { parseShellContract } from "./shell-contract";

const here = dirname(fileURLToPath(import.meta.url));
const contract = parseShellContract(
  JSON.parse(readFileSync(resolve(here, "../../contract/shell-contract.v1.json"), "utf8")),
);

/** Client frames the web shell deliberately does not send, with reasons. */
const EXCLUSIONS: Record<string, string> = {
  add_tag: "admin-class frame: driven by the CLI/native shells, not the web shell",
  apply_update: "admin-class frame: driven by the CLI/native shells, not the web shell",
  attenuate: "delegation-class frame: driven by the CLI/native shells, not the web shell",
  blob_put: "blob upload is not wired in the web shell yet",
  cancel_schedule: "admin-class frame: driven by the CLI/native shells, not the web shell",
  caps: "query frame the web shell does not issue yet",
  clear_world_lock: "admin-class frame: driven by the CLI/native shells, not the web shell",
  create_world: "admin-class frame: driven by the CLI/native shells, not the web shell",
  delegate_to_friend: "delegation-class frame: driven by the CLI/native shells, not the web shell",
  directory: "query frame the web shell does not issue yet",
  discover_updates: "admin-class frame: driven by the CLI/native shells, not the web shell",
  download_module: "query frame the web shell does not issue yet",
  download_module_admin: "admin-class frame: driven by the CLI/native shells, not the web shell",
  event_history_admin: "admin-class frame: driven by the CLI/native shells, not the web shell",
  execution_profile_info: "query frame the web shell does not issue yet",
  force_cross_world_write: "admin-class frame: driven by the CLI/native shells, not the web shell",
  get_world_locks: "admin-class frame: driven by the CLI/native shells, not the web shell",
  info: "query frame the web shell does not issue yet",
  list_worlds: "admin-class frame: driven by the CLI/native shells, not the web shell",
  metrics: "query frame the web shell does not issue yet",
  pointer: "event frame with no web sender yet",
  preflight_query: "query frame the web shell does not issue yet",
  presentation_policy_info: "query frame the web shell does not issue yet",
  provider_offer: "ephemeral frame with no web sender yet",
  provider_reply: "ephemeral frame with no web sender yet",
  records_ticket: "query frame the web shell does not issue yet",
  remove_tag: "admin-class frame: driven by the CLI/native shells, not the web shell",
  revoke: "admin-class frame: driven by the CLI/native shells, not the web shell",
  screen_subscribe: "ephemeral frame with no web sender yet",
  set_caps_ceiling: "admin-class frame: driven by the CLI/native shells, not the web shell",
  set_cross_world_write: "admin-class frame: driven by the CLI/native shells, not the web shell",
  set_execution_profile: "admin-class frame: driven by the CLI/native shells, not the web shell",
  set_file_scope: "admin-class frame: driven by the CLI/native shells, not the web shell",
  set_isolation: "admin-class frame: driven by the CLI/native shells, not the web shell",
  set_presentation_policy: "admin-class frame: driven by the CLI/native shells, not the web shell",
  set_schedule: "admin-class frame: driven by the CLI/native shells, not the web shell",
  set_world_lock: "admin-class frame: driven by the CLI/native shells, not the web shell",
  test_world_lock: "admin-class frame: driven by the CLI/native shells, not the web shell",
  update_caps: "admin-class frame: driven by the CLI/native shells, not the web shell",
  world_state: "query frame the web shell does not issue yet",
};

function webShellSources(): string {
  const chunks: string[] = [];
  const walk = (dir: string): void => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      if (entry.isDirectory()) walk(path);
      else if (/\.(ts|tsx|js|mjs)$/.test(entry.name) && !entry.name.includes(".test.")) {
        chunks.push(readFileSync(path, "utf8"));
      }
    }
  };
  walk(here);
  return chunks.join("\n");
}

const sources = webShellSources();
const referenced = (frame: string): boolean =>
  sources.includes(`"${frame}"`) || sources.includes(`'${frame}'`) || sources.includes(`\`${frame}\``);

describe("shell contract command coverage matrix", () => {
  it("every client frame is web-reachable or explicitly excluded", () => {
    const uncovered = Object.keys(contract.client_frames).filter(
      (frame) => !referenced(frame) && !(frame in EXCLUSIONS),
    );
    expect(uncovered).toEqual([]);
  });

  it("exclusions name real contract frames with reasons", () => {
    for (const [frame, reason] of Object.entries(EXCLUSIONS)) {
      expect(contract.client_frames, frame).toHaveProperty(frame);
      expect(reason.length, frame).toBeGreaterThan(0);
    }
  });

  it("no exclusion is stale: excluded frames stay unsent by the web shell", () => {
    const stale = Object.keys(EXCLUSIONS).filter((frame) => referenced(frame));
    expect(stale).toEqual([]);
  });

  it("the matrix covers the whole client surface", () => {
    const covered = Object.keys(contract.client_frames).filter(
      (frame) => referenced(frame) || frame in EXCLUSIONS,
    );
    expect(covered.length).toBe(Object.keys(contract.client_frames).length);
    expect(covered.length).toBeGreaterThan(0);
  });
});
