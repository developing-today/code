import { describe, expect, it } from "vitest";
import {
  isCopyFileResponse,
  isNewFileResponse,
  isRenameFileResponse,
  isSaveFileResponse,
  isSendFileResponse,
  mapFileOpError,
} from "./file-op-responses";

// Regression tests for #7837: the /api/save, /api/new, /api/rename and
// /api/copy handlers in main.ts shape-trusted their 200 responses via
// bare `as` casts. These guards are the validation the handlers now
// run before any field is used; every wrong-shape body below used to
// be treated as success (dataset.hash = "undefined", navigation to
// /edit/undefined, "renamed!" / "copied!" button text).

const wrongShapes: unknown[] = [{}, null, "abc", [], 42, undefined];

describe("isSaveFileResponse", () => {
  it("accepts a valid save response", () => {
    expect(isSaveFileResponse({ hash: "abc123", name: "notes.md", archive_name: null })).toBe(true);
    expect(isSaveFileResponse({ hash: "abc123", name: "notes.md", archive_name: "notes-1.md" })).toBe(true);
  });

  it("rejects wrong-shape bodies", () => {
    for (const body of wrongShapes) {
      expect(isSaveFileResponse(body)).toBe(false);
    }
  });

  it("rejects a numeric hash (silent coercion pre-fix)", () => {
    expect(isSaveFileResponse({ hash: 123, name: "notes.md", archive_name: null })).toBe(false);
  });

  it("rejects empty or missing fields", () => {
    expect(isSaveFileResponse({ hash: "", name: "notes.md", archive_name: null })).toBe(false);
    expect(isSaveFileResponse({ hash: "abc123", name: "", archive_name: null })).toBe(false);
    expect(isSaveFileResponse({ hash: "abc123", name: "notes.md" })).toBe(false);
    expect(isSaveFileResponse({ hash: "abc123", name: "notes.md", archive_name: 7 })).toBe(false);
  });
});

describe("isSendFileResponse", () => {
  const valid = {
    name: "report.txt",
    dest_name: "report.txt",
    dest: "ab".repeat(32),
    hash: "abc123",
    already_present: false,
    replaced: false,
  };

  it("accepts a valid send receipt", () => {
    expect(isSendFileResponse(valid)).toBe(true);
    expect(isSendFileResponse({ ...valid, already_present: true })).toBe(true);
    expect(isSendFileResponse({ ...valid, replaced: true })).toBe(true);
  });

  it("rejects wrong-shape bodies (a failed send must never read as success)", () => {
    for (const body of wrongShapes) {
      expect(isSendFileResponse(body)).toBe(false);
    }
    expect(isSendFileResponse({ ...valid, hash: 123 })).toBe(false);
    expect(isSendFileResponse({ ...valid, dest: "" })).toBe(false);
    expect(isSendFileResponse({ ...valid, already_present: "no" })).toBe(false);
    const { replaced: _dropped, ...missingReplaced } = valid;
    expect(isSendFileResponse(missingReplaced)).toBe(false);
  });
});

describe("isNewFileResponse", () => {
  it("accepts a valid create response", () => {
    expect(isNewFileResponse({ hash: "abc123", name: "new.md" })).toBe(true);
  });

  it("rejects wrong-shape bodies (navigated to /edit/undefined pre-fix)", () => {
    for (const body of wrongShapes) {
      expect(isNewFileResponse(body)).toBe(false);
    }
    expect(isNewFileResponse({ hash: 123, name: "new.md" })).toBe(false);
    expect(isNewFileResponse({ name: "new.md" })).toBe(false);
  });
});

describe("isRenameFileResponse", () => {
  it("accepts a valid rename response", () => {
    expect(
      isRenameFileResponse({
        name: "renamed.md",
        hash: "abc123",
        archived_original: null,
        archived_replaced: "old.md",
      }),
    ).toBe(true);
  });

  it("rejects wrong-shape bodies (fake 'renamed!' pre-fix)", () => {
    for (const body of wrongShapes) {
      expect(isRenameFileResponse(body)).toBe(false);
    }
    expect(
      isRenameFileResponse({
        name: "renamed.md",
        hash: 123,
        archived_original: null,
        archived_replaced: null,
      }),
    ).toBe(false);
  });

  it("rejects non-string-or-null archive fields", () => {
    expect(
      isRenameFileResponse({
        name: "renamed.md",
        hash: "abc123",
        archived_original: 7,
        archived_replaced: null,
      }),
    ).toBe(false);
    expect(isRenameFileResponse({ name: "renamed.md", hash: "abc123" })).toBe(false);
  });
});

describe("isCopyFileResponse", () => {
  it("accepts a valid copy response", () => {
    expect(isCopyFileResponse({ name: "copy.md", hash: "abc123" })).toBe(true);
  });

  it("rejects wrong-shape bodies (fake 'copied!' pre-fix)", () => {
    for (const body of wrongShapes) {
      expect(isCopyFileResponse(body)).toBe(false);
    }
    expect(isCopyFileResponse({ name: "copy.md", hash: 123 })).toBe(false);
    expect(isCopyFileResponse({ hash: "abc123" })).toBe(false);
  });
});

// Oracle: #26223 — every response class maps to its documented UI
// message, including both /api/restore error codes from WEB.md
// ("404 if missing, 409 if not deleted", as restore_handler implements).
describe("mapFileOpError", () => {
  it("maps restore 404 to the restore-missing message, not the generic 404", () => {
    const error = mapFileOpError(404, "restore");
    expect(error.kind).toBe("restore-missing");
    expect(error.message).toContain("not found");
    expect(error.retryable).toBe(false);
  });

  it("maps restore 409 to the restore-not-deleted message, not the generic conflict", () => {
    const error = mapFileOpError(409, "restore");
    expect(error.kind).toBe("restore-not-deleted");
    expect(error.message).toContain("not deleted");
    expect(error.retryable).toBe(false);
  });

  it("maps forbidden responses for restore and generic operations", () => {
    for (const operation of ["restore", "save", "delete"] as const) {
      expect(mapFileOpError(403, operation)).toEqual({
        kind: "forbidden",
        message: "Permission denied.",
        retryable: false,
      });
    }
    expect(mapFileOpError(401, "save").kind).toBe("forbidden");
  });

  it("maps a network failure (no response) for any operation", () => {
    for (const operation of ["restore", "save", "send"] as const) {
      const error = mapFileOpError(null, operation);
      expect(error.kind).toBe("network-failure");
      expect(error.message).toContain("Connection lost");
      expect(error.retryable).toBe(true);
    }
  });

  it("pins the generic classes the batch UI already shows", () => {
    expect(mapFileOpError(400, "new").message).toBe("Check the submitted details.");
    expect(mapFileOpError(404, "save").message).toBe("File no longer available.");
    expect(mapFileOpError(409, "rename").message).toBe(
      "A different file already uses this name at the destination.",
    );
    expect(mapFileOpError(429, "copy")).toEqual({
      kind: "rate-limited",
      message: "Rate limited. Try again later.",
      retryable: true,
    });
    expect(mapFileOpError(503, "delete")).toEqual({
      kind: "unavailable",
      message: "Service unavailable.",
      retryable: true,
    });
  });

  it("names unexpected statuses and only retries server errors", () => {
    expect(mapFileOpError(418, "save")).toEqual({
      kind: "unexpected",
      message: "Could not confirm the operation (HTTP 418).",
      retryable: false,
    });
    expect(mapFileOpError(500, "restore").retryable).toBe(true);
  });
});
