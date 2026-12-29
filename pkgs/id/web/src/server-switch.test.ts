import { describe, expect, it } from "vitest";
import { planServerSwitch } from "./server-switch";

describe("planServerSwitch (#26243)", () => {
  it("plans a full switch to a different https server", () => {
    expect(planServerSwitch("https://a.example", "https://b.example/", "h1", "h2")).toEqual({
      ok: true,
      plan: {
        targetOrigin: "https://b.example",
        steps: ["preserve-drafts", "refresh-identity", "reconnect-world-socket", "reload-changed-assets"],
      },
    });
  });

  it("skips the asset reload only when both hashes are known and equal", () => {
    const same = planServerSwitch("https://a.example", "https://b.example:8443", "h1", "h1");
    expect(same.ok && same.plan.steps).toEqual(["preserve-drafts", "refresh-identity", "reconnect-world-socket"]);
    expect(same.ok && same.plan.targetOrigin).toBe("https://b.example:8443");
    const unknown = planServerSwitch("https://a.example", "https://b.example", null, "h1");
    expect(unknown.ok && unknown.plan.steps).toContain("reload-changed-assets");
  });

  it("refuses the current server, however spelled", () => {
    expect(planServerSwitch("https://a.example", "https://a.example/", "h", "h")).toEqual({
      ok: false,
      reason: "same-server",
    });
    expect(planServerSwitch("https://a.example:443", "https://a.example", "h", "h")).toEqual({
      ok: false,
      reason: "same-server",
    });
  });

  it("refuses cleartext remotes but allows loopback development servers", () => {
    expect(planServerSwitch("https://a.example", "http://b.example", "h", "h")).toEqual({
      ok: false,
      reason: "insecure-target",
    });
    expect(planServerSwitch("https://a.example", "ftp://b.example", "h", "h")).toEqual({
      ok: false,
      reason: "insecure-target",
    });
    const local = planServerSwitch("https://a.example", "http://localhost:5173", "h", "h");
    expect(local.ok && local.plan.targetOrigin).toBe("http://localhost:5173");
  });

  it("refuses credentials, query, fragment, paths, and garbage", () => {
    expect(planServerSwitch("https://a.example", "https://user:pass@b.example", "h", "h")).toEqual({
      ok: false,
      reason: "credentials-in-target",
    });
    expect(planServerSwitch("https://a.example", "https://b.example/?token=x", "h", "h")).toEqual({
      ok: false,
      reason: "query-or-fragment-in-target",
    });
    expect(planServerSwitch("https://a.example", "https://b.example/#frag", "h", "h")).toEqual({
      ok: false,
      reason: "query-or-fragment-in-target",
    });
    expect(planServerSwitch("https://a.example", "https://b.example/app", "h", "h")).toEqual({
      ok: false,
      reason: "unparseable-target",
    });
    expect(planServerSwitch("https://a.example", "not a url", "h", "h")).toEqual({
      ok: false,
      reason: "unparseable-target",
    });
    expect(planServerSwitch("https://a.example", "", "h", "h")).toEqual({
      ok: false,
      reason: "unparseable-target",
    });
  });
});

import { executeServerSwitch } from "./server-switch";

describe("executeServerSwitch (#26243)", () => {
  const plan = {
    targetOrigin: "https://b.example",
    steps: ["preserve-drafts", "refresh-identity", "reconnect-world-socket"] as const,
  };

  it("runs every planned step in order with the target origin", async () => {
    const seen: string[] = [];
    const hook = (name: string) => async (origin: string) => {
      seen.push(`${name}@${origin}`);
    };
    const outcome = await executeServerSwitch(
      { targetOrigin: plan.targetOrigin, steps: [...plan.steps] },
      {
        "preserve-drafts": hook("preserve-drafts"),
        "refresh-identity": hook("refresh-identity"),
        "reconnect-world-socket": hook("reconnect-world-socket"),
      },
    );
    expect(outcome).toEqual({ ok: true, completed: [...plan.steps] });
    expect(seen).toEqual(plan.steps.map((s) => `${s}@https://b.example`));
  });

  it("runs nothing when a planned step has no hook", async () => {
    let ran = false;
    const outcome = await executeServerSwitch(
      { targetOrigin: plan.targetOrigin, steps: [...plan.steps] },
      {
        "preserve-drafts": () => {
          ran = true;
        },
      },
    );
    expect(ran).toBe(false);
    expect(outcome.ok).toBe(false);
    if (!outcome.ok) {
      expect(outcome.failedStep).toBe("refresh-identity");
      expect(outcome.completed).toEqual([]);
    }
  });

  it("stops at the failing step and reports the partial state", async () => {
    const seen: string[] = [];
    const outcome = await executeServerSwitch(
      { targetOrigin: plan.targetOrigin, steps: [...plan.steps] },
      {
        "preserve-drafts": () => {
          seen.push("preserve-drafts");
        },
        "refresh-identity": () => {
          throw new Error("identity service down");
        },
        "reconnect-world-socket": () => {
          seen.push("reconnect-world-socket");
        },
      },
    );
    expect(seen).toEqual(["preserve-drafts"]);
    expect(outcome.ok).toBe(false);
    if (!outcome.ok) {
      expect(outcome.failedStep).toBe("refresh-identity");
      expect(outcome.completed).toEqual(["preserve-drafts"]);
      expect(outcome.error).toBeInstanceOf(Error);
    }
  });
});
