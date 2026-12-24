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
