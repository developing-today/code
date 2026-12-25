import { describe, expect, test } from "bun:test";
import {
  backfillIdentityRegistryToRemote,
  parseIdentityRegistryBackfillFile,
  type IdentityRegistryRemote,
  type IdentitySessionRow,
} from "../src/identity-registry-backfill.ts";

function record(overrides: Record<string, unknown> = {}) {
  return {
    id: "ses_abc",
    source: "opencode-sandbox",
    label: "Fix the thing",
    agentId: "opencode:main",
    agentLabel: "OpenCode · main (sandbox)",
    parentId: null,
    startedAt: "2026-11-30T11:00:00Z",
    lastSeenAt: "2026-11-30T12:00:00Z",
    status: "completed",
    tokensTotal: 1234,
    taskRefs: ["developing-today/code#1744"],
    ...overrides,
  };
}

function remoteWith(initial: IdentitySessionRow[], calls: string[] = []): IdentityRegistryRemote {
  const state: IdentitySessionRow[] = initial.map((row) => ({ ...row, taskRefs: [...row.taskRefs] }));
  return {
    async loadAll() {
      return state.map((row) => ({ ...row, taskRefs: [...row.taskRefs] }));
    },
    async insertSessions(rows: readonly IdentitySessionRow[]) {
      calls.push("sessions");
      state.push(...rows.map((row) => ({ ...row, taskRefs: [...row.taskRefs] })));
    },
  };
}

describe("agg_identity_sessions backfill", () => {
  test("dry-run plans the key-keyed union and preserves remote-only rows", async () => {
    const remote = remoteWith(parseIdentityRegistryBackfillFile([record()]));
    const bigger = parseIdentityRegistryBackfillFile([
      record(),
      record({ id: "ses_def", source: "claude-code", agentId: "claude-code", agentLabel: "Muse" }),
    ]);
    const result = await backfillIdentityRegistryToRemote(bigger, remote, false);

    expect(result).toMatchObject({ mode: "dry-run", sourceCount: 2, alreadyPresent: 1, imported: 1, verified: false });
    expect(result.conflictingKeys).toEqual([]);
    expect(await remote.loadAll()).toHaveLength(1);
  });

  test("apply inserts the missing sessions and verifies the full source on readback", async () => {
    const calls: string[] = [];
    const remote = remoteWith([], calls);
    const source = parseIdentityRegistryBackfillFile([record(), record({ id: "ses_def" })]);
    const result = await backfillIdentityRegistryToRemote(source, remote, true);

    expect(result).toMatchObject({ mode: "apply", sourceCount: 2, imported: 2, verified: true });
    expect(calls).toEqual(["sessions"]);
    expect(await remote.loadAll()).toHaveLength(2);
  });

  test("different content under the same (source, id) key is a conflict and writes nothing", async () => {
    const calls: string[] = [];
    const remote = remoteWith(parseIdentityRegistryBackfillFile([record()]), calls);
    const changed = parseIdentityRegistryBackfillFile([record({ status: "in-progress" })]);
    const result = await backfillIdentityRegistryToRemote(changed, remote, true);

    expect(result.conflictingKeys).toEqual(["opencode-sandbox/ses_abc"]);
    expect(result.imported).toBe(0);
    expect(result.verified).toBe(false);
    expect(calls).toEqual([]);
  });

  test("a record without provenance imports with the loader's asserted-legacy default", async () => {
    const rows = parseIdentityRegistryBackfillFile([record()]);
    expect(rows[0]!.provenance).toBe("asserted-legacy");
    const remote = remoteWith([]);
    const result = await backfillIdentityRegistryToRemote(rows, remote, true);
    expect(result.verified).toBe(true);
    expect((await remote.loadAll())[0]!.provenance).toBe("asserted-legacy");
  });

  test("rejects a non-array file and a duplicate (source, id) key", () => {
    expect(() => parseIdentityRegistryBackfillFile({ records: [] })).toThrow(/array of session records/);
    expect(() => parseIdentityRegistryBackfillFile([record(), record()])).toThrow(/duplicate registry session key/);
  });

  test("rejects a source outside the schema's list", () => {
    expect(() => parseIdentityRegistryBackfillFile([record({ source: "somewhere-else" })])).toThrow(/unknown source/);
  });

  test("rejects a record without the required taskRefs array", () => {
    const { taskRefs: _dropped, ...rest } = record();
    expect(() => parseIdentityRegistryBackfillFile([rest])).toThrow(/taskRefs must be an array of strings/);
  });

  test("rejects a negative or non-finite tokensTotal and an unparseable timestamp", () => {
    expect(() => parseIdentityRegistryBackfillFile([record({ tokensTotal: -1 })])).toThrow(/finite non-negative/);
    expect(() => parseIdentityRegistryBackfillFile([record({ tokensTotal: Number.POSITIVE_INFINITY })])).toThrow(
      /finite non-negative/,
    );
    expect(() => parseIdentityRegistryBackfillFile([record({ lastSeenAt: "not a date" })])).toThrow(/not parseable/);
  });

  test("rejects a blank id and a non-string label", () => {
    expect(() => parseIdentityRegistryBackfillFile([record({ id: "  " })])).toThrow(/id must be non-empty/);
    expect(() => parseIdentityRegistryBackfillFile([record({ label: 7 })])).toThrow(/label must be a string/);
  });
});
