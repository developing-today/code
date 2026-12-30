import { describe, expect, it } from "vitest";
import { captureRenameTarget, resolveSaveFilename, sanitizeSaveFilename } from "./save-filename";

// The dataset literals below mirror exactly what the server emits on
// #editor-container (pkgs/id/crates/id-web/src/templates.rs): data-doc-id is the RAW
// filename (html-escaped only); data-filename is urlencoding::encode(name),
// which percent-encodes "%" itself as %25 and " " as %20.
describe("resolveSaveFilename", () => {
  it("resolves a plain filename", () => {
    expect(resolveSaveFilename({ filename: "notes.md" })).toBe("notes.md");
  });

  it("saves a file whose name contains a valid %XX sequence under its own exact name (#1494)", () => {
    // Opened file: "a%20b.md". The old saveFile decoded dataset.docId
    // ("a%20b.md") and posted "a b.md" — a different file's name.
    const dataset = { docId: "a%20b.md", filename: "a%2520b.md" };
    expect(resolveSaveFilename(dataset)).toBe("a%20b.md");
  });

  it("saves a file whose name contains a bare % without throwing (#1494)", () => {
    // Opened file: "100%.md". decodeURIComponent on the raw docId threw
    // URIError on every save attempt, so the file could never be saved.
    const dataset = { docId: "100%.md", filename: "100%25.md" };
    expect(resolveSaveFilename(dataset)).toBe("100%.md");
  });

  it("decodes url-encoded characters from dataset.filename", () => {
    // Opened file: "my notes.md" — data-filename carries the encoded form.
    expect(resolveSaveFilename({ filename: "my%20notes.md" })).toBe("my notes.md");
  });

  it("ignores dataset.docId entirely", () => {
    // Even a docId that would decode to another name must not win.
    const dataset = { docId: "other%20file.md", filename: "mine.md" };
    expect(resolveSaveFilename(dataset)).toBe("mine.md");
  });

  it("returns null when the filename field is missing or empty", () => {
    expect(resolveSaveFilename({})).toBe(null);
    expect(resolveSaveFilename({ filename: "" })).toBe(null);
    expect(resolveSaveFilename({ filename: undefined })).toBe(null);
  });
});

// Oracle: #26261 — a sanitised name must be a single path segment that
// every supported platform can create and find again under the same
// name, while previously valid names stay byte-identical.
describe("sanitizeSaveFilename", () => {
  it("keeps ordinary names byte-identical", () => {
    for (const name of ["notes.md", "my notes.md", "a%20b.md", "100%.md", ".gitignore", "archive.tar.gz"]) {
      expect(sanitizeSaveFilename(name)).toBe(name);
    }
  });

  it("keeps unicode names byte-identical", () => {
    for (const name of ["日本語ノート.md", "café — résumé.txt", "emoji-📝.md"]) {
      expect(sanitizeSaveFilename(name)).toBe(name);
    }
  });

  it("strips path separators, keeping only the final segment", () => {
    expect(sanitizeSaveFilename("dir/notes.md")).toBe("notes.md");
    expect(sanitizeSaveFilename("dir\\sub\\notes.md")).toBe("notes.md");
    expect(sanitizeSaveFilename("../../etc/passwd")).toBe("passwd");
    expect(sanitizeSaveFilename("\\\\server\\share\\notes.md")).toBe("notes.md");
    expect(sanitizeSaveFilename("C:\\Users\\x\\notes.md")).toBe("notes.md");
    expect(sanitizeSaveFilename("C:notes.md")).toBe("notes.md");
    expect(sanitizeSaveFilename("/abs/path/notes.md")).toBe("notes.md");
  });

  it("trims trailing dots and spaces", () => {
    expect(sanitizeSaveFilename("notes.md...")).toBe("notes.md");
    expect(sanitizeSaveFilename("notes.md   ")).toBe("notes.md");
    expect(sanitizeSaveFilename("notes. . ")).toBe("notes");
  });

  it("suffixes reserved device names, any case, with or without extension", () => {
    expect(sanitizeSaveFilename("CON")).toBe("CON_");
    expect(sanitizeSaveFilename("con.md")).toBe("con_.md");
    expect(sanitizeSaveFilename("Prn.txt")).toBe("Prn_.txt");
    expect(sanitizeSaveFilename("AUX")).toBe("AUX_");
    expect(sanitizeSaveFilename("nul.md")).toBe("nul_.md");
    expect(sanitizeSaveFilename("COM1.md")).toBe("COM1_.md");
    expect(sanitizeSaveFilename("lpt9")).toBe("lpt9_");
  });

  it("leaves names that merely start with a reserved word untouched", () => {
    for (const name of ["console.md", "contact.txt", "COM10.md", "auxiliary.md", "null.md"]) {
      expect(sanitizeSaveFilename(name)).toBe(name);
    }
  });

  it("replaces Windows-invalid and control characters", () => {
    expect(sanitizeSaveFilename('a<b>c:d"e|f?g*h.md')).toBe("a_b_c_d_e_f_g_h.md");
    expect(sanitizeSaveFilename("a\u0000b\u001fc.md")).toBe("a_b_c.md");
  });

  it("falls back to a usable name when nothing survives", () => {
    expect(sanitizeSaveFilename("...")).toBe("untitled");
    expect(sanitizeSaveFilename("///")).toBe("untitled");
    expect(sanitizeSaveFilename("")).toBe("untitled");
  });
});

describe("rename ownership during navigation", () => {
  it("rejects a late flush after a different editor takes over the same container", async () => {
    const page = document.createElement("div");
    document.body.append(page);
    try {
      page.dataset.filename = "old.md";
      let view = {};
      const stillHere = captureRenameTarget(page, () => view);
      expect(stillHere()).toBe(true);
      const afterFlush = Promise.resolve().then(stillHere);
      view = {};
      expect(await afterFlush).toBe(false);
    } finally {
      page.remove();
    }
  });

  it("rejects a late response after returning to a same-name viewer", async () => {
    const page = document.createElement("div");
    page.dataset.filename = "old.md";
    document.body.append(page);
    const replacement = page.cloneNode() as HTMLElement;
    try {
      const stillHere = captureRenameTarget(page, () => undefined);
      expect(stillHere()).toBe(true);
      page.dataset.filename = "new.md";
      expect(stillHere()).toBe(false);
      page.dataset.filename = "old.md";
      const afterResponse = Promise.resolve().then(stillHere);
      page.replaceWith(replacement);
      expect(await afterResponse).toBe(false);
    } finally {
      page.remove();
      replacement.remove();
    }
  });
});
