// Pure-TS Git push helpers for hosted-worker (Workers-compatible, zero native deps).
// Supports:
//   - Ref validation (blocks main/master, path traversal, control chars, non-refs/)
//   - Unified diff & `git format-patch` mbox parsing + strict hunk application
//   - Git Smart HTTP pkt-line parsing/building (receive-pack commands, info/refs, report-status)
//   - `git bundle` v2/v3 header parsing

import { FailClosed } from "./errors.ts";

const HEX40 = /^[0-9a-f]{40}$/i;
const PROTECTED_BRANCHES = new Set(["main", "master"]);
const CONTROL_OR_SPACE = /[\x00-\x20\x7f]/;

/**
 * Validate a Git ref for pushing. Accepts `refs/heads/<branch>` and `refs/tags/<tag>`.
 * Refuses `refs/heads/main`, `refs/heads/master`, `..`, leading `/`, control chars,
 * whitespace, or non-`refs/` refs.
 */
export function validatePushRef(ref: string): string {
  if (typeof ref !== "string") {
    throw new FailClosed(400, "invalid_args", "ref must be a string");
  }
  const trimmed = ref.trim();
  if (!trimmed) {
    throw new FailClosed(400, "invalid_args", "ref must be non-empty");
  }
  if (CONTROL_OR_SPACE.test(trimmed)) {
    throw new FailClosed(400, "invalid_args", `ref "${trimmed}" contains whitespace or control characters`);
  }
  if (
    trimmed.includes("..") ||
    trimmed.includes("//") ||
    trimmed.includes("@{") ||
    trimmed.endsWith("/") ||
    trimmed.endsWith(".lock")
  ) {
    throw new FailClosed(400, "invalid_args", `ref "${trimmed}" is malformed`);
  }
  if (trimmed.startsWith("/")) {
    throw new FailClosed(400, "invalid_args", `ref "${trimmed}" must not start with /`);
  }
  if (trimmed.startsWith("refs/heads/")) {
    const branch = trimmed.slice("refs/heads/".length);
    if (!branch || branch.startsWith("/") || branch.startsWith(".")) {
      throw new FailClosed(400, "invalid_args", `branch name in "${trimmed}" is invalid`);
    }
    if (PROTECTED_BRANCHES.has(branch)) {
      throw new FailClosed(400, "invalid_args", `pushing directly to protected branch "${branch}" is refused`);
    }
    return trimmed;
  }
  if (trimmed.startsWith("refs/tags/")) {
    const tag = trimmed.slice("refs/tags/".length);
    if (!tag || tag.startsWith("/") || tag.startsWith(".")) {
      throw new FailClosed(400, "invalid_args", `tag name in "${trimmed}" is invalid`);
    }
    return trimmed;
  }
  throw new FailClosed(400, "invalid_args", `ref "${trimmed}" must start with refs/heads/ or refs/tags/`);
}

/**
 * Validate a non-default branch name (with or without `refs/heads/` prefix).
 * Returns the bare branch name.
 */
export function validateNonDefaultBranch(rawBranch: string): string {
  const bare = rawBranch.trim().replace(/^refs\/heads\//, "");
  validatePushRef(`refs/heads/${bare}`);
  return bare;
}

function validateRelativePatchPath(rawPath: string): string {
  const cleaned = rawPath.replace(/^\/+/, "");
  if (!cleaned) {
    throw new FailClosed(400, "invalid_args", "patch file path must be non-empty");
  }
  if (cleaned.startsWith("/") || cleaned.includes("\0") || cleaned.includes("\\")) {
    throw new FailClosed(400, "invalid_args", `invalid patch path "${rawPath}"`);
  }
  const segments = cleaned.split("/");
  if (segments.some((s) => s === "" || s === "." || s === "..")) {
    throw new FailClosed(400, "invalid_args", `patch path "${rawPath}" contains disallowed traversal segment`);
  }
  return cleaned;
}

function stripDiffPrefix(raw: string): string {
  const trimmed = raw.trim().split("\t")[0]!.trim();
  if (trimmed === "/dev/null") return "/dev/null";
  if (trimmed.startsWith("a/") || trimmed.startsWith("b/")) {
    return trimmed.slice(2);
  }
  return trimmed;
}

export interface ParsedHunkLine {
  kind: " " | "+" | "-";
  text: string;
  noNewline?: boolean;
}

export interface ParsedHunk {
  oldStart: number;
  oldCount: number;
  newStart: number;
  newCount: number;
  lines: ParsedHunkLine[];
}

export interface ParsedFilePatch {
  op: "create" | "modify" | "delete" | "rename";
  oldPath: string | null;
  newPath: string | null;
  mode?: "100644" | "100755";
  hunks: ParsedHunk[];
}

export interface ParsedAuthor {
  name: string;
  email: string;
  date?: string;
}

export interface ParsedCommitPatch {
  message: string;
  author?: ParsedAuthor;
  files: ParsedFilePatch[];
}

function parseFromHeader(value: string): ParsedAuthor | undefined {
  const trimmed = value.trim();
  const angleMatch = trimmed.match(/^(.+?)\s*<([^>]+)>$/);
  if (angleMatch) {
    const name = angleMatch[1]!.trim().replace(/^"(.*)"$/, "$1");
    const email = angleMatch[2]!.trim();
    if (name && email) return { name, email };
  }
  return undefined;
}

function stripPatchSubjectPrefix(subject: string): string {
  // Strip leading `[PATCH ...] ` prefix emitted by `git format-patch`
  return subject.replace(/^\[PATCH[^\]]*\]\s*/i, "").trim();
}

function parseSingleUnifiedDiff(diffText: string): ParsedFilePatch[] {
  const lines = diffText.replace(/\r\n/g, "\n").split("\n");
  const files: ParsedFilePatch[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i]!;

    if (line.startsWith("GIT binary patch") || /^Binary files .+ differ$/.test(line)) {
      throw new FailClosed(
        400,
        "invalid_args",
        "binary patches are not supported by fleet.repo.patch.apply; use fleet.repo.commit.create with base64 or fleet.repo.git.push",
      );
    }

    if (line.startsWith("diff --git ")) {
      let oldPath: string | null = null;
      let newPath: string | null = null;
      let op: ParsedFilePatch["op"] = "modify";
      let mode: "100644" | "100755" | undefined;
      const hunks: ParsedHunk[] = [];

      const headerMatch = line.match(/^diff --git a\/(.+?) b\/(.+)$/);
      if (headerMatch) {
        oldPath = headerMatch[1]!;
        newPath = headerMatch[2]!;
      }
      i++;

      while (i < lines.length && !lines[i]!.startsWith("diff --git ")) {
        const cur = lines[i]!;
        if (cur.startsWith("GIT binary patch") || /^Binary files .+ differ$/.test(cur)) {
          throw new FailClosed(
            400,
            "invalid_args",
            "binary patches are not supported by fleet.repo.patch.apply; use fleet.repo.commit.create with base64 or fleet.repo.git.push",
          );
        }
        if (cur.startsWith("new file mode ")) {
          op = "create";
          const m = cur.slice("new file mode ".length).trim();
          if (m === "100755" || m === "100644") mode = m;
          i++;
          continue;
        }
        if (cur.startsWith("deleted file mode ")) {
          op = "delete";
          i++;
          continue;
        }
        if (cur.startsWith("new mode ")) {
          const m = cur.slice("new mode ".length).trim();
          if (m === "100755" || m === "100644") mode = m;
          i++;
          continue;
        }
        if (
          cur.startsWith("old mode ") ||
          cur.startsWith("index ") ||
          cur.startsWith("similarity index ") ||
          cur.startsWith("dissimilarity index ")
        ) {
          i++;
          continue;
        }
        if (cur.startsWith("rename from ")) {
          op = "rename";
          oldPath = cur.slice("rename from ".length).trim();
          i++;
          continue;
        }
        if (cur.startsWith("rename to ")) {
          op = "rename";
          newPath = cur.slice("rename to ".length).trim();
          i++;
          continue;
        }
        if (cur.startsWith("--- ")) {
          const p = stripDiffPrefix(cur.slice(4));
          if (p === "/dev/null") {
            op = "create";
            oldPath = null;
          } else {
            oldPath = p;
          }
          i++;
          continue;
        }
        if (cur.startsWith("+++ ")) {
          const p = stripDiffPrefix(cur.slice(4));
          if (p === "/dev/null") {
            op = "delete";
            newPath = null;
          } else {
            newPath = p;
          }
          i++;
          continue;
        }
        if (cur.startsWith("@@ ")) {
          const hunkMatch = cur.match(/^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/);
          if (!hunkMatch) {
            throw new FailClosed(400, "invalid_args", `malformed hunk header: ${cur}`);
          }
          const hunk: ParsedHunk = {
            oldStart: Number(hunkMatch[1]),
            oldCount: hunkMatch[2] === undefined ? 1 : Number(hunkMatch[2]),
            newStart: Number(hunkMatch[3]),
            newCount: hunkMatch[4] === undefined ? 1 : Number(hunkMatch[4]),
            lines: [],
          };
          i++;
          while (i < lines.length) {
            const hl = lines[i]!;
            if (
              hl.startsWith("@@ ") ||
              hl.startsWith("diff --git ") ||
              hl.startsWith("--- ") ||
              hl.startsWith("From ")
            ) {
              break;
            }
            if (hl === "\\ No newline at end of file") {
              if (hunk.lines.length > 0) {
                hunk.lines[hunk.lines.length - 1]!.noNewline = true;
              }
              i++;
              continue;
            }
            if (hl === "-- " || hl === "--") {
              // Format-patch signature separator ends the diff
              break;
            }
            const prefix = hl[0];
            if (prefix === " " || prefix === "+" || prefix === "-") {
              hunk.lines.push({ kind: prefix, text: hl.slice(1) });
              i++;
              continue;
            }
            if (hl === "" && i === lines.length - 1) {
              i++;
              continue;
            }
            // Empty line inside hunk counts as blank context line only if more hunk lines expected
            const oldSeen = hunk.lines.filter((l) => l.kind === " " || l.kind === "-").length;
            const newSeen = hunk.lines.filter((l) => l.kind === " " || l.kind === "+").length;
            if (hl === "" && (oldSeen < hunk.oldCount || newSeen < hunk.newCount)) {
              hunk.lines.push({ kind: " ", text: "" });
              i++;
              continue;
            }
            break;
          }
          hunks.push(hunk);
          continue;
        }
        i++;
      }

      if (op === "create") {
        if (!newPath) throw new FailClosed(400, "invalid_args", "create file patch missing target path");
        newPath = validateRelativePatchPath(newPath);
        oldPath = null;
      } else if (op === "delete") {
        if (!oldPath) throw new FailClosed(400, "invalid_args", "delete file patch missing source path");
        oldPath = validateRelativePatchPath(oldPath);
        newPath = null;
      } else if (op === "rename") {
        if (!oldPath || !newPath) throw new FailClosed(400, "invalid_args", "rename patch missing old or new path");
        oldPath = validateRelativePatchPath(oldPath);
        newPath = validateRelativePatchPath(newPath);
      } else {
        const target = newPath ?? oldPath;
        if (!target) throw new FailClosed(400, "invalid_args", "file patch missing path");
        const validated = validateRelativePatchPath(target);
        oldPath = validated;
        newPath = validated;
      }

      files.push({ op, oldPath, newPath, ...(mode ? { mode } : {}), hunks });
      continue;
    }

    // Plain unified diff without `diff --git` header
    if (line.startsWith("--- ")) {
      const next = lines[i + 1] ?? "";
      if (next.startsWith("+++ ")) {
        const rawOld = stripDiffPrefix(line.slice(4));
        const rawNew = stripDiffPrefix(next.slice(4));
        let op: ParsedFilePatch["op"] = "modify";
        let oldPath: string | null = rawOld === "/dev/null" ? null : rawOld;
        let newPath: string | null = rawNew === "/dev/null" ? null : rawNew;
        if (oldPath === null && newPath !== null) op = "create";
        else if (newPath === null && oldPath !== null) op = "delete";
        else if (oldPath !== null && newPath !== null && oldPath !== newPath) op = "rename";

        const hunks: ParsedHunk[] = [];
        i += 2;
        while (i < lines.length && !lines[i]!.startsWith("--- ") && !lines[i]!.startsWith("diff --git ")) {
          const cur = lines[i]!;
          if (cur.startsWith("@@ ")) {
            const hunkMatch = cur.match(/^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/);
            if (!hunkMatch) {
              throw new FailClosed(400, "invalid_args", `malformed hunk header: ${cur}`);
            }
            const hunk: ParsedHunk = {
              oldStart: Number(hunkMatch[1]),
              oldCount: hunkMatch[2] === undefined ? 1 : Number(hunkMatch[2]),
              newStart: Number(hunkMatch[3]),
              newCount: hunkMatch[4] === undefined ? 1 : Number(hunkMatch[4]),
              lines: [],
            };
            i++;
            while (i < lines.length) {
              const hl = lines[i]!;
              if (hl.startsWith("@@ ") || hl.startsWith("--- ") || hl.startsWith("diff --git ")) {
                break;
              }
              if (hl === "\\ No newline at end of file") {
                if (hunk.lines.length > 0) {
                  hunk.lines[hunk.lines.length - 1]!.noNewline = true;
                }
                i++;
                continue;
              }
              const prefix = hl[0];
              if (prefix === " " || prefix === "+" || prefix === "-") {
                hunk.lines.push({ kind: prefix, text: hl.slice(1) });
                i++;
                continue;
              }
              const oldSeen = hunk.lines.filter((l) => l.kind === " " || l.kind === "-").length;
              const newSeen = hunk.lines.filter((l) => l.kind === " " || l.kind === "+").length;
              if (hl === "" && (oldSeen < hunk.oldCount || newSeen < hunk.newCount)) {
                hunk.lines.push({ kind: " ", text: "" });
                i++;
                continue;
              }
              break;
            }
            hunks.push(hunk);
            continue;
          }
          i++;
        }

        if (op === "create") {
          if (!newPath) throw new FailClosed(400, "invalid_args", "create file patch missing target path");
          newPath = validateRelativePatchPath(newPath);
        } else if (op === "delete") {
          if (!oldPath) throw new FailClosed(400, "invalid_args", "delete file patch missing source path");
          oldPath = validateRelativePatchPath(oldPath);
        } else if (op === "rename") {
          oldPath = validateRelativePatchPath(oldPath!);
          newPath = validateRelativePatchPath(newPath!);
        } else {
          const validated = validateRelativePatchPath(newPath ?? oldPath!);
          oldPath = validated;
          newPath = validated;
        }
        files.push({ op, oldPath, newPath, hunks });
        continue;
      }
    }

    i++;
  }

  return files;
}

function parseMboxCommit(mboxText: string): ParsedCommitPatch {
  const normalized = mboxText.replace(/\r\n/g, "\n");
  const lines = normalized.split("\n");
  let idx = 0;

  // Skip leading `From <sha> ...` line
  if (lines[idx]?.startsWith("From ")) {
    idx++;
  }

  const headers = new Map<string, string>();
  let lastHeader: string | null = null;
  while (idx < lines.length) {
    const line = lines[idx]!;
    if (line === "") {
      idx++;
      break;
    }
    if ((line.startsWith(" ") || line.startsWith("\t")) && lastHeader) {
      headers.set(lastHeader, `${headers.get(lastHeader) ?? ""} ${line.trim()}`.trim());
      idx++;
      continue;
    }
    const colon = line.indexOf(":");
    if (colon > 0) {
      const key = line.slice(0, colon).trim().toLowerCase();
      const val = line.slice(colon + 1).trim();
      headers.set(key, val);
      lastHeader = key;
      idx++;
      continue;
    }
    break;
  }

  const subjectRaw = headers.get("subject") ?? "";
  const subject = stripPatchSubjectPrefix(subjectRaw);
  const author = headers.has("from") ? parseFromHeader(headers.get("from")!) : undefined;
  const dateHeader = headers.get("date");
  if (author && dateHeader) {
    const parsedDate = Date.parse(dateHeader);
    if (Number.isFinite(parsedDate)) {
      author.date = new Date(parsedDate).toISOString();
    }
  }

  const rest = lines.slice(idx).join("\n");
  // Split commit body from diff at `---` separator or first `diff --git`
  let body = "";
  let diffPart = rest;
  const sepIdx = rest.search(/^---\s*$/m);
  if (sepIdx >= 0) {
    body = rest.slice(0, sepIdx).trim();
    diffPart = rest.slice(sepIdx + 3);
  } else {
    const diffIdx = rest.search(/^diff --git /m);
    if (diffIdx >= 0) {
      body = rest.slice(0, diffIdx).trim();
      diffPart = rest.slice(diffIdx);
    }
  }

  // Strip format-patch signature `-- \n<version>`
  const sigIdx = diffPart.search(/^-- \s*$/m);
  if (sigIdx >= 0) {
    diffPart = diffPart.slice(0, sigIdx);
  }

  const message = [subject, body].filter(Boolean).join("\n\n") || "Apply patch";
  const files = parseSingleUnifiedDiff(diffPart);
  if (files.length === 0) {
    throw new FailClosed(400, "invalid_args", `patch "${subject || "(untitled)"}" contains no file changes`);
  }
  return { message, ...(author ? { author } : {}), files };
}

function splitMboxSeries(raw: string): string[] {
  const normalized = raw.replace(/\r\n/g, "\n");
  const matches = [...normalized.matchAll(/^From [0-9a-f]{40} /gm)];
  if (matches.length === 0) return [normalized];
  const chunks: string[] = [];
  for (let i = 0; i < matches.length; i++) {
    const start = matches[i]!.index!;
    const end = i + 1 < matches.length ? matches[i + 1]!.index! : normalized.length;
    const chunk = normalized.slice(start, end).trim();
    if (chunk) chunks.push(chunk);
  }
  return chunks;
}

/**
 * Parse a single unified diff, a `git format-patch` mbox (single or multi-commit),
 * or an array of patches into structured commits.
 */
export function parsePatchSeries(input: {
  patch?: string;
  patches?: string[];
  defaultMessage?: string;
}): ParsedCommitPatch[] {
  const sources: string[] = [];
  if (Array.isArray(input.patches) && input.patches.length > 0) {
    for (const p of input.patches) {
      if (typeof p !== "string" || !p.trim()) {
        throw new FailClosed(400, "invalid_args", "each entry in patches must be a non-empty string");
      }
      sources.push(...splitMboxSeries(p));
    }
  } else if (typeof input.patch === "string" && input.patch.trim()) {
    sources.push(...splitMboxSeries(input.patch));
  } else {
    throw new FailClosed(400, "invalid_args", "either patch or non-empty patches array is required");
  }

  const commits: ParsedCommitPatch[] = [];
  for (const src of sources) {
    if (/^From [0-9a-f]{40} /m.test(src)) {
      commits.push(parseMboxCommit(src));
    } else {
      const files = parseSingleUnifiedDiff(src);
      if (files.length === 0) {
        throw new FailClosed(400, "invalid_args", "patch contains no recognizable unified diff file changes");
      }
      commits.push({
        message: (input.defaultMessage ?? "").trim() || "Apply patch",
        files,
      });
    }
  }
  return commits;
}

function splitLinesPreservingEof(content: string): { lines: string[]; trailingNewline: boolean } {
  if (content === "") return { lines: [], trailingNewline: false };
  const trailingNewline = content.endsWith("\n");
  const stripped = trailingNewline ? content.slice(0, -1) : content;
  return { lines: stripped.split("\n"), trailingNewline };
}

/**
 * Apply unified diff hunks strictly to `baseContent`. Throws `FailClosed(409, "patch_apply_failed", ...)`
 * if any context or removed line does not match the base content.
 */
export function applyUnifiedHunks(baseContent: string, hunks: ParsedHunk[], filePath: string): string {
  const { lines: baseLines, trailingNewline: baseTrailingNewline } = splitLinesPreservingEof(baseContent);
  const result: string[] = [];
  let cursor = 0; // 0-indexed into baseLines
  let outputTrailingNewline = baseTrailingNewline;

  for (let hIdx = 0; hIdx < hunks.length; hIdx++) {
    const hunk = hunks[hIdx]!;
    // In unified diff, oldStart === 0 means inserting into an empty file
    const targetIdx = hunk.oldStart === 0 ? 0 : hunk.oldStart - 1;
    if (targetIdx < cursor || targetIdx > baseLines.length) {
      throw new FailClosed(
        409,
        "patch_apply_failed",
        `hunk ${hIdx + 1} in ${filePath} at line ${hunk.oldStart} is out of range (base has ${baseLines.length} lines)`,
      );
    }

    // Copy untouched lines prior to hunk
    while (cursor < targetIdx) {
      result.push(baseLines[cursor]!);
      cursor++;
    }

    let lineNum = hunk.oldStart;
    for (const hl of hunk.lines) {
      if (hl.kind === " ") {
        if (cursor >= baseLines.length || baseLines[cursor] !== hl.text) {
          const actual = cursor >= baseLines.length ? "<EOF>" : JSON.stringify(baseLines[cursor]);
          throw new FailClosed(
            409,
            "patch_apply_failed",
            `context mismatch in ${filePath} at line ${lineNum}: expected ${JSON.stringify(hl.text)}, found ${actual}`,
          );
        }
        result.push(baseLines[cursor]!);
        cursor++;
        lineNum++;
        if (hl.noNewline) outputTrailingNewline = false;
      } else if (hl.kind === "-") {
        if (cursor >= baseLines.length || baseLines[cursor] !== hl.text) {
          const actual = cursor >= baseLines.length ? "<EOF>" : JSON.stringify(baseLines[cursor]);
          throw new FailClosed(
            409,
            "patch_apply_failed",
            `removal mismatch in ${filePath} at line ${lineNum}: expected ${JSON.stringify(hl.text)}, found ${actual}`,
          );
        }
        cursor++;
        lineNum++;
      } else if (hl.kind === "+") {
        result.push(hl.text);
        outputTrailingNewline = !hl.noNewline;
      }
    }
  }

  // Copy remaining lines after last hunk
  while (cursor < baseLines.length) {
    result.push(baseLines[cursor]!);
    cursor++;
  }

  if (result.length === 0) return "";
  return result.join("\n") + (outputTrailingNewline ? "\n" : "");
}

// --- Git Smart HTTP pkt-line & bundle helpers ---

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder("utf-8", { fatal: false });

function encodePktLine(payload: Uint8Array | string): Uint8Array {
  const data = typeof payload === "string" ? textEncoder.encode(payload) : payload;
  const totalLen = data.byteLength + 4;
  if (totalLen > 65520) {
    throw new FailClosed(400, "invalid_args", `pkt-line exceeds 65520 bytes (${totalLen})`);
  }
  const prefix = totalLen.toString(16).padStart(4, "0");
  const out = new Uint8Array(totalLen);
  out.set(textEncoder.encode(prefix), 0);
  out.set(data, 4);
  return out;
}

const FLUSH_PKT = textEncoder.encode("0000");

function concatBytes(chunks: Uint8Array[]): Uint8Array {
  let total = 0;
  for (const c of chunks) total += c.byteLength;
  const out = new Uint8Array(total);
  let offset = 0;
  for (const c of chunks) {
    out.set(c, offset);
    offset += c.byteLength;
  }
  return out;
}

function readPktLines(body: Uint8Array, stopAtFlush: boolean): { lines: Uint8Array[]; offset: number } {
  const lines: Uint8Array[] = [];
  let offset = 0;
  while (offset + 4 <= body.byteLength) {
    const lenHex = textDecoder.decode(body.subarray(offset, offset + 4));
    if (!/^[0-9a-f]{4}$/i.test(lenHex)) {
      throw new FailClosed(400, "invalid_args", `invalid pkt-line length prefix "${lenHex}"`);
    }
    const len = Number.parseInt(lenHex, 16);
    if (len === 0) {
      offset += 4;
      if (stopAtFlush) return { lines, offset };
      continue;
    }
    if (len === 1 || len === 2) {
      // delim-pkt / response-end-pkt
      offset += 4;
      continue;
    }
    if (len < 4 || offset + len > body.byteLength) {
      throw new FailClosed(400, "invalid_args", `truncated pkt-line (declared ${len} bytes at offset ${offset})`);
    }
    lines.push(body.subarray(offset + 4, offset + len));
    offset += len;
  }
  return { lines, offset };
}

export interface ReceivePackCommand {
  oldSha: string;
  newSha: string;
  ref: string;
}

/**
 * Parse pkt-line ref-update commands from a `git-receive-pack` POST body.
 */
export function parseReceivePackCommands(body: Uint8Array): {
  commands: ReceivePackCommand[];
  capabilities: string[];
  packOffset: number;
} {
  const { lines, offset } = readPktLines(body, true);
  const commands: ReceivePackCommand[] = [];
  let capabilities: string[] = [];

  for (let i = 0; i < lines.length; i++) {
    let raw = textDecoder.decode(lines[i]!);
    if (i === 0) {
      const nul = raw.indexOf("\0");
      if (nul >= 0) {
        capabilities = raw
          .slice(nul + 1)
          .trim()
          .split(/\s+/)
          .filter(Boolean);
        raw = raw.slice(0, nul);
      }
    }
    raw = raw.replace(/\r?\n$/, "");
    const parts = raw.split(" ");
    if (parts.length !== 3) {
      throw new FailClosed(400, "invalid_args", `malformed receive-pack command: "${raw}"`);
    }
    const [oldSha, newSha, ref] = parts as [string, string, string];
    if (!HEX40.test(oldSha) || !HEX40.test(newSha)) {
      throw new FailClosed(400, "invalid_args", `invalid SHA in receive-pack command for ${ref}`);
    }
    commands.push({ oldSha: oldSha.toLowerCase(), newSha: newSha.toLowerCase(), ref });
  }

  return { commands, capabilities, packOffset: offset };
}

export interface ParsedGitBundle {
  version: 2 | 3;
  prerequisites: string[];
  refs: Array<{ sha: string; ref: string }>;
  packBytes: Uint8Array;
}

/**
 * Parse a `git bundle` v2 or v3 archive and extract prerequisites, refs, and the trailing packfile.
 */
export function parseGitBundle(bytes: Uint8Array): ParsedGitBundle {
  const findNewline = (start: number): number => {
    for (let i = start; i < bytes.byteLength; i++) {
      if (bytes[i] === 0x0a) return i;
    }
    return -1;
  };

  let pos = 0;
  const headerNl = findNewline(pos);
  if (headerNl < 0) {
    throw new FailClosed(400, "invalid_args", "invalid git bundle: missing header line");
  }
  const header = textDecoder.decode(bytes.subarray(0, headerNl));
  let version: 2 | 3;
  if (header === "# v2 git bundle") {
    version = 2;
  } else if (header === "# v3 git bundle") {
    version = 3;
  } else {
    throw new FailClosed(400, "invalid_args", `unsupported git bundle header: "${header}"`);
  }
  pos = headerNl + 1;

  const prerequisites: string[] = [];
  const refs: Array<{ sha: string; ref: string }> = [];

  while (pos < bytes.byteLength) {
    const nl = findNewline(pos);
    if (nl < 0) {
      throw new FailClosed(400, "invalid_args", "invalid git bundle: unterminated header");
    }
    const line = textDecoder.decode(bytes.subarray(pos, nl));
    pos = nl + 1;
    if (line === "") {
      break;
    }
    if (version === 3 && line.startsWith("@")) {
      // Optional v3 capabilities (e.g. @object-format=sha1)
      if (line.startsWith("@object-format=") && line !== "@object-format=sha1") {
        throw new FailClosed(400, "invalid_args", `unsupported bundle object format: ${line}`);
      }
      continue;
    }
    if (line.startsWith("-")) {
      const sha = line.slice(1).split(" ")[0] ?? "";
      if (!HEX40.test(sha)) {
        throw new FailClosed(400, "invalid_args", `invalid bundle prerequisite line: "${line}"`);
      }
      prerequisites.push(sha.toLowerCase());
      continue;
    }
    const spaceIdx = line.indexOf(" ");
    if (spaceIdx <= 0) {
      throw new FailClosed(400, "invalid_args", `invalid bundle ref line: "${line}"`);
    }
    const sha = line.slice(0, spaceIdx);
    const ref = line.slice(spaceIdx + 1).trim();
    if (!HEX40.test(sha) || !ref) {
      throw new FailClosed(400, "invalid_args", `invalid bundle ref line: "${line}"`);
    }
    refs.push({ sha: sha.toLowerCase(), ref });
  }

  const packBytes = bytes.subarray(pos);
  if (
    packBytes.byteLength < 12 ||
    packBytes[0] !== 0x50 || // P
    packBytes[1] !== 0x41 || // A
    packBytes[2] !== 0x43 || // C
    packBytes[3] !== 0x4b // K
  ) {
    throw new FailClosed(400, "invalid_args", "invalid git bundle: missing PACK magic after header");
  }

  return { version, prerequisites, refs, packBytes };
}

/**
 * Build a Smart HTTP `git-receive-pack` request body from ref updates and pack bytes.
 */
export function buildReceivePackRequest(updates: ReceivePackCommand[], packBytes: Uint8Array): Uint8Array {
  if (updates.length === 0) {
    throw new FailClosed(400, "invalid_args", "at least one ref update is required");
  }
  const chunks: Uint8Array[] = [];
  for (let i = 0; i < updates.length; i++) {
    const u = updates[i]!;
    if (!HEX40.test(u.oldSha) || !HEX40.test(u.newSha)) {
      throw new FailClosed(400, "invalid_args", `invalid SHA in update for ${u.ref}`);
    }
    const line =
      i === 0
        ? `${u.oldSha.toLowerCase()} ${u.newSha.toLowerCase()} ${u.ref}\0report-status\n`
        : `${u.oldSha.toLowerCase()} ${u.newSha.toLowerCase()} ${u.ref}\n`;
    chunks.push(encodePktLine(line));
  }
  chunks.push(FLUSH_PKT);
  if (packBytes.byteLength > 0) {
    chunks.push(packBytes);
  }
  return concatBytes(chunks);
}

export interface ReceivePackResponse {
  unpackOk: boolean;
  unpackStatus: string;
  refs: Array<{ ref: string; ok: boolean; reason?: string }>;
}

/**
 * Parse a `git-receive-pack` response (handles plain pkt-line and side-band-64k channel 1).
 */
export function parseReceivePackResponse(body: Uint8Array): ReceivePackResponse {
  const { lines } = readPktLines(body, false);
  const statusLines: string[] = [];

  for (const line of lines) {
    if (line.byteLength === 0) continue;
    const band = line[0];
    if (band === 1) {
      // side-band-64k data channel may contain nested pkt-lines
      const nested = readPktLines(line.subarray(1), false);
      for (const nl of nested.lines) {
        statusLines.push(textDecoder.decode(nl).replace(/\r?\n$/, ""));
      }
      continue;
    }
    if (band === 2 || band === 3) {
      // progress or error band — ignore progress; record error if unpack not seen
      continue;
    }
    statusLines.push(textDecoder.decode(line).replace(/\r?\n$/, ""));
  }

  let unpackOk = false;
  let unpackStatus = "unknown";
  const refs: Array<{ ref: string; ok: boolean; reason?: string }> = [];

  for (const sl of statusLines) {
    if (sl.startsWith("unpack ")) {
      unpackStatus = sl.slice("unpack ".length).trim();
      unpackOk = unpackStatus === "ok";
    } else if (sl.startsWith("ok ")) {
      refs.push({ ref: sl.slice(3).trim(), ok: true });
    } else if (sl.startsWith("ng ")) {
      const rest = sl.slice(3);
      const sp = rest.indexOf(" ");
      if (sp > 0) {
        refs.push({ ref: rest.slice(0, sp), ok: false, reason: rest.slice(sp + 1).trim() });
      } else {
        refs.push({ ref: rest.trim(), ok: false, reason: "rejected" });
      }
    }
  }

  return { unpackOk, unpackStatus, refs };
}

/**
 * Parse a Smart HTTP `info/refs?service=git-receive-pack` response into a `ref -> sha` map.
 */
export function parseInfoRefsAdvertisement(body: Uint8Array): Map<string, string> {
  const { lines } = readPktLines(body, false);
  const refs = new Map<string, string>();
  for (const line of lines) {
    let text = textDecoder.decode(line);
    if (text.startsWith("# service=")) continue;
    const nul = text.indexOf("\0");
    if (nul >= 0) text = text.slice(0, nul);
    text = text.replace(/\r?\n$/, "");
    const sp = text.indexOf(" ");
    if (sp <= 0) continue;
    const sha = text.slice(0, sp).trim();
    const ref = text.slice(sp + 1).trim();
    if (HEX40.test(sha) && ref && ref !== "capabilities^{}") {
      refs.set(ref, sha.toLowerCase());
    }
  }
  return refs;
}
