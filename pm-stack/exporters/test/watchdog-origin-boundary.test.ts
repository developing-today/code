// Regression tests for #10630's watchdog origin-allowlist boundary gaps
// (verified on the issue 2026-12-05, comments 7445574997 / 7445586607).
// Oracle: an allowlist origin admits exactly the URLs whose parsed
// origin (scheme + host + port) equals it, and a cookie domain matches
// an allowlist host only at a DNS-label boundary — lookalike hosts
// (fixture.invalid.attacker.invalid, attackerfixture.invalid) and
// userinfo tricks must never pass, while the exact origin, its paths,
// and parent/subdomain cookie scopes keep working.
import { describe, expect, test } from "bun:test";
import {
  cookieDomainMatchesHost,
  pickAllowlistTarget,
  urlExtendsUrl,
  urlMatchesAnyOrigin,
  urlMatchesOrigin,
} from "../src/watchdog.ts";

describe("urlMatchesOrigin (#10630)", () => {
  test("admits the exact origin and its paths", () => {
    expect(urlMatchesOrigin("https://fixture.invalid/", "https://fixture.invalid")).toBe(true);
    expect(urlMatchesOrigin("https://fixture.invalid/login?x=1", "https://fixture.invalid")).toBe(true);
    expect(urlMatchesOrigin("https://fixture.invalid:443/", "https://fixture.invalid")).toBe(true);
  });
  test("rejects lookalike and trick URLs", () => {
    expect(urlMatchesOrigin("https://fixture.invalid.attacker.invalid/login", "https://fixture.invalid")).toBe(false);
    expect(urlMatchesOrigin("https://fixture.invalid@evil.invalid/", "https://fixture.invalid")).toBe(false);
    expect(urlMatchesOrigin("http://fixture.invalid/", "https://fixture.invalid")).toBe(false);
    expect(urlMatchesOrigin("https://fixture.invalid:8443/", "https://fixture.invalid")).toBe(false);
    expect(urlMatchesOrigin("not a url", "https://fixture.invalid")).toBe(false);
    expect(urlMatchesOrigin("", "https://fixture.invalid")).toBe(false);
  });
  test("any-origin scan rejects lookalikes of every entry", () => {
    const origins = ["https://a.invalid", "https://b.invalid"];
    expect(urlMatchesAnyOrigin("https://b.invalid/x", origins)).toBe(true);
    expect(urlMatchesAnyOrigin("https://b.invalid.evil.invalid/x", origins)).toBe(false);
  });
  test("pickAllowlistTarget skips a lookalike page for the real one", () => {
    const targets = [
      { type: "page", url: "https://fixture.invalid.attacker.invalid/login", webSocketDebuggerUrl: "ws://x/1" },
      { type: "page", url: "https://fixture.invalid/home", webSocketDebuggerUrl: "ws://x/2" },
    ];
    expect(pickAllowlistTarget(targets, ["https://fixture.invalid"])?.webSocketDebuggerUrl).toBe("ws://x/2");
    expect(pickAllowlistTarget([targets[0]!], ["https://fixture.invalid"])).toBeNull();
  });
});

describe("urlExtendsUrl (#10630 rung-3 tab recognition)", () => {
  test("admits the login URL, its query, and subpaths on the same origin", () => {
    expect(urlExtendsUrl("https://fixture.invalid/login", "https://fixture.invalid/login")).toBe(true);
    expect(urlExtendsUrl("https://fixture.invalid/login?done=1", "https://fixture.invalid/login")).toBe(true);
    expect(urlExtendsUrl("https://fixture.invalid/login/callback", "https://fixture.invalid/login")).toBe(true);
  });
  test("rejects sibling paths and lookalike origins", () => {
    expect(urlExtendsUrl("https://fixture.invalid/loginevil", "https://fixture.invalid/login")).toBe(false);
    expect(urlExtendsUrl("https://fixture.invalid.attacker.invalid/login", "https://fixture.invalid/login")).toBe(
      false,
    );
  });
});

describe("cookieDomainMatchesHost (#10630)", () => {
  test("admits exact, parent, and subdomain scopes", () => {
    expect(cookieDomainMatchesHost("fixture.invalid", "fixture.invalid")).toBe(true);
    expect(cookieDomainMatchesHost(".fixture.invalid", "fixture.invalid")).toBe(true);
    expect(cookieDomainMatchesHost("fixture.invalid", "admin.fixture.invalid")).toBe(true);
    expect(cookieDomainMatchesHost("admin.fixture.invalid", "fixture.invalid")).toBe(true);
    expect(cookieDomainMatchesHost("Fixture.INVALID", "fixture.invalid")).toBe(true);
  });
  test("rejects same-name attacker domains without a label boundary", () => {
    expect(cookieDomainMatchesHost("attackerfixture.invalid", "fixture.invalid")).toBe(false);
    expect(cookieDomainMatchesHost("fixture.invalid", "attackerfixture.invalid")).toBe(false);
    expect(cookieDomainMatchesHost("", "fixture.invalid")).toBe(false);
  });
});
