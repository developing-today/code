import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";

describe("hosted DNS deployment switch", () => {
  const edgeDir = join(import.meta.dir, "../edge");
  const wrangler = readFileSync(join(edgeDir, "wrangler.jsonc"), "utf8");
  const versionConfig = readFileSync(join(edgeDir, "cloudflare.config.ts"), "utf8");

  test("turns DNS pages on in Wrangler and Workers Versions configuration", () => {
    expect(wrangler).toContain('"DNS_PAGES": "on"');
    expect(versionConfig).toContain('DNS_PAGES: bindings.text("on")');
  });
});
