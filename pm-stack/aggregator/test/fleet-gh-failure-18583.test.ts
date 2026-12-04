// Pinning tests for #18583 diagnosability: when the pm-aggregator's
// censuses and store writes failed simultaneously (2026-12-02 05:24
// CST), the journal could name neither leg — `runFleetGh` rejected
// with a bare "fleet gh request failed" (err/stderr discarded), and
// the Turso store getter collapsed "secret missing" and "bws
// unavailable" into one null behind a generic "store token missing".
//
// Oracles:
// - fleetGhFailure's message names the failure class (exec code /
//   exit status / signal) and the first stderr line, and never
//   contains a credential that appeared in the input (the collection
//   sanitizer is the redaction oracle).
// - createTursoStoreGetter reports the bws lookup status (missing vs
//   unavailable) and the secret NAME (never a value) via its
//   onUnavailable reporter, returns a client on found, and does not
//   cache a failed resolution (the next call retries the lookup).
import { describe, expect, test } from "bun:test";
import { fleetGhFailure } from "../scripts/collect-fleet-feed.ts";
import { createTursoStoreGetter, type TursoStoreUnavailable } from "../src/turso-stores.ts";
import { DECISION_EVENTS_TURSO_TOKEN_NAME } from "../src/decision-events-sync.ts";

describe("fleetGhFailure (#18583)", () => {
  test("names an exec-level failure class (binary not found)", () => {
    const err = Object.assign(new Error("spawn fleet ENOENT"), { code: "ENOENT" });
    const message = fleetGhFailure(["api", "rate_limit"], err, "").message;
    expect(message).toContain("fleet gh request failed");
    expect(message).toContain("code=ENOENT");
  });

  test("names an exit status and keeps the first stderr line", () => {
    const err = Object.assign(new Error("command failed"), { status: 1 });
    const message = fleetGhFailure(
      ["api", "search/issues"],
      err,
      "HTTP 503: service unavailable\nextra detail",
    ).message;
    expect(message).toContain("exit=1");
    expect(message).toContain("HTTP 503: service unavailable");
    expect(message).not.toContain("extra detail");
  });

  test("redacts credentials present in stderr", () => {
    const err = Object.assign(new Error("command failed"), { status: 1 });
    const token = "ghp_1234567890abcdefghij";
    const message = fleetGhFailure(["api", "x"], err, `auth failed for ${token}`).message;
    expect(message).not.toContain(token);
    expect(message).toContain("[redacted]");
  });

  test("falls back to the error message when no class fields exist", () => {
    const message = fleetGhFailure(["api", "x"], new Error("socket hang up"), "").message;
    expect(message).toContain("socket hang up");
  });
});

describe("createTursoStoreGetter unavailable reporting (#18583)", () => {
  test("missing secret is reported as missing, by name, and not cached", async () => {
    const seen: Array<[string, string]> = [];
    const onUnavailable: TursoStoreUnavailable = (name, status) => {
      seen.push([name, status]);
    };
    let lookups = 0;
    const getClient = createTursoStoreGetter(
      async () => {
        lookups++;
        return { status: "missing" };
      },
      undefined,
      onUnavailable,
    );
    expect(await getClient()).toBeNull();
    expect(await getClient()).toBeNull();
    expect(lookups).toBe(2); // a failed resolution is retried, not cached
    expect(seen).toEqual([
      [DECISION_EVENTS_TURSO_TOKEN_NAME, "missing"],
      [DECISION_EVENTS_TURSO_TOKEN_NAME, "missing"],
    ]);
  });

  test("unavailable (bws unreachable) is reported distinctly from missing", async () => {
    const seen: string[] = [];
    const getClient = createTursoStoreGetter(
      async () => ({ status: "unavailable" }),
      undefined,
      (_name, status) => {
        seen.push(status);
      },
    );
    expect(await getClient()).toBeNull();
    expect(seen).toEqual(["unavailable"]);
  });

  test("found secret yields a client and no unavailable report", async () => {
    let reported = 0;
    const getClient = createTursoStoreGetter(
      async () => ({ status: "found", value: "test-token-not-a-real-secret" }),
      undefined,
      () => {
        reported++;
      },
    );
    const client = await getClient();
    expect(client).not.toBeNull();
    expect(client?.ref).toBe("turso:fleet-platform");
    expect(reported).toBe(0);
  });
});
