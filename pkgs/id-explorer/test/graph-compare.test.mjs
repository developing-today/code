import assert from "node:assert/strict";
import test from "node:test";
import { descriptor, digest } from "../graph/pack.mjs";
import { graphRecord } from "../src/namespace-registry.mjs";
import { compareRevisions, mergeRevisions } from "../src/graph-compare.mjs";

function rev(text, format = "text") {
  const bytes = typeof text === "string" ? new TextEncoder().encode(text) : text;
  const file = { kind: "file", format, label: "notes", sources: [], size: bytes.length, hash: digest(bytes) };
  return { id: descriptor(file), file, bytes };
}
const read = result => new TextDecoder("utf-8", { ignoreBOM: true }).decode(result.output.bytes);
const merge = (a, b, c) => mergeRevisions({ base: rev(a), left: rev(b), right: rev(c) });

test("edits reconstruct every short sequence, including repeated lines, with minimal insertion/deletion cost", () => {
  const cases = [[]];
  for (let i = 0; i < 4; i++)
    for (const prefix of cases.filter(p => p.length === i))
      for (const line of ["X\n", "Y\r\n"]) cases.push([...prefix, line]);
  function distance(a, b) {
    if (!a.length || !b.length) return a.length + b.length;
    if (a[0] === b[0]) return distance(a.slice(1), b.slice(1));
    return 1 + Math.min(distance(a.slice(1), b), distance(a, b.slice(1)));
  }
  const values = cases.map(rows => rev(rows.join("")));
  for (const [i, a] of cases.entries()) for (const [j, b] of cases.entries()) {
    const { edits, similarity } = compareRevisions(values[i], values[j]);
    let at = 0, cost = 0;
    const out = [];
    for (const { start, end, next, removed, added } of edits) {
      assert.ok(at <= start && start <= end && end <= a.length);
      out.push(...a.slice(at, start));
      assert.equal(out.length, next);
      assert.deepEqual(a.slice(start, end), removed);
      cost += removed.length + added.length;
      out.push(...added);
      at = end;
    }
    out.push(...a.slice(at));
    assert.deepEqual(out, b);
    assert.equal(cost, distance(a, b));
    assert.equal(similarity, 1 - cost / Math.max(1, a.length + b.length));
  }
});

test("ordered parents distinguish a merge from a chosen side and from a reversed merge", () => {
  const base = rev("root\n"), left = rev("first"), right = rev("second");
  const request = { base, left, right }, untouched = structuredClone(request);
  const plan = mergeRevisions(request);
  assert.equal(plan.output, null);
  const [{ conflict }] = plan.conflicts;
  const choose = (...resolutions) => mergeRevisions({ ...request, resolutions });
  const use = { conflict, choice: "left" };
  const selected = choose(use);
  assert.equal(read(selected), "first");
  assert.notEqual(descriptor(selected.output.file), left.id);
  assert.equal(selected.output.file.hash, left.file.hash);
  assert.deepEqual(selected.output.file.sources, [graphRecord({ schema: "id.fork.parents/v1",
    base: base.id, left: left.id, right: right.id }).id]);
  assert.deepEqual(choose(use), selected);
  const other = { base, left: right, right: left };
  assert.throws(() => mergeRevisions({ ...other, resolutions: [use] }));
  const reverse = mergeRevisions({ ...other, resolutions: [
    { conflict: mergeRevisions(other).conflicts[0].conflict, choice: "right" }] });
  assert.notEqual(descriptor(reverse.output.file), descriptor(selected.output.file));
  assert.equal(read(choose({ conflict, choice: "edit", text: "both" })), "both");
  assert.throws(() => choose(use, use));
  for (const invalid of [{ conflict, choice: "approve" }, { ...use, text: "" }, { ...use, conflict: left.id },
    { conflict, choice: "edit", text: "\ud800" }]) assert.throws(() => choose(invalid));
  assert.deepEqual(untouched, request);
});

test("exact line endings survive adjacent edits and insertions at the same gap are explicit", () => {
  assert.equal(read(merge("a\nb\nc", "\ufeffA\r\nb\nc", "a\nB\nc")), "\ufeffA\r\nB\nc");
  assert.equal(read(merge("a\n", "a\nb", "a\nb")), "a\nb");
  const [{ start, end, base, left, right }] = merge("a\n", "a\nb", "a\nc").conflicts;
  assert.deepEqual([start, end, base, left, right], [1, 1, "", "b", "c"]);
  assert.equal(read(merge("a\nb\nc", "a\nc", "a\nb\n")), "a\n");
  assert.equal(read(merge("", "", "a\n\n")), "a\n\n");
});

test("bad hashes, unparseable data, binary, documents and work beyond bounds never auto-merge", () => {
  const base = rev("a\n"), left = rev("b\n");
  for (const right of [rev("X", "bytes"), rev("x\0"), rev(Uint8Array.of(255)), rev("z".repeat(1048577)),
    rev("y\n".repeat(4097)), rev("{", "json")]) {
    assert.equal(compareRevisions(left, right).kind, "unavailable");
    assert.equal(compareRevisions(right, right).similarity, null);
    assert.throws(() => mergeRevisions({ base, left, right }));
  }
  assert.equal(compareRevisions(rev("x\n".repeat(2048)), rev("y\n".repeat(2048))).kind, "unavailable");
  assert.equal(compareRevisions(rev("{}", "json"), rev("{", "json")).kind, "unavailable");
  assert.throws(() => compareRevisions(base, { ...left, bytes: base.bytes }));
  assert.throws(() => compareRevisions(base, { ...left, id: base.id }));
  assert.throws(() => mergeRevisions({ base, left, right: { ...rev("c"), document: base.id } }));
  const data = { base: rev("{}", "json"), left: rev("[]", "json"), right: rev("42", "json") };
  const [{ conflict }] = mergeRevisions(data).conflicts;
  assert.throws(() => mergeRevisions({ ...data, resolutions: [{ conflict, choice: "edit", text: "{" }] }));
});
