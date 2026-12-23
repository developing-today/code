/** Filename resolution for the editor save path. */

/**
 * Resolve the filename to post to /api/save from the editor container's
 * dataset.
 *
 * The server emits two name fields on #editor-container
 * (pkgs/id/src/web/templates.rs): `data-doc-id` carries the RAW filename
 * (html-escaped only), while `data-filename` carries
 * `urlencoding::encode(name)`. Every editor consumer reads
 * `dataset.filename` and decodes it.
 *
 * saveFile used to read `dataset.docId` and run decodeURIComponent on the
 * raw name (#1494): a filename containing a valid %XX sequence saved under
 * a DIFFERENT file's name (the server trusts the posted name, so this was
 * a cross-file overwrite), and a filename with a bare % threw URIError on
 * every save attempt, so the file could never be saved.
 */
export function resolveSaveFilename(dataset: { filename?: string }): string | null {
  const filenameEncoded = dataset.filename;
  return filenameEncoded ? decodeURIComponent(filenameEncoded) : null;
}

/** Windows device names: a file whose stem is one of these cannot be
 * created on Windows, whatever its extension. */
const RESERVED_STEM = /^(con|prn|aux|nul|com[1-9]|lpt[1-9])$/i;

/**
 * Sanitise a user/download-supplied name into a single safe file name
 * (#26261). `resolveSaveFilename` above deliberately returns the exact
 * stored name; this is the separate hardening for names that will be
 * handed to a filesystem or a download sink:
 *
 * - Path separators (`/` and `\`), UNC prefixes and drive prefixes are
 *   stripped, keeping only the final path segment, so a name can never
 *   escape the target directory.
 * - Control characters and the Windows-invalid characters
 *   `< > : " | ? *` are replaced with `_`.
 * - Trailing dots and spaces are trimmed (Windows silently strips
 *   them, which would make the saved file unfindable under its name).
 * - A reserved device stem (CON, PRN, AUX, NUL, COM1–COM9, LPT1–LPT9,
 *   any case, with or without extension) gets a `_` suffix on the stem.
 * - A name that sanitises to nothing falls back to `"untitled"`.
 *
 * Ordinary names — including unicode, interior spaces and leading-dot
 * names like `.gitignore` — are returned byte-identical.
 */
export function sanitizeSaveFilename(name: string): string {
  const withoutDrive = name.replace(/^[a-zA-Z]:/, "");
  const segments = withoutDrive.split(/[\\/]+/).filter((segment) => segment.length > 0);
  let out = segments.length > 0 ? segments[segments.length - 1] : "";
  // biome-ignore lint/suspicious/noControlCharactersInRegex: control characters are exactly what this strips from file names
  out = out.replace(/[\u0000-\u001f\u007f<>:"|?*]/g, "_");
  out = out.replace(/[. ]+$/, "");
  const dot = out.indexOf(".");
  const stem = dot === -1 ? out : out.slice(0, dot);
  if (RESERVED_STEM.test(stem)) {
    out = dot === -1 ? `${out}_` : `${stem}_${out.slice(dot)}`;
  }
  return out.length > 0 ? out : "untitled";
}

/** A delayed rename belongs to the original page and editor session.
 * A replacement page can even have the same filename after back navigation.
 */
export function captureRenameTarget(page: HTMLElement, currentView: () => unknown): () => boolean {
  const view = currentView();
  const filename = page.dataset.filename;
  return () => page.isConnected && page.dataset.filename === filename && currentView() === view;
}
