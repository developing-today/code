import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test, type Page } from "@playwright/test";

// The VM runner carries a separate test-only bundle. A local checkout builds
// the same module from the web workspace with its installed dependencies.
let moduleUrl: string;
test.beforeAll(() => {
  const bundle = join(process.cwd(), "wrap-measurement.mjs");
  if ((process.env.PLAYWRIGHT_VM_TEST || process.env.NIX_BUILD_TOP) && !existsSync(bundle)) {
    throw new Error("Missing staged wrap-measurement.mjs");
  }
  const bytes = existsSync(bundle)
    ? readFileSync(bundle)
    : execFileSync("bun", ["build", "--target=browser", "--format=esm", "../web/src/wrap.ts"]);
  moduleUrl = "data:text/javascript;base64," + bytes.toString("base64");
});

async function measureContent(page: Page, text: string, font: string, width: number, height: number) {
  return page.evaluate(
    async ({ url, text, font, width, height }) => {
      const { measureContent } = await import(url);
      return measureContent(text, font, width, height);
    },
    { url: moduleUrl, text, font, width, height },
  );
}

test.describe("measureContent", () => {
  test("returns lineCount and height", async ({ page }) => {
    const result = await measureContent(page, "hello world", "13px monospace", 1000, 18);
    expect(result).toHaveProperty("lineCount");
    expect(result).toHaveProperty("height");
    expect(typeof result.lineCount).toBe("number");
    expect(typeof result.height).toBe("number");
  });

  test("single line of short text returns lineCount 1", async ({ page }) => {
    // Very wide width — should fit on one line
    const result = await measureContent(page, "hello", "13px monospace", 10000, 18);
    expect(result.lineCount).toBe(1);
  });

  test("empty text returns lineCount 0 or 1", async ({ page }) => {
    const result = await measureContent(page, "", "13px monospace", 1000, 18);
    // Empty text may be 0 or 1 lines depending on implementation
    expect(result.lineCount).toBeGreaterThanOrEqual(0);
    expect(result.lineCount).toBeLessThanOrEqual(1);
  });

  test("returns positive height for non-empty text", async ({ page }) => {
    const result = await measureContent(page, "hello\nworld\nfoo", "13px monospace", 1000, 18);
    expect(result.height).toBeGreaterThan(0);
  });

  test("height increases with more lines", async ({ page }) => {
    const oneLine = await measureContent(page, "hello", "13px monospace", 10000, 18);
    const threeLines = await measureContent(page, "hello\nworld\nfoo", "13px monospace", 10000, 18);
    expect(threeLines.height).toBeGreaterThan(oneLine.height);
  });

  test("narrow width causes more line wrapping", async ({ page }) => {
    const wide = await measureContent(page, "hello world this is a long line", "13px monospace", 10000, 18);
    const narrow = await measureContent(page, "hello world this is a long line", "13px monospace", 50, 18);
    expect(narrow.lineCount).toBeGreaterThan(wide.lineCount);
  });

  test("handles multiline text with newlines", async ({ page }) => {
    const text = "line one\nline two\nline three";
    const result = await measureContent(page, text, "13px monospace", 10000, 18);
    // With wide enough width, should have at least 3 lines (one per \n-delimited line)
    expect(result.lineCount).toBeGreaterThanOrEqual(3);
  });

  test("handles text with tabs", async ({ page }) => {
    const result = await measureContent(page, "hello\tworld", "13px monospace", 10000, 18);
    expect(result.lineCount).toBeGreaterThanOrEqual(1);
    expect(result.height).toBeGreaterThan(0);
  });

  test("handles unicode text", async ({ page }) => {
    const result = await measureContent(page, "Hello 世界 🌍", "13px monospace", 10000, 18);
    expect(result.lineCount).toBeGreaterThanOrEqual(1);
    expect(result.height).toBeGreaterThan(0);
  });
});
