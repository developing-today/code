import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { renderMultiArchInstallerScript, matchPublicEnrollLinkPath } from "../src/enroll-links.ts";
import { renderHostsPage } from "../src/hosts-ui.ts";
import { renderPoolsPage } from "../src/pools-ui.ts";
import { renderEnrollPage } from "../src/enroll-ui.ts";
import { safeReturnPath } from "../src/oauth-pkce.ts";
import type { ResolvedPrincipal } from "../src/front-door.ts";

const OWNER: ResolvedPrincipal = {
  accountId: "acc-owner",
  bindingId: "bind-owner",
  providerSub: "sub-owner",
  issuer: "https://accounts.google.com",
  roles: ["owner"],
  authMethod: "google",
} as ResolvedPrincipal;

const CAN_MANAGE = { canManage: (p: ResolvedPrincipal) => p.roles.includes("owner") };

test("oracle: multi-arch shortlink installer detects linux/darwin & x86_64/arm64, enforces requirements, verifies sha256, and runs fleet enroll", () => {
  const script = renderMultiArchInstallerScript(
    {
      slug: "gpu-box",
      kind: "host",
      label: "GPU Box",
      clientNamePrefix: "gpu",
      scopes: ["mcpx", "hosts:read"],
      expectedCapabilities: ["shell", "gpu"],
      disallowExtraCapabilities: false,
      autoPools: ["gpu-pool"],
      systemReqs: { min_ram_mb: 4096, min_disk_gb: 20, required_bins: ["git"], allowed_arches: ["x86_64", "aarch64"] },
      maxUses: 5,
      usesCount: 0,
      expiresAt: 9999999999,
      revokedAt: null,
      createdAt: 1,
      curlUrl: "https://mcpx.security.cab/e/gpu-box",
      browserUrl: "https://pm.security.cab/e/gpu-box",
      curlCommand: "curl -fsSL https://mcpx.security.cab/e/gpu-box | sh",
    },
    "https://mcpx.security.cab",
  );
  expect(script).toContain("#!/bin/sh");
  expect(script).toContain("x86_64|amd64) ARCH=\"x86_64\"");
  expect(script).toContain("aarch64|arm64) ARCH=\"aarch64\"");
  expect(script).toContain("MIN_RAM_MB=4096");
  expect(script).toContain("MIN_DISK_GB=20");
  expect(script).toContain("SHA-256 mismatch");
  expect(script).toContain("--host");
  expect(script).toContain("host connect --autosync --once");
  expect(matchPublicEnrollLinkPath("/e/gpu-box")).toEqual({ slug: "gpu-box", redeem: false });
  expect(matchPublicEnrollLinkPath("/e/gpu-box/redeem")).toEqual({ slug: "gpu-box", redeem: true });
});

test("oracle: /settings/{hosts,pools,enroll} UI pages enforce nonce CSP, zero innerHTML, zero web storage, and camera QR button", async () => {
  const origin = "https://pm.security.cab";
  const pages = [
    renderHostsPage(new Request(`${origin}/settings/hosts`), OWNER, CAN_MANAGE, origin),
    renderPoolsPage(new Request(`${origin}/settings/pools`), OWNER, CAN_MANAGE, origin),
    renderEnrollPage(new Request(`${origin}/settings/enroll?user_code=ABCD-EFGH`), OWNER, CAN_MANAGE, origin),
  ];
  for (const res of pages) {
    expect(res.status).toBe(200);
    expect(res.headers.get("cache-control")).toBe("no-store");
    const csp = res.headers.get("content-security-policy") ?? "";
    expect(csp).toContain("default-src 'none'");
    expect(csp).toContain("script-src 'nonce-");
    const html = await res.text();
    expect(html).not.toMatch(/\.innerHTML\s*=/);
    expect(html).not.toMatch(/\.outerHTML\s*=/);
    expect(html).not.toMatch(/insertAdjacentHTML/);
    expect(html).not.toContain("localStorage");
    expect(html).not.toContain("sessionStorage");
    expect(html).not.toContain("indexedDB");
  }
  const enrollHtml = await renderEnrollPage(
    new Request(`${origin}/settings/enroll?user_code=ABCD-EFGH`),
    OWNER,
    CAN_MANAGE,
    origin,
  ).text();
  expect(enrollHtml).toContain("Scan QR with camera");
  expect(enrollHtml).toContain("getUserMedia");
  expect(enrollHtml).toContain("ABCD-EFGH");

  expect(safeReturnPath("/settings/hosts")).toBe("/settings/hosts");
  expect(safeReturnPath("/settings/pools")).toBe("/settings/pools");
  expect(safeReturnPath("/settings/enroll")).toBe("/settings/enroll");

  const workerSrc = readFileSync(fileURLToPath(new URL("../src/worker.ts", import.meta.url).href), "utf8");
  expect(workerSrc).not.toContain("cloudflare:workers");
});

test("oracle: normalizeHostConfig validates allowAsHost, expectedCapabilities, disallowExtraCapabilities, and autoPools", async () => {
  const { normalizeHostConfig } = await import("../src/mcpx-host-config.ts");
  expect(
    normalizeHostConfig({
      allowAsHost: true,
      expectedCapabilities: ["shell", "opencode", "shell"],
      disallowExtraCapabilities: true,
      autoPools: ["builders"],
    }),
  ).toEqual({
    allowAsHost: true,
    expectedCapabilities: ["shell", "opencode"],
    disallowExtraCapabilities: true,
    autoPools: ["builders"],
  });
  expect(normalizeHostConfig({ expectedCapabilities: ["../bad"] })).toBeNull();
  expect(normalizeHostConfig(null)).toBeNull();
});
