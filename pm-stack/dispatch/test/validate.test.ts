import { afterAll, describe, expect, test } from "bun:test";
import { mkdtempSync, mkdirSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import {
  MIN_PROMPT_SPEC_CHARS,
  ValidationError,
  parseAgentWakeRequest,
  parseModel,
  parseSessionRequest,
  parseTaskRequest,
  RATIFIED_BAND_VALUES,
  resolvePriority,
  resolveSessionDirectory,
  titleFromPrompt,
} from "../src/validate.ts";

describe("priority mapping", () => {
  test("names map to the design bands", () => {
    expect(resolvePriority("critical")).toBe(10);
    expect(resolvePriority("high")).toBe(20);
    expect(resolvePriority("normal")).toBe(40);
    expect(resolvePriority("low")).toBe(70);
    expect(resolvePriority("HIGH")).toBe(20);
  });

  test("absent defaults to normal (40)", () => {
    expect(resolvePriority(undefined)).toBe(40);
    expect(resolvePriority(null)).toBe(40);
  });

  test("scale numbers pass through", () => {
    for (const v of [10, 20, 30, 40, 50, 70, 90]) expect(resolvePriority(v)).toBe(v);
  });

  test("resolve_priority_preserves_ratified_15_25_without_snapping", () => {
    // DST-02 (#9452): ratified expedite=15 and next-up=25 are preserved
    // losslessly — never aliased to 10/20 or to each other.
    expect(resolvePriority(15)).toBe(15);
    expect(resolvePriority(25)).toBe(25);
    expect(resolvePriority("15")).toBe(15);
    expect(resolvePriority("25")).toBe(25);
    expect(RATIFIED_BAND_VALUES).toContain(15);
    expect(RATIFIED_BAND_VALUES).toContain(25);
  });

  test("decimal integer strings follow the numeric scale and validation", () => {
    for (const v of [10, 15, 20, 25, 30, 40, 50, 70, 90]) expect(resolvePriority(String(v))).toBe(resolvePriority(v));
    for (const v of ["5", "95", "50.5", "", "0x32", "5e1"]) {
      expect(() => resolvePriority(v)).toThrow(ValidationError);
    }
  });

  test("off-profile integers are rejected, never snapped (fleet.queue v1 shared contract)", () => {
    // #16859 / #9199: one contract at every producer boundary. The
    // fleet.queue v1 profile rejects off-profile values
    // (PriorityError::OffProfile, pkgs/fleet/crates/fleet-queue/src/work/priority.rs)
    // and the packet validator rejects them identically
    // (pkgs/fleet/crates/fleet-queue/src/validate.rs). This dispatch
    // adapter pins the same contract: rejection, never silent snapping.
    // (16 is the survey case from #16859: it used to snap to 20 here while
    // both Rust boundaries rejected it.)
    for (const v of [16, 24, 26, 45, 60, 80, 89]) {
      expect(() => resolvePriority(v)).toThrow(ValidationError);
      expect(() => resolvePriority(v)).toThrow(/not on the fleet\.queue v1 profile scale/);
      expect(() => resolvePriority(String(v))).toThrow(ValidationError);
    }
  });

  test("out-of-range and non-numeric priorities are rejected", () => {
    expect(() => resolvePriority(5)).toThrow(ValidationError);
    expect(() => resolvePriority(95)).toThrow(ValidationError);
    expect(() => resolvePriority(40.5)).toThrow(ValidationError);
    expect(() => resolvePriority("urgent")).toThrow(ValidationError);
    expect(() => resolvePriority(true)).toThrow(ValidationError);
  });

  test("prototype spellings are rejected, not resolved through the prototype chain (#2757)", () => {
    // PRIORITY_NAMES is a plain object: without the own-key guard these
    // returned inherited members (the Object constructor function,
    // Object.prototype, ...) - non-numbers that flowed toward
    // Packet.priority / p_priority. Every spelling that trims/lowercases
    // to an inherited member must take the ordinary unknown-name 400.
    for (const name of [
      "constructor",
      "Constructor",
      " CONSTRUCTOR ",
      "__proto__",
      "__PROTO__",
      "toString",
      "valueOf",
      "hasOwnProperty",
      "isPrototypeOf",
      "propertyIsEnumerable",
      "toLocaleString",
      "__defineGetter__",
      "__lookupGetter__",
    ]) {
      expect(() => resolvePriority(name)).toThrow(ValidationError);
      expect(() => resolvePriority(name)).toThrow(/unknown name/);
    }
    // The four real names still resolve.
    expect(resolvePriority("critical")).toBe(10);
    expect(resolvePriority(" low ")).toBe(70);
  });
});

describe("model parsing", () => {
  test("absent model is null", () => {
    expect(parseModel(undefined)).toBeNull();
    expect(parseModel(null)).toBeNull();
  });

  test("string form splits on the first slash only", () => {
    expect(parseModel("deepseek/deepseek-chat")).toEqual({ providerID: "deepseek", id: "deepseek-chat" });
    expect(parseModel("meta/claude/sonnet")).toEqual({ providerID: "meta", id: "claude/sonnet" });
  });

  test("object form accepts {providerID, id} and {provider, model}", () => {
    expect(parseModel({ providerID: "opencode-go", id: "gpt-5.6-luna" })).toEqual({
      providerID: "opencode-go",
      id: "gpt-5.6-luna",
    });
    expect(parseModel({ provider: "opencode-go", model: "gpt-5.6-luna" })).toEqual({
      providerID: "opencode-go",
      id: "gpt-5.6-luna",
    });
  });

  test("string form trims whitespace around each segment like the object form", () => {
    const clean = { providerID: "anthropic", id: "claude-sonnet" };
    expect(parseModel("anthropic / claude-sonnet")).toEqual(clean);
    expect(parseModel("anthropic/ claude-sonnet")).toEqual(clean);
    expect(parseModel("anthropic /claude-sonnet")).toEqual(clean);
    expect(parseModel("  anthropic / claude-sonnet  ")).toEqual(clean);
    expect(parseModel({ providerID: " anthropic ", id: " claude-sonnet " })).toEqual(clean);
    // Trimming must not eat slashes that belong to the model id.
    expect(parseModel("meta / claude/sonnet")).toEqual({ providerID: "meta", id: "claude/sonnet" });
  });

  test("string form rejects a segment that is empty after trimming", () => {
    expect(() => parseModel("anthropic / ")).toThrow(ValidationError);
    expect(() => parseModel(" / claude-sonnet")).toThrow(ValidationError);
    expect(() => parseModel("   /   ")).toThrow(ValidationError);
  });

  test("malformed models are rejected", () => {
    expect(() => parseModel("noslash")).toThrow(ValidationError);
    expect(() => parseModel("/model")).toThrow(ValidationError);
    expect(() => parseModel("provider/")).toThrow(ValidationError);
    expect(() => parseModel({ providerID: "x" })).toThrow(ValidationError);
    expect(() => parseModel(42)).toThrow(ValidationError);
  });
});

describe("request validation", () => {
  test("action-shaped priority strings resolve for both request types", () => {
    for (const [priority, expected] of [
      ["10", 10],
      ["15", 15],
      ["25", 25],
      ["50", 50],
      ["90", 90],
      ["high", 20],
      [undefined, 40],
    ] as const) {
      // Both actions use jq --arg, which serializes priority as a JSON string.
      const payload = JSON.parse(JSON.stringify({ repo: "developing-today/code", title: "t", prompt: "p", priority }));
      expect(parseTaskRequest(payload).priority).toBe(expected);
      expect(parseSessionRequest(payload).priority).toBe(expected);
    }
    // The dispatch surface carries the same fleet.queue v1 profile
    // contract as every other producer boundary (#16948): stored
    // values are exact, never snapped. An off-profile action string
    // like "45" is rejected by both request parsers, not resolved
    // to the 40 step.
    const offProfile = JSON.parse(
      JSON.stringify({ repo: "developing-today/code", title: "t", prompt: "p", priority: "45" }),
    );
    expect(() => parseTaskRequest(offProfile)).toThrow(ValidationError);
    expect(() => parseTaskRequest(offProfile)).toThrow(/not on the fleet\.queue v1 profile scale/);
    expect(() => parseSessionRequest(offProfile)).toThrow(ValidationError);
    expect(() => parseSessionRequest(offProfile)).toThrow(/not on the fleet\.queue v1 profile scale/);
  });
  test("sessions require repo and prompt; defaults issue+wait on", () => {
    const r = parseSessionRequest({
      repo: "developing-today/code",
      prompt: "Fix the parser so trailing whitespace in a mark is rejected",
    });
    expect(r.issue).toBe(true);
    expect(r.wait).toBe(true);
    expect(r.priority).toBe(40);
    expect(() => parseSessionRequest({ prompt: "x" })).toThrow(/repo/);
    expect(() => parseSessionRequest({ repo: "developing-today/code" })).toThrow(/prompt/);
    expect(() => parseSessionRequest("nope")).toThrow(ValidationError);
  });

  test("minimum spec gate rejects a titleless prompt that names no work (#4925)", () => {
    const repo = "developing-today/code";
    // Too short and no title: refused, and the error names the missing spec.
    expect(() => parseSessionRequest({ repo, prompt: "do the thing" })).toThrow(/too short to name any work/);
    expect(() => parseSessionRequest({ repo, prompt: "x".repeat(MIN_PROMPT_SPEC_CHARS - 1) })).toThrow(ValidationError);
    // An explicit title exempts the request (the caller named the work).
    const titled = parseSessionRequest({ repo, prompt: "do the thing", title: "Fix pm-dispatch spec gate" });
    expect(titled.title).toBe("Fix pm-dispatch spec gate");
    // A prompt at the floor with no title passes.
    const compliant = parseSessionRequest({ repo, prompt: "x".repeat(MIN_PROMPT_SPEC_CHARS) });
    expect(compliant.title).toBeUndefined();
    // The gate runs after field validation: an invalid priority still errors as priority.
    expect(() => parseSessionRequest({ repo, prompt: "x", priority: "constructor" })).toThrow(/priority/);
  });

  test("a prototype-spelling priority 400s at parse time, so no non-number reaches the packet (#2757)", () => {
    expect(() => parseSessionRequest({ repo: "developing-today/code", prompt: "x", priority: "constructor" })).toThrow(
      ValidationError,
    );
    expect(() => parseSessionRequest({ repo: "developing-today/code", prompt: "x", priority: "__proto__" })).toThrow(
      ValidationError,
    );
    expect(() =>
      parseTaskRequest({ repo: "developing-today/code", title: "t", prompt: "p", priority: "constructor" }),
    ).toThrow(ValidationError);
    expect(() =>
      parseTaskRequest({ repo: "developing-today/code", title: "t", prompt: "p", priority: "__proto__" }),
    ).toThrow(ValidationError);
    // A valid named priority still parses to a number.
    expect(
      parseSessionRequest({ repo: "developing-today/code", prompt: "x", title: "t", priority: "high" }).priority,
    ).toBe(20);
  });

  test("tasks accept prompt or body, default kind triage and issue off", () => {
    const a = parseTaskRequest({ repo: "developing-today/code", title: "t", prompt: "p" });
    expect(a.kind).toBe("triage");
    expect(a.issue).toBe(false);
    const b = parseTaskRequest({ repo: "developing-today/code", title: "t", body: "p", kind: "small_fix" });
    expect(b.prompt).toBe("p");
    expect(b.kind).toBe("small_fix");
    expect(() => parseTaskRequest({ repo: "developing-today/code", title: "t" })).toThrow(/prompt/);
    expect(() => parseTaskRequest({ repo: "developing-today/code", title: "t", prompt: "p", kind: "bogus" })).toThrow(
      /kind/,
    );
  });

  test("titleFromPrompt takes the first non-empty line, capped", () => {
    expect(titleFromPrompt("\n\n  fix the thing  \nmore")).toBe("fix the thing");
    expect(titleFromPrompt("x".repeat(200)).length).toBe(120);
    expect(titleFromPrompt("x".repeat(200))).toBe("x".repeat(119) + "…");
  });

  test("titleFromPrompt does not split astral code points when truncating", () => {
    expect(titleFromPrompt("x".repeat(118) + "😀" + "y".repeat(10))).toBe("x".repeat(118) + "…");
    expect(titleFromPrompt("ab😀cde", 4)).toBe("ab…");
    expect(titleFromPrompt("a😀bcde", 4)).toBe("a😀…");
  });
});

describe("task issue_number parsing", () => {
  const base = { repo: "developing-today/code", title: "t", prompt: "p" };

  test("accepts a positive integer and exposes it as issueNumber", () => {
    expect(parseTaskRequest({ ...base, issue_number: 2672 }).issueNumber).toBe(2672);
    expect(parseTaskRequest({ ...base, issue_number: 1 }).issueNumber).toBe(1);
  });

  test("absent issue_number is undefined", () => {
    expect(parseTaskRequest(base).issueNumber).toBeUndefined();
    expect(parseTaskRequest({ ...base, issue_number: null }).issueNumber).toBeUndefined();
  });

  test("rejects zero, negatives, floats and strings", () => {
    expect(() => parseTaskRequest({ ...base, issue_number: 0 })).toThrow(/issue_number/);
    expect(() => parseTaskRequest({ ...base, issue_number: -3 })).toThrow(ValidationError);
    expect(() => parseTaskRequest({ ...base, issue_number: 1.5 })).toThrow(ValidationError);
    expect(() => parseTaskRequest({ ...base, issue_number: "42" })).toThrow(ValidationError);
    expect(() => parseTaskRequest({ ...base, issue_number: true })).toThrow(ValidationError);
  });
});

describe("session directory scoping (issue #2903)", () => {
  const repoDirs = {
    "developing-today/code": "/home/user/git/code",
    "developing-today/opencode": "/home/user/git/opencode",
  };
  const code = "developing-today/code";

  test("OIDC + omitted directory resolves to the repo clone", () => {
    expect(resolveSessionDirectory("oidc", code, undefined, repoDirs)).toBe("/home/user/git/code");
  });

  test("OIDC + own clone directory is accepted", () => {
    expect(resolveSessionDirectory("oidc", code, "/home/user/git/code", repoDirs)).toBe("/home/user/git/code");
  });

  test("OIDC + own clone with trailing slashes is accepted and normalized", () => {
    expect(resolveSessionDirectory("oidc", code, "/home/user/git/code///", repoDirs)).toBe("/home/user/git/code");
  });

  test("OIDC + another allowlisted clone is rejected", () => {
    expect(() => resolveSessionDirectory("oidc", code, "/home/user/git/opencode", repoDirs)).toThrow(ValidationError);
  });

  test("OIDC + arbitrary directory is rejected", () => {
    expect(() => resolveSessionDirectory("oidc", code, "/tmp/evil", repoDirs)).toThrow(ValidationError);
    expect(() => resolveSessionDirectory("oidc", code, "/home/user/git", repoDirs)).toThrow(ValidationError);
  });

  test("bearer + omitted directory resolves to the repo clone", () => {
    expect(resolveSessionDirectory("bearer", code, undefined, repoDirs)).toBe("/home/user/git/code");
  });

  test("bearer foreign directory is rejected too (issue #2664: one rule for both caller types)", () => {
    expect(() => resolveSessionDirectory("bearer", code, "/tmp/ops-scratch", repoDirs)).toThrow(ValidationError);
    expect(() => resolveSessionDirectory("bearer", code, "/etc", repoDirs)).toThrow(ValidationError);
    expect(() => resolveSessionDirectory("bearer", code, "/home/user/git/opencode", repoDirs)).toThrow(ValidationError);
  });

  test("blank directory resolves to the repo clone for both caller types (issue #2664)", () => {
    expect(resolveSessionDirectory("oidc", code, "", repoDirs)).toBe("/home/user/git/code");
    expect(resolveSessionDirectory("bearer", code, "   ", repoDirs)).toBe("/home/user/git/code");
  });

  test("a directory inside the repo clone is accepted for both caller types (issue #2664)", () => {
    expect(resolveSessionDirectory("oidc", code, "/home/user/git/code/pkgs", repoDirs)).toBe(
      "/home/user/git/code/pkgs",
    );
    expect(resolveSessionDirectory("bearer", code, "/home/user/git/code/pkgs/", repoDirs)).toBe(
      "/home/user/git/code/pkgs",
    );
  });

  test("paths are normalized before the containment check (issue #2664)", () => {
    expect(resolveSessionDirectory("oidc", code, "/home/user/git/code/./pkgs/../pkgs", repoDirs)).toBe(
      "/home/user/git/code/pkgs",
    );
    expect(() => resolveSessionDirectory("oidc", code, "/home/user/git/code/../opencode", repoDirs)).toThrow(
      ValidationError,
    );
    expect(() => resolveSessionDirectory("bearer", code, "/home/user/git/code/../../etc", repoDirs)).toThrow(
      ValidationError,
    );
  });

  test("relative directories are rejected for both caller types (issue #2664)", () => {
    expect(() => resolveSessionDirectory("oidc", code, "pkgs/id", repoDirs)).toThrow(ValidationError);
    expect(() => resolveSessionDirectory("bearer", code, "./pkgs", repoDirs)).toThrow(ValidationError);
  });

  test("a sibling whose name shares the clone prefix is not inside it (issue #2664)", () => {
    expect(() => resolveSessionDirectory("oidc", code, "/home/user/git/code-evil", repoDirs)).toThrow(ValidationError);
  });
});

describe("session blank title/directory parsing (issue #2664)", () => {
  test("empty and whitespace-only title/directory parse as omitted", () => {
    const r = parseSessionRequest({
      repo: "developing-today/code",
      prompt: "make the mark parser reject trailing whitespace",
      title: "  ",
      directory: "",
    });
    expect(r.title).toBeUndefined();
    expect(r.directory).toBeUndefined();
    const r2 = parseSessionRequest({
      repo: "developing-today/code",
      prompt: "make the mark parser reject trailing whitespace",
      title: "",
      directory: " \t ",
    });
    expect(r2.title).toBeUndefined();
    expect(r2.directory).toBeUndefined();
  });

  test("nonblank title and directory are preserved verbatim", () => {
    const r = parseSessionRequest({
      repo: "developing-today/code",
      prompt: "do the thing",
      title: "My session",
      directory: "/home/user/git/code/pkgs",
    });
    expect(r.title).toBe("My session");
    expect(r.directory).toBe("/home/user/git/code/pkgs");
  });

  test("padded title and directory are trimmed (issue #10835)", () => {
    const r = parseSessionRequest({
      repo: "developing-today/code",
      prompt: "do the thing",
      title: "  My session  ",
      directory: "  /home/user/git/code/pkgs  ",
    });
    expect(r.title).toBe("My session");
    expect(r.directory).toBe("/home/user/git/code/pkgs");
  });
});

describe("task blank dedupe_key parsing (issue #10739)", () => {
  const base = {
    repo: "developing-today/code",
    title: "triage the queue",
    prompt: "look at the backlog",
  };
  test("empty and whitespace-only dedupe_key parse as omitted", () => {
    expect(parseTaskRequest({ ...base, dedupe_key: "" }).dedupeKey).toBeUndefined();
    expect(parseTaskRequest({ ...base, dedupe_key: " \t " }).dedupeKey).toBeUndefined();
    // Omitted and null already meant omitted; blanks now join them so a
    // blank key falls through to the canonical key instead of defeating
    // it with "" (which deduped unrelated tasks together).
    expect(parseTaskRequest(base).dedupeKey).toBeUndefined();
    expect(parseTaskRequest({ ...base, dedupe_key: null }).dedupeKey).toBeUndefined();
  });

  test("a nonblank dedupe_key is preserved verbatim", () => {
    const key = "repo-health:v1:fix:developing-today/code:issue:6430";
    expect(parseTaskRequest({ ...base, dedupe_key: key }).dedupeKey).toBe(key);
  });

  test("padded dedupe_key is trimmed so mirror padding cannot defeat dedupe (issue #10835)", () => {
    expect(parseTaskRequest({ ...base, dedupe_key: "  abc  " }).dedupeKey).toBe("abc");
  });

  test("a non-string dedupe_key is still rejected", () => {
    expect(() => parseTaskRequest({ ...base, dedupe_key: 42 })).toThrow(/dedupe_key/);
  });
});

describe("#3418 required_budget_minutes parsing", () => {
  const base = {
    repo: "developing-today/code",
    title: "long job",
    prompt: "a job needing a full shift",
  };
  test("omitted and null parse as omitted", () => {
    expect(parseTaskRequest(base).requiredBudgetMinutes).toBeUndefined();
    expect(parseTaskRequest({ ...base, required_budget_minutes: null }).requiredBudgetMinutes).toBeUndefined();
  });
  test("a positive integer is preserved", () => {
    expect(parseTaskRequest({ ...base, required_budget_minutes: 120 }).requiredBudgetMinutes).toBe(120);
  });
  test("non-positive, fractional, and non-numeric values are rejected", () => {
    for (const bad of [0, -5, 1.5, "120", true]) {
      expect(() => parseTaskRequest({ ...base, required_budget_minutes: bad })).toThrow(/required_budget_minutes/);
    }
  });
});

describe("session directory symlink confinement (issue #3999)", () => {
  // Fixture layout under a fresh temp dir:
  //   base/clone/            the repo clone (configured root)
  //   base/clone/inner/      a real in-clone directory
  //   base/outside/          a directory outside the clone
  //   base/outside/sub/      a subdirectory of the outside directory
  //   clone/worktrees   ->   base/outside        (committed-link shape)
  //   clone/nixpkgs     ->   ../nixpkgs-missing  (dangling, points outside)
  //   clone/local-link  ->   inner               (points inside)
  const base = realpathSync(mkdtempSync(join(tmpdir(), "dispatch-3999-")));
  const clone = join(base, "clone");
  const inner = join(clone, "inner");
  const outside = join(base, "outside");
  const outsideSub = join(outside, "sub");

  afterAll(() => {
    rmSync(base, { recursive: true, force: true });
  });

  mkdirSync(inner, { recursive: true });
  mkdirSync(outsideSub, { recursive: true });
  symlinkSync(outside, join(clone, "worktrees"), "dir");
  symlinkSync("../nixpkgs-missing", join(clone, "nixpkgs"), "dir");
  symlinkSync(inner, join(clone, "local-link"), "dir");
  const repoDirs = { "developing-today/code": clone };
  const code = "developing-today/code";
  // realpathSync above canonicalizes base (e.g. /tmp -> /private/tmp), so
  // expectations are built from the canonical fixture paths.
  test("an in-clone symlink to an outside directory is rejected", () => {
    expect(() => resolveSessionDirectory("oidc", code, join(clone, "worktrees"), repoDirs)).toThrow(ValidationError);
    expect(() => resolveSessionDirectory("bearer", code, join(clone, "worktrees", "sub"), repoDirs)).toThrow(
      ValidationError,
    );
  });

  test("a dangling in-clone symlink pointing outside is rejected", () => {
    expect(() => resolveSessionDirectory("oidc", code, join(clone, "nixpkgs"), repoDirs)).toThrow(ValidationError);
  });

  test("an in-clone symlink pointing inside the clone is accepted and resolved", () => {
    expect(resolveSessionDirectory("oidc", code, join(clone, "local-link"), repoDirs)).toBe(inner);
  });

  test("'..' after a symlinked component pops the resolved parent", () => {
    // Lexically clone/worktrees/../inner stays inside the clone; the
    // kernel resolves worktrees first, so the real path is
    // base/inner, which does NOT exist inside the clone - the parent
    // of outside is base, so ../inner lands at base/inner (outside).
    expect(() => resolveSessionDirectory("oidc", code, `${clone}/worktrees/../inner`, repoDirs)).toThrow(
      ValidationError,
    );
    // And outside/sub/../sub resolves within the outside tree, still out.
    expect(() => resolveSessionDirectory("oidc", code, `${clone}/worktrees/sub/../sub`, repoDirs)).toThrow(
      ValidationError,
    );
  });

  test("a nonexistent candidate inside the clone is accepted lexically", () => {
    const candidate = join(clone, "new-dir", "deeper");
    expect(resolveSessionDirectory("oidc", code, candidate, repoDirs)).toBe(candidate);
  });

  test("a nonexistent candidate under an escaping symlink is rejected", () => {
    expect(() => resolveSessionDirectory("oidc", code, join(clone, "worktrees", "not-there"), repoDirs)).toThrow(
      ValidationError,
    );
  });

  test("a cyclic symlink is rejected by the depth limit, not expanded", () => {
    symlinkSync("loop/../loop", join(clone, "loop"), "dir");
    expect(() => resolveSessionDirectory("oidc", code, join(clone, "loop"), repoDirs)).toThrow(ValidationError);
    expect(() => resolveSessionDirectory("oidc", code, `${clone}/loop/../loop`, repoDirs)).toThrow(ValidationError);
  });

  test("a dangling-link expansion chain is bounded by the shared budget", () => {
    // l0 dangles; each lN names l(N-1) twice, so a per-recursion
    // depth limit alone permits exponential expansions (Codex round
    // 2). The shared budget must reject the chain outright.
    symlinkSync("missing-target", join(clone, "l0"), "dir");
    for (let n = 1; n <= 17; n++) {
      symlinkSync(`l${n - 1}/../l${n - 1}`, join(clone, `l${n}`), "dir");
    }
    expect(() => resolveSessionDirectory("oidc", code, join(clone, "l17"), repoDirs)).toThrow(ValidationError);
  });

  test("the clone root reached through a symlink is the same root", () => {
    const alias = join(base, "clone-alias");
    symlinkSync(clone, alias, "dir");
    expect(resolveSessionDirectory("oidc", code, alias, repoDirs)).toBe(clone);
    expect(resolveSessionDirectory("oidc", code, join(alias, "inner"), repoDirs)).toBe(inner);
  });
});

describe("origin_context_id (#16909 R2b)", () => {
  const prompt = "Fix the parser so trailing whitespace in a mark is rejected";

  test("a session request carries a supplied origin_context_id, trimmed", () => {
    const r = parseSessionRequest({ repo: "developing-today/code", prompt, origin_context_id: " ctx-1 " });
    expect(r.originContextId).toBe("ctx-1");
  });

  test("an absent or blank origin_context_id is undefined (no record is made)", () => {
    expect(parseSessionRequest({ repo: "developing-today/code", prompt }).originContextId).toBeUndefined();
    expect(
      parseSessionRequest({ repo: "developing-today/code", prompt, origin_context_id: "  " }).originContextId,
    ).toBeUndefined();
  });

  test("a non-string origin_context_id is a validation error", () => {
    expect(() => parseSessionRequest({ repo: "developing-today/code", prompt, origin_context_id: 7 })).toThrow(
      /origin_context_id/,
    );
  });

  test("a wake request carries a supplied origin_context_id", () => {
    const w = parseAgentWakeRequest({
      event: "message.created",
      address: "agent:xaltha",
      message_ids: [1],
      origin_context_id: "ctx-2",
    });
    expect(w.originContextId).toBe("ctx-2");
    const bare = parseAgentWakeRequest({ event: "message.created", address: "agent:xaltha", message_ids: [1] });
    expect(bare.originContextId).toBeUndefined();
  });
});
