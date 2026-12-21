import { describe, expect, test } from "bun:test";
import { APP_INSTALLED_REPOS, FLEET_REPOS, REPO_DIRS, REPO_QUEUES, loadConfig } from "../src/config.ts";

/** loadConfig needs no fixture secrets (#9028). */
const ENV = {};

describe("fleet config", () => {
  for (const value of ["abc", "4879.5", "0", "-1", "99999", "0x1234", "1e4"]) {
    test(`rejects invalid DISPATCH_PORT ${JSON.stringify(value)}`, () => {
      expect(() => loadConfig({ DISPATCH_PORT: value })).toThrow(`DISPATCH_PORT "${value}"`);
    });
  }

  test("keeps the default and accepts a decimal DISPATCH_PORT", () => {
    expect(loadConfig({ ...ENV }).port).toBe(4879);
    expect(loadConfig({ ...ENV, DISPATCH_PORT: "" }).port).toBe(4879);
    expect(loadConfig({ ...ENV, DISPATCH_PORT: "   " }).port).toBe(4879);
    expect(loadConfig({ ...ENV, DISPATCH_PORT: "4879" }).port).toBe(4879);
  });

  for (const value of [",", " , ,"]) {
    test(`rejects DISPATCH_HOSTS ${JSON.stringify(value)} when it has no hosts`, () => {
      expect(() => loadConfig({ DISPATCH_HOSTS: value })).toThrow(`DISPATCH_HOSTS "${value}"`);
    });
  }

  test("keeps a normal DISPATCH_HOSTS list unchanged", () => {
    expect(loadConfig({ ...ENV, DISPATCH_HOSTS: "0.0.0.0, 127.0.0.1" }).hosts).toEqual(["0.0.0.0", "127.0.0.1"]);
  });

  test("the allowlist default is exactly the six fleet repos", () => {
    expect([...FLEET_REPOS]).toEqual([
      "developing-today/code",
      "developing-today-forks/opencode",
      "developing-today-forks/openchamber",
      "dezren39/darwin-nix",
      "developing-today/zettel",
      "dezren39/dezren39",
    ]);
    expect(loadConfig({ ...ENV }).repoAllowlist).toEqual([...FLEET_REPOS]);
  });

  test("the queue broker defaults to the laptop tailnet broker (#9028)", () => {
    const c = loadConfig({});
    expect(c.queueBrokerUrl).toBe("http://100.99.113.103:4801");
    expect(c.queueBrokerTokenFile).toMatch(/\.config\/queue-broker\/token$/);
    expect(c.queueBrokerToken).toBeNull();
  });

  test("QUEUE_BROKER_URL is used verbatim, minus a trailing slash; token env wins over the file", () => {
    const c = loadConfig({
      QUEUE_BROKER_URL: "http://broker.test:4801/",
      QUEUE_BROKER_TOKEN: " tok ",
      QUEUE_BROKER_TOKEN_FILE: "/tmp/tok",
    });
    expect(c.queueBrokerUrl).toBe("http://broker.test:4801");
    expect(c.queueBrokerToken).toBe("tok");
    expect(c.queueBrokerTokenFile).toBe("/tmp/tok");
  });

  test("no Supabase config remains in the loaded config (#9028)", () => {
    const c = loadConfig({
      SUPABASE_URL: "https://fixture.supabase.co",
      SUPABASE_SERVICE_ROLE_KEY: "k",
    }) as unknown as Record<string, unknown>;
    expect(c.supabaseUrl).toBeUndefined();
    expect(c.supabaseServiceRoleKey).toBeUndefined();
  });

  test("every fleet repo has a queue and a session directory", () => {
    for (const repo of FLEET_REPOS) {
      expect(REPO_QUEUES[repo]).toBeTruthy();
      expect(REPO_DIRS[repo]).toMatch(/^\//);
    }
  });

  test("the new repos use their pilot queues and laptop checkouts", () => {
    expect(REPO_QUEUES["developing-today/zettel"]).toBe("repo-health-zettel-pilot");
    expect(REPO_QUEUES["dezren39/dezren39"]).toBe("repo-health-dezren39-pilot");
    expect(REPO_DIRS["developing-today/zettel"]).toBe("/home/user/git/zettel");
    expect(REPO_DIRS["dezren39/dezren39"]).toBe("/home/user/dezren39");
  });

  test("app installations: dezren39/darwin-nix is covered; zettel and dezren39/dezren39 are not", () => {
    expect(APP_INSTALLED_REPOS.has("dezren39/darwin-nix")).toBe(true);
    expect(APP_INSTALLED_REPOS.has("developing-today/zettel")).toBe(false);
    expect(APP_INSTALLED_REPOS.has("dezren39/dezren39")).toBe(false);
    for (const repo of APP_INSTALLED_REPOS) {
      expect(FLEET_REPOS).toContain(repo as (typeof FLEET_REPOS)[number]);
    }
  });

  test("placement guard is enabled only by the Nix wrapper and paths can be overridden", () => {
    expect(loadConfig({}).placementGuardEnabled).toBe(false);
    const configured = loadConfig({
      PM_DISPATCH_PLACEMENT_GUARD: "true",
      PM_DISPATCH_PLACEMENT_RECORD: "/nix/bin/placement-record",
      PM_DISPATCH_PLACEMENT_POLICY: "/nix/share/placement-policy.yaml",
      PM_DISPATCH_PLACEMENT_HARD_STOPS: "/state/hard-stops.json",
      QUOTA_CURRENT_PATH: "/state/quota-current.json",
    });
    expect(configured.placementGuardEnabled).toBe(true);
    expect(configured.placementRecordExecutable).toBe("/nix/bin/placement-record");
    expect(configured.placementPolicyFile).toBe("/nix/share/placement-policy.yaml");
    expect(configured.placementHardStopsFile).toBe("/state/hard-stops.json");
    expect(loadConfig({}).placementHardStopsFile).toBe("");
    expect(configured.quotaCurrentFile).toBe("/state/quota-current.json");
  });

  test("placement default model parses from PM_DISPATCH_PLACEMENT_DEFAULT_MODEL (oracle = parsed ModelRef)", () => {
    expect(loadConfig({}).placementDefaultModel).toBeNull();
    expect(loadConfig({ PM_DISPATCH_PLACEMENT_DEFAULT_MODEL: "  " }).placementDefaultModel).toBeNull();
    expect(loadConfig({ PM_DISPATCH_PLACEMENT_DEFAULT_MODEL: "_muse/claude-sonnet" }).placementDefaultModel).toEqual({
      providerID: "_muse",
      id: "claude-sonnet",
    });
    expect(() => loadConfig({ PM_DISPATCH_PLACEMENT_DEFAULT_MODEL: "noslash" })).toThrow(
      'PM_DISPATCH_PLACEMENT_DEFAULT_MODEL "noslash"',
    );
    expect(() => loadConfig({ PM_DISPATCH_PLACEMENT_DEFAULT_MODEL: " /claude-sonnet" })).toThrow(
      "PM_DISPATCH_PLACEMENT_DEFAULT_MODEL",
    );
  });
});
