import { describe, expect, test } from "bun:test";
import { enforcePlacementGuard, placementForModel, type PlacementCommand } from "../src/placement-guard.ts";

describe("pm-dispatch placement guard (issue #2732; oracle = placement-record argv and JSON contract)", () => {
  test("bare OpenCode Go resolves and pins the active account before seating", () => {
    const calls: PlacementCommand[] = [];
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
      },
      {
        taskId: 14492,
        repo: "developing-today/code",
        model: { providerID: "opencode-go", id: "gpt-5.6-luna" },
        activeGoAccountLabel: "popesdrew",
      },
      (command) => {
        calls.push(command);
        return {
          status: 0,
          stdout:
            '{"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}\n',
          stderr: "",
        };
      },
    );

    expect(result).toEqual({
      poolId: "opencode-go.popesdrew",
      sessionModel: { providerID: "opencode-go.popesdrew", id: "gpt-5.6-luna" },
    });
    expect(calls).toHaveLength(1);
    expect(calls[0]).toEqual({
      args: [
        "--policy",
        "/policy/placement-policy.yaml",
        "--answers",
        "/dev/stdin",
        "--quota-current",
        "/state/quota-current.json",
        "--pool",
        "opencode-go.popesdrew",
      ],
      input: JSON.stringify({
        task: "queue task 14492 / developing-today/code",
        q2_needs_local_or_secrets: true,
      }),
    });
  });

  test("monthly guard refusal is logged verbatim and prevents seating (oracle = placement-record stderr)", () => {
    const refusal =
      'placement-record: monthly-guard refusal: option "opencode-session" on pool "opencode-go.popesdrew" refused (monthly 98.4% at/above 97% threshold [source: monthly-guard])';
    const errors: string[] = [];
    expect(() =>
      enforcePlacementGuard(
        {
          enabled: true,
          executable: "placement-record",
          policyFile: "/policy/placement-policy.yaml",
          quotaCurrentFile: "/state/quota-current.json",
          logError: (line) => errors.push(line),
        },
        {
          taskId: 8,
          repo: "developing-today/code",
          model: { providerID: "opencode-go", id: "gpt-5.6-luna" },
          activeGoAccountLabel: "popesdrew",
        },
        () => ({ status: 1, stdout: "", stderr: `${refusal}\n` }),
      ),
    ).toThrow(refusal);
    expect(errors).toEqual([refusal]);
  });

  test("ClinePass uses its quota-current service id (oracle = serviceId in quota-current.json)", () => {
    const calls: PlacementCommand[] = [];
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
      },
      { taskId: 2, repo: "developing-today/code", model: { providerID: "cline-pass", id: "claude-sonnet" } },
      (command) => {
        calls.push(command);
        return {
          status: 0,
          stdout:
            '{"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
          stderr: "",
        };
      },
    );
    expect(result).toEqual({
      poolId: "cline-pass",
      sessionModel: { providerID: "cline-pass", id: "claude-sonnet" },
    });
    expect(calls[0]?.args.at(-1)).toBe("cline-pass");
  });

  test("B4 last-known reliance is written to the dispatcher log (oracle = placement-record B4 field)", () => {
    const logged: string[] = [];
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        logError: (line) => logged.push(line),
      },
      {
        taskId: 9,
        repo: "developing-today/code",
        model: { providerID: "opencode-go", id: "gpt-5.6-luna" },
        activeGoAccountLabel: "popesdrew",
      },
      () => ({
        status: 0,
        stdout:
          '{"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review","b4_unknown_read_relied_on":true}',
        stderr: 'placement-record: B4 last-known quota relied on for pool "opencode-go.popesdrew"',
      }),
    );
    expect(result?.poolId).toBe("opencode-go.popesdrew");
    expect(logged).toEqual([
      'placement-record: {"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review","b4_unknown_read_relied_on":true}',
      'placement-record: B4 last-known quota relied on for pool "opencode-go.popesdrew"',
    ]);
  });

  test("disabled guard and non-covered providers do not invoke the helper", () => {
    let calls = 0;
    const command = () => {
      calls += 1;
      return { status: 0, stdout: "", stderr: "" };
    };
    const logged: string[] = [];
    const config = {
      enabled: true,
      executable: "placement-record",
      policyFile: "/policy/placement-policy.yaml",
      quotaCurrentFile: "/state/quota-current.json",
      logError: (line: string) => logged.push(line),
    };

    expect(
      enforcePlacementGuard({ ...config, enabled: false }, { taskId: 1, repo: "r", model: null }, command),
    ).toBeNull();
    expect(
      enforcePlacementGuard(
        config,
        { taskId: 2, repo: "r", model: { providerID: "anthropic", id: "claude-sonnet" } },
        command,
      ),
    ).toBeNull();
    expect(calls).toBe(0);
    // The unmapped-provider seating is counted even though the helper never ran.
    expect(logged).toEqual(["placement-guard: skipped: provider anthropic has no pool mapping for queue task 2 / r"]);
  });

  test("bare Go fails closed when its active console account cannot be mapped", () => {
    let calls = 0;
    expect(() =>
      enforcePlacementGuard(
        {
          enabled: true,
          executable: "placement-record",
          policyFile: "/policy/placement-policy.yaml",
          quotaCurrentFile: "/state/quota-current.json",
        },
        { taskId: 3, repo: "developing-today/code", model: { providerID: "opencode-go", id: "gpt-5.6-luna" } },
        () => {
          calls += 1;
          return { status: 0, stdout: "{}", stderr: "" };
        },
      ),
    ).toThrow("cannot identify the active OpenCode Go account");
    expect(calls).toBe(0);
  });

  test("null-model seating is skipped and counted in the dispatcher log (oracle = skipped log line)", () => {
    const logged: string[] = [];
    let calls = 0;
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        logError: (line) => logged.push(line),
      },
      { taskId: 4, repo: "developing-today/code", model: null },
      () => {
        calls += 1;
        return { status: 0, stdout: "", stderr: "" };
      },
    );
    expect(result).toBeNull();
    expect(calls).toBe(0);
    expect(logged).toEqual([
      "placement-guard: skipped: no model in request (default route unresolved) for queue task 4 / developing-today/code",
    ]);
  });

  test("null-model seating resolves the configured default route before the guard and is recorded (oracle = helper pool argv + logged lines)", () => {
    const logged: string[] = [];
    const calls: PlacementCommand[] = [];
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        defaultModel: { providerID: "_muse", id: "claude-sonnet" },
        logError: (line) => logged.push(line),
      },
      { taskId: 41, repo: "developing-today/code", model: null },
      (command) => {
        calls.push(command);
        return {
          status: 0,
          stdout:
            '{"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
          stderr: "",
        };
      },
    );
    expect(calls).toHaveLength(1);
    expect(calls[0]?.args).toContain("meta");
    expect(calls[0]?.args[calls[0]!.args.indexOf("--pool") + 1]).toBe("meta");
    // The caller seats the session on the returned placement, so the
    // recorded pool is the route the launch actually takes.
    expect(result?.poolId).toBe("meta");
    expect(result?.sessionModel).toEqual({ providerID: "_muse", id: "claude-sonnet" });
    expect(logged).toEqual([
      "placement-guard: default route resolved to _muse/claude-sonnet for queue task 41 / developing-today/code",
      'placement-record: {"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
    ]);
  });

  test("null-model seating whose default route has no pool mapping stays skipped (oracle = skipped log line)", () => {
    const logged: string[] = [];
    let calls = 0;
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        defaultModel: { providerID: "anthropic", id: "claude-sonnet" },
        logError: (line) => logged.push(line),
      },
      { taskId: 42, repo: "developing-today/code", model: null },
      () => {
        calls += 1;
        return { status: 0, stdout: "", stderr: "" };
      },
    );
    expect(result).toBeNull();
    expect(calls).toBe(0);
    expect(logged).toEqual([
      "placement-guard: default route resolved to anthropic/claude-sonnet for queue task 42 / developing-today/code",
      "placement-guard: skipped: provider anthropic has no pool mapping for queue task 42 / developing-today/code",
    ]);
  });

  test("an explicit model wins over the configured default route (oracle = helper pool argv, no resolved line)", () => {
    const logged: string[] = [];
    const calls: PlacementCommand[] = [];
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        defaultModel: { providerID: "_muse", id: "claude-sonnet" },
        logError: (line) => logged.push(line),
      },
      { taskId: 43, repo: "developing-today/code", model: { providerID: "cline-pass", id: "claude-sonnet" } },
      (command) => {
        calls.push(command);
        return {
          status: 0,
          stdout:
            '{"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
          stderr: "",
        };
      },
    );
    expect(calls).toHaveLength(1);
    expect(calls[0]?.args[calls[0]!.args.indexOf("--pool") + 1]).toBe("cline-pass");
    expect(result?.poolId).toBe("cline-pass");
    expect(logged).toEqual([
      'placement-record: {"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
    ]);
  });

  test("unmapped-provider seating is skipped and counted in the dispatcher log (oracle = skipped log line)", () => {
    const logged: string[] = [];
    let calls = 0;
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        logError: (line) => logged.push(line),
      },
      { taskId: 5, repo: "developing-today/code", model: { providerID: "anthropic", id: "claude-sonnet" } },
      () => {
        calls += 1;
        return { status: 0, stdout: "", stderr: "" };
      },
    );
    expect(result).toBeNull();
    expect(calls).toBe(0);
    expect(logged).toEqual([
      "placement-guard: skipped: provider anthropic has no pool mapping for queue task 5 / developing-today/code",
    ]);
  });

  test("the emitted record is written to the dispatcher log with all #4986 fields (oracle = the logged record line)", () => {
    const logged: string[] = [];
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        logError: (line) => logged.push(line),
      },
      { taskId: 21, repo: "developing-today/code", model: { providerID: "cline-pass", id: "claude-sonnet" } },
      () => ({
        status: 0,
        stdout:
          '{"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
        stderr: "",
      }),
    );
    expect(result?.poolId).toBe("cline-pass");
    expect(logged).toEqual([
      'placement-record: {"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
    ]);
  });

  test("a record missing pool_read_at or supervision fails the launch (oracle = thrown error)", () => {
    expect(() =>
      enforcePlacementGuard(
        {
          enabled: true,
          executable: "placement-record",
          policyFile: "/policy/placement-policy.yaml",
          quotaCurrentFile: "/state/quota-current.json",
          logError: () => {},
        },
        { taskId: 22, repo: "developing-today/code", model: { providerID: "cline-pass", id: "claude-sonnet" } },
        () => ({ status: 0, stdout: '{"option":"opencode-session","rule":"R4"}', stderr: "" }),
      ),
    ).toThrow("placement-record: record is missing pool_read_at or supervision");
  });

  test("hard-stops registry is passed to the helper when configured (oracle = argv)", () => {
    const calls: PlacementCommand[] = [];
    enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        hardStopsFile: "/state/hard-stops.json",
        logError: () => {},
      },
      { taskId: 23, repo: "developing-today/code", model: { providerID: "cline-pass", id: "claude-sonnet" } },
      (command) => {
        calls.push(command);
        return {
          status: 0,
          stdout:
            '{"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
          stderr: "",
        };
      },
    );
    expect(calls).toHaveLength(1);
    expect(calls[0]?.args.slice(-2)).toEqual(["--hard-stops", "/state/hard-stops.json"]);
  });

  test("hard-stop refusal is logged verbatim and prevents seating (oracle = placement-record stderr)", () => {
    const refusal =
      'placement-record: monthly-guard refusal: option "opencode-session" on pool "cline-pass" refused (steward hard-stop in effect (monthly 12.0%) [source: hard-stop])';
    const errors: string[] = [];
    expect(() =>
      enforcePlacementGuard(
        {
          enabled: true,
          executable: "placement-record",
          policyFile: "/policy/placement-policy.yaml",
          quotaCurrentFile: "/state/quota-current.json",
          hardStopsFile: "/state/hard-stops.json",
          logError: (line) => errors.push(line),
        },
        { taskId: 24, repo: "developing-today/code", model: { providerID: "cline-pass", id: "claude-sonnet" } },
        () => ({ status: 1, stdout: "", stderr: `${refusal}\n` }),
      ),
    ).toThrow(refusal);
    expect(errors).toEqual([refusal]);
  });

  test("Meta providers map to the meta pool (oracle = serviceIdFor in quota-gather-map.ts: _muse/meta -> meta)", () => {
    expect(placementForModel({ providerID: "_muse", id: "gpt-5.6-luna" })).toEqual({
      poolId: "meta",
      sessionModel: { providerID: "_muse", id: "gpt-5.6-luna" },
    });
    expect(placementForModel({ providerID: "meta", id: "gpt-5.6-luna" })).toEqual({
      poolId: "meta",
      sessionModel: { providerID: "meta", id: "gpt-5.6-luna" },
    });
  });

  test("opendesign maps to its own pool (oracle = serviceIdFor in quota-gather-map.ts: opendesign -> opendesign)", () => {
    expect(placementForModel({ providerID: "opendesign", id: "claude-sonnet" })).toEqual({
      poolId: "opendesign",
      sessionModel: { providerID: "opendesign", id: "claude-sonnet" },
    });
  });

  test("_commandcode maps to its own pool (oracle = serviceIdFor in quota-gather-map.ts: _commandcode -> _commandcode)", () => {
    expect(placementForModel({ providerID: "_commandcode", id: "claude-sonnet" })).toEqual({
      poolId: "_commandcode",
      sessionModel: { providerID: "_commandcode", id: "claude-sonnet" },
    });
  });

  test("a mapped Meta launch passes --pool meta to the helper (oracle = placement-record argv)", () => {
    const calls: PlacementCommand[] = [];
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        logError: () => {},
      },
      { taskId: 31, repo: "developing-today/code", model: { providerID: "_muse", id: "gpt-5.6-luna" } },
      (command) => {
        calls.push(command);
        return {
          status: 0,
          stdout:
            '{"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
          stderr: "",
        };
      },
    );
    expect(result?.poolId).toBe("meta");
    expect(calls).toHaveLength(1);
    expect(calls[0]?.args.at(-1)).toBe("meta");
  });

  test("_openai stays skipped: its pool is credential-split (oracle = openaiPoolServiceId in quota-gather-map.ts)", () => {
    expect(placementForModel({ providerID: "_openai", id: "gpt-5.6-luna" })).toBeNull();
    const logged: string[] = [];
    let calls = 0;
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        logError: (line) => logged.push(line),
      },
      { taskId: 32, repo: "developing-today/code", model: { providerID: "_openai", id: "gpt-5.6-luna" } },
      () => {
        calls += 1;
        return { status: 0, stdout: "", stderr: "" };
      },
    );
    expect(result).toBeNull();
    expect(calls).toBe(0);
    expect(logged).toEqual([
      "placement-guard: skipped: provider _openai has no pool mapping for queue task 32 / developing-today/code",
    ]);
  });

  test("canonical _antigravity maps gemini models to the gemini pool (oracle = antigravityPoolForModel in quota-gather-map.ts: _antigravity + gemini* -> _antigravity.gemini)", () => {
    expect(placementForModel({ providerID: "_antigravity", id: "gemini-3-pro" })).toEqual({
      poolId: "_antigravity.gemini",
      sessionModel: { providerID: "_antigravity", id: "gemini-3-pro" },
    });
  });

  test("canonical _antigravity maps non-gemini models to the claude-gpt pool (oracle = antigravityPoolForModel: _antigravity + non-gemini -> _antigravity.claude-gpt)", () => {
    expect(placementForModel({ providerID: "_antigravity", id: "claude-sonnet" })).toEqual({
      poolId: "_antigravity.claude-gpt",
      sessionModel: { providerID: "_antigravity", id: "claude-sonnet" },
    });
    expect(placementForModel({ providerID: "_antigravity", id: "gpt-5.6-luna" })).toEqual({
      poolId: "_antigravity.claude-gpt",
      sessionModel: { providerID: "_antigravity", id: "gpt-5.6-luna" },
    });
  });

  test("legacy antigravity maps to the antigravity-direct split pools (oracle = antigravityPoolForModel legacy branch in quota-gather-map.ts)", () => {
    expect(placementForModel({ providerID: "antigravity", id: "gemini-3-pro" })).toEqual({
      poolId: "antigravity-direct.gemini",
      sessionModel: { providerID: "antigravity", id: "gemini-3-pro" },
    });
    expect(placementForModel({ providerID: "antigravity", id: "claude-sonnet" })).toEqual({
      poolId: "antigravity-direct.claude-gpt",
      sessionModel: { providerID: "antigravity", id: "claude-sonnet" },
    });
  });

  test("a mapped antigravity launch passes its split pool to the helper (oracle = placement-record argv)", () => {
    const calls: PlacementCommand[] = [];
    const result = enforcePlacementGuard(
      {
        enabled: true,
        executable: "placement-record",
        policyFile: "/policy/placement-policy.yaml",
        quotaCurrentFile: "/state/quota-current.json",
        logError: () => {},
      },
      { taskId: 33, repo: "developing-today/code", model: { providerID: "_antigravity", id: "gemini-3-pro" } },
      (command) => {
        calls.push(command);
        return {
          status: 0,
          stdout:
            '{"option":"opencode-session","rule":"R4","pool_read_at":"2026-11-28T00:00:00Z","supervision":"Dispatcher + babysitter rounds + Muse review"}',
          stderr: "",
        };
      },
    );
    expect(result?.poolId).toBe("_antigravity.gemini");
    expect(calls).toHaveLength(1);
    expect(calls[0]?.args.at(-1)).toBe("_antigravity.gemini");
  });
});
