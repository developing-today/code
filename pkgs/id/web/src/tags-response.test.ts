// Regression tests for the /api/tags response parser (#7841).
// Oracle: the acceptance shapes from issue #7841 — both documented
// control shapes parse; every malformed shape fails closed (null)
// instead of being rendered, coerced, or treated as "no tags".
import { describe, expect, it } from "vitest";
import { fileOrigin, parseTagsResponse, parseTagWsEvent, shortId, tagProvenance } from "./tags-response";

describe("parseTagsResponse control shapes", () => {
  it("parses the object form and keeps string and null values", () => {
    expect(
      parseTagsResponse({
        tags: [
          { key: "project", value: "alpha" },
          { key: "created", value: "2026-01-01" },
          { key: "plain", value: null },
        ],
      }),
    ).toEqual([
      { key: "project", value: "alpha" },
      { key: "created", value: "2026-01-01" },
      { key: "plain", value: null },
    ]);
  });

  it("parses the flat array form", () => {
    expect(parseTagsResponse([{ key: "project", value: "alpha" }])).toEqual([{ key: "project", value: "alpha" }]);
  });

  it("parses an empty tag list as an empty array, not a failure", () => {
    expect(parseTagsResponse({ tags: [] })).toEqual([]);
    expect(parseTagsResponse([])).toEqual([]);
  });

  it("normalizes a missing value to null", () => {
    expect(parseTagsResponse([{ key: "plain" }])).toEqual([{ key: "plain", value: null }]);
  });
});

describe("parseTagsResponse fails closed on wrong shapes", () => {
  it.each([
    ["empty object", {}],
    ["null body", null],
    ["bare string", "abc"],
    ["tags is a string", { tags: "abc" }],
    ["tags is null", { tags: null }],
    ["null entry", [null]],
    ["numeric key", [{ key: 42, value: "x" }]],
    ["object value", [{ key: "note", value: { a: 1 } }]],
    ["numeric value", [{ key: "note", value: 7 }]],
    ["bare string entry", ["project"]],
    ["numeric author", [{ key: "note", value: "x", author: 7 }]],
    ["empty author", [{ key: "note", value: "x", author: "" }]],
    ["string timestamp", [{ key: "note", value: "x", timestamp: "1700000000000000" }]],
    ["negative timestamp", [{ key: "note", value: "x", timestamp: -1 }]],
    ["fractional timestamp", [{ key: "note", value: "x", timestamp: 1.5 }]],
  ])("rejects %s", (_name, raw) => {
    expect(parseTagsResponse(raw)).toBeNull();
  });
});

// Provenance and upload origin (#26228). Oracle: the GET /api/tags wire
// shape from id-web's TagResponse — subject, key, value, timestamp in
// microseconds since the epoch, and the writing author's id.
const AUTHOR = "a1b2c3d4e5f60718293a4b5c6d7e8f90a1b2c3d4e5f60718293a4b5c6d7e8f90";

describe("tag provenance and upload origin (#26228)", () => {
  it("keeps author and timestamp when the server sends them", () => {
    expect(
      parseTagsResponse([
        { subject: "a.md", key: "project", value: "alpha", timestamp: 1765929600000000, author: AUTHOR },
      ]),
    ).toEqual([{ key: "project", value: "alpha", timestamp: 1765929600000000, author: AUTHOR }]);
  });

  it("leaves provenance out when the server sends none", () => {
    const [tag] = parseTagsResponse([{ key: "project", value: "alpha" }]) ?? [];
    expect(tag).toEqual({ key: "project", value: "alpha" });
    expect("author" in tag).toBe(false);
    expect("timestamp" in tag).toBe(false);
    expect(tagProvenance(tag)).toBeNull();
  });

  it("describes who applied a tag and when, in UTC", () => {
    expect(tagProvenance({ key: "k", value: null, author: AUTHOR, timestamp: 1765929600000000 })).toBe(
      "set by a1b2c3d4… on 2025-12-17 00:00 UTC",
    );
    expect(tagProvenance({ key: "k", value: null, author: "node-alpha" })).toBe("set by node-alpha");
    expect(tagProvenance({ key: "k", value: null, timestamp: 1765929660000000 })).toBe("on 2025-12-17 00:01 UTC");
    expect(tagProvenance({ key: "k", value: null, timestamp: 0 })).toBeNull();
  });

  it("finds the upload origin and ignores an empty one", () => {
    expect(
      fileOrigin([
        { key: "project", value: "alpha" },
        { key: "origin", value: "node-alpha" },
      ]),
    ).toBe("node-alpha");
    expect(fileOrigin([{ key: "project", value: "alpha" }])).toBeNull();
    expect(fileOrigin([{ key: "origin", value: null }])).toBeNull();
    expect(fileOrigin([{ key: "origin", value: "" }])).toBeNull();
  });

  it("shortens only long ids", () => {
    expect(shortId(AUTHOR)).toBe("a1b2c3d4…");
    expect(shortId("node-alpha")).toBe("node-alpha");
  });
});

// Boundary guard for /ws/tags broadcast frames (#7983 item 2).
// Oracle: the TagEvent wire format from book/reference/websockets.md —
// every frame is an object with a string `type`; `subject`/`key`/`value`
// are the only fields this surface reads. Probe matrix: null, array,
// scalar, {}, each relied-on field wrong-typed.
describe("parseTagWsEvent control shapes", () => {
  it("parses a set frame", () => {
    expect(
      parseTagWsEvent({ type: "set", ns: "global", subject: "report.txt", key: "status", value: "draft" }),
    ).toEqual({ type: "set", subject: "report.txt", key: "status", value: "draft" });
  });

  it("normalizes missing fields to null (del_all, transfer)", () => {
    expect(parseTagWsEvent({ type: "del_all", ns: "global", subject: "report-final.txt" })).toEqual({
      type: "del_all",
      subject: "report-final.txt",
      key: null,
      value: null,
    });
    expect(parseTagWsEvent({ type: "transfer", ns: "global", from: "a.txt", to: "b.txt", count: 3 })).toEqual({
      type: "transfer",
      subject: null,
      key: null,
      value: null,
    });
  });
});

describe("parseTagWsEvent fails closed on wrong shapes", () => {
  it.each([
    ["null frame", null],
    ["bare string", "ok"],
    ["bare number", 42],
    ["array frame", []],
    ["empty object", {}],
    ["missing type", { subject: "a.txt" }],
    ["numeric type", { type: 7 }],
    ["numeric subject", { type: "set", subject: 42 }],
    ["object subject", { type: "set", subject: { a: 1 } }],
    ["numeric key", { type: "set", subject: "a.txt", key: 7 }],
    ["object value", { type: "set", subject: "a.txt", key: "k", value: { a: 1 } }],
    ["array value", { type: "set", subject: "a.txt", key: "k", value: ["x"] }],
  ])("rejects %s", (_name, raw) => {
    expect(parseTagWsEvent(raw)).toBeNull();
  });
});
