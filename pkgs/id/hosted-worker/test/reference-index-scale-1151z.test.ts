// Scale locator parsing and schema contract tests for reference-index (#9115, #12805, #20785).
import assert from "node:assert/strict";
import { test } from "node:test";
import {
  DEFAULT_UNREFERENCED_PAGE_LIMIT,
  parseLocator,
  REFERENCE_INDEX_SCHEMA_STATEMENTS,
} from "../src/reference-index.ts";
import { FailClosed } from "../src/routing.ts";

test("parseLocator validates 1,000 canonical r2/, laptop/, and drive/ locators", () => {
  assert.equal(DEFAULT_UNREFERENCED_PAGE_LIMIT, 500);
  assert.ok(REFERENCE_INDEX_SCHEMA_STATEMENTS.length > 0);

  const tags = ["r2", "laptop", "drive"] as const;
  for (let i = 0; i < 1000; i++) {
    const tag = tags[i % tags.length];
    const locator = `${tag}/tenant-${i % 32}/obj-${String(i).padStart(4, "0")}.bin`;
    assert.equal(parseLocator(locator), locator);
  }
});

test("parseLocator fails closed on unknown tags, empty suffixes, spaces, and control bytes", () => {
  const invalid = [
    "",
    "r2",
    "r2/",
    "laptop/",
    "drive/",
    "s3/bucket/key",
    "https://example.com/blob",
    "/r2/leading-slash",
    "r2/has space.bin",
    "laptop/has\ttab.bin",
    "drive/has\nnewline.bin",
    "r2/null\u0000byte",
    "r2/ctrl\u001fbyte",
    "r2/del\u007fbyte",
  ];

  for (const raw of invalid) {
    assert.throws(
      () => parseLocator(raw),
      (err: unknown) =>
        err instanceof FailClosed && err.status === 400 && err.code === "invalid_locator",
      `expected FailClosed invalid_locator for ${JSON.stringify(raw)}`,
    );
  }
});
