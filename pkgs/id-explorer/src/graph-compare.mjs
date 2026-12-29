// Revision-aware line comparison on an already authorized pair. Line
// endings are part of the data. No conflict markers enter graph bytes.
import { descriptor, digest } from "../graph/pack.mjs";
import { graphRecord } from "./namespace-registry.mjs";

const encoder = new TextEncoder();
const decoder = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
const maxBytes = 1 << 20, maxLines = 4096, maxCells = 4_000_000;

function check(ok) {
  if (!ok) throw Error("Invalid revision");
}

function lines(value) {
  const { id, file, bytes } = value;
  check(descriptor(file) === id);
  if (file.kind !== "file") return null;
  check(bytes instanceof Uint8Array && bytes.length === file.size && digest(bytes) === file.hash);
  if (file.format === "bytes" || bytes.length > maxBytes) return null;
  try {
    const text = decoder.decode(bytes);
    if (text.includes("\0")) return null;
    if (file.format !== "text") JSON.parse(text);
    const pieces = text.split("\n", maxLines + 2);
    if (pieces.length > maxLines + 1) return null;
    const rows = pieces.map((line, i) => i === pieces.length - 1 ? line : line + "\n");
    if (rows.at(-1) === "") rows.pop();
    return rows.length <= maxLines ? rows : null;
  } catch { return null; }
}

// Bounded longest common subsequence. Trim equal outer spans before
// allocating the grid. Ties consume a deletion before an insertion.
function delta(a, b) {
  let i = 0, n = a.length, m = b.length;
  while (i < n && i < m && a[i] === b[i]) i++;
  while (n > i && m > i && a[n - 1] === b[m - 1]) { n--; m--; }
  const start = i, width = m - start + 1, cells = (n - start + 1) * width;
  if (cells > maxCells) return null;
  const grid = new Uint16Array(cells);
  const idx = (row, col) => (row - start) * width + col - start;
  for (let r = n - 1; r >= start; r--)
    for (let c = m - 1; c >= start; c--) grid[idx(r, c)] = a[r] === b[c] ?
      grid[idx(r + 1, c + 1)] + 1 : Math.max(grid[idx(r + 1, c)], grid[idx(r, c + 1)]);
  const edits = [];
  let j = i;
  while (i < n || j < m) {
    if (i < n && j < m && a[i] === b[j]) { i++; j++; continue; }
    const from = i, to = j;
    while ((i < n || j < m) && !(i < n && j < m && a[i] === b[j])) {
      if (j >= m || (i < n && grid[idx(i + 1, j)] >= grid[idx(i, j + 1)])) i++;
      else j++;
    }
    edits.push({ start: from, end: i, next: to, removed: a.slice(from, i), added: b.slice(to, j) });
  }
  return edits;
}

export function compareRevisions(left, right) {
  const a = lines(left), b = lines(right);
  const ids = { left: left.id, right: right.id };
  if (a && b && left.id === right.id) return { ...ids, kind: "identical", edits: [], similarity: 1 };
  const edits = a && b && left.file.format === right.file.format ? delta(a, b) : null;
  if (!edits) return { ...ids, kind: "unavailable", edits: null, similarity: null };
  const changes = edits.reduce((n, e) => n + e.removed.length + e.added.length, 0);
  return { ...ids, kind: "lines", edits, similarity: 1 - changes / Math.max(1, a.length + b.length) };
}

function apply(base, start, end, edits) {
  let at = start, text = "";
  for (const change of edits) {
    text += base.slice(at, change.start).join("") + change.added.join("");
    at = change.end;
  }
  return text + base.slice(at, end).join("");
}

export function mergeRevisions({ base, left, right, resolutions = [] }) {
  check(!base.document && !left.document && !right.document && Array.isArray(resolutions) &&
    resolutions.length <= maxLines);
  const a = lines(base), b = lines(left), c = lines(right);
  check(a && b && c && base.file.format === left.file.format && base.file.format === right.file.format);
  const l = delta(a, b), r = delta(a, c);
  check(l && r);
  const changes = [...l.map(change => ({ ...change, side: "left" })),
    ...r.map(change => ({ ...change, side: "right" }))].sort((x, y) => x.start - y.start || x.end - y.end);
  const ids = { base: base.id, left: left.id, right: right.id };
  const pending = new Map(), conflicts = [], choices = [];
  for (const resolution of resolutions) {
    const { conflict, choice, text } = resolution;
    check(!pending.has(conflict) && ["left", "right", "base", "edit"].includes(choice));
    if (choice === "edit") check(typeof text === "string" && text.length <= maxBytes && !/[\0\p{Cs}]/u.test(text));
    else check(text === undefined);
    pending.set(conflict, resolution);
  }
  let cursor = 0, text = "";
  for (let i = 0; i < changes.length;) {
    const start = changes[i].start;
    let end = changes[i].end;
    const edits = { left: [], right: [] };
    // Adjacent edits commute. Treat changes at the very same start
    // conservatively, including two insertions at the same gap.
    while (i < changes.length && (changes[i].start === start || changes[i].start < end)) {
      const edit = changes[i++];
      edits[edit.side].push(edit);
      end = Math.max(end, edit.end);
    }
    text += a.slice(cursor, start).join("");
    const region = { base: a.slice(start, end).join(""),
      left: apply(a, start, end, edits.left), right: apply(a, start, end, edits.right) };
    if (region.left === region.right || region.right === region.base) text += region.left;
    else if (region.left === region.base) text += region.right;
    else {
      const conflict = graphRecord({ schema: "id.fork.conflict/v1", ...ids, start, end }).id;
      const action = pending.get(conflict);
      if (!action) conflicts.push({ conflict, start, end, ...region });
      else {
        const value = action.choice === "edit" ? action.text : region[action.choice];
        text += value;
        choices.push({ conflict, choice: action.choice, hash: digest(encoder.encode(value)) });
        pending.delete(conflict);
      }
    }
    check(text.length <= maxBytes);
    cursor = end;
  }
  check(!pending.size);
  text += a.slice(cursor).join("");
  let output = null;
  if (!conflicts.length) {
    const bytes = encoder.encode(text);
    check(bytes.length <= maxBytes);
    if (base.file.format !== "text") JSON.parse(text);
    // The file descriptor commits to this ordered merge even when the
    // chosen bytes are exactly those of a parent. Preserve the original
    // source descriptors through the signed parent records.
    const parents = graphRecord({ schema: "id.fork.parents/v1", ...ids }).id;
    const file = { ...base.file, sources: [parents], size: bytes.length, hash: digest(bytes) };
    output = { file, bytes };
  }
  const proof = graphRecord({ schema: "id.fork.merge-lines/v1", ...ids, choices,
    unresolved: conflicts.map(row => row.conflict), target: output ? descriptor(output.file) : null }).id;
  return { proof, conflicts, output };
}
