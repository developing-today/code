import test from "node:test";
import assert from "node:assert/strict";
import sample from "../hosted-worker/test/fixtures/hosted-export-sets.json" with { type: "json" };
import { compare, inspect, readView, saveView, transfer } from "./view.ts";

test("oracle: the Rust and hosted Worker fixture has four signed events and two cited files", async () => {
  const snapshot = await inspect(sample);
  assert.equal(snapshot.size, 4);
  const files = compare(snapshot, null, ["document.put"]);
  // Two events cite alpha and one cites beta. Preserve the repeated save.
  assert.equal(files.length, 3);
  assert.equal(new Set(files.map((row) => row.file)).size, 2);
  for (const blob of sample.blobs) {
    assert.ok(files.some((row) => row.file && Buffer.from(row.file).equals(Buffer.from(blob.bytes))));
  }
});

test("oracle: changing any signed or cited data refuses the whole view", async () => {
  for (const mutate of [
    (s: typeof sample) => {
      s.objects[0].bytes[40] ^= 1;
    },
    (s: typeof sample) => {
      s.objects[0].bytes[40] += 256;
    },
    (s: typeof sample) => {
      s.objects[0].hash = s.objects[1].hash;
    },
    (s: typeof sample) => {
      s.objects[0].blob_refs = [];
    },
    (s: typeof sample) => {
      s.blobs[0].bytes[0] ^= 1;
    },
    (s: typeof sample) => {
      s.objects_digest = "";
    },
    (s: typeof sample) => {
      s.objects.push(s.objects[0]);
    },
  ]) {
    const copy = structuredClone(sample);
    mutate(copy);
    await assert.rejects(inspect(copy));
  }
});

test("oracle: id-core Area tuple, canonical bytes and component-wise containment", async () => {
  const root = saveView([]);
  assert.equal(
    Buffer.from(root).toString("hex"),
    "866c69642d77696c6c6f772f763164617265616c69642e6576656e74732e763180f6f6",
  );
  for (const index of [2, 16, 21, root.length - 1]) {
    const invalid = root.slice();
    invalid[index] = 0;
    assert.throws(() => readView(invalid));
  }
  const snapshot = await inspect(sample);
  for (const event of snapshot.values()) {
    const path = [event.kind, event.author, event.id];
    for (let n = 0; n <= 3; n++) {
      const prefix = path.slice(0, n);
      assert.deepEqual(readView(saveView(prefix)), prefix);
      assert.ok(compare(snapshot, null, prefix).some((row) => row.id === event.id));
    }
    assert.equal(compare(snapshot, null, path).length, 1);
    assert.equal(compare(snapshot, null, [event.kind.slice(0, -1)]).length, 0);
  }
});

test("oracle: exhaustive set union and difference over every pair of sample subsets", async () => {
  const all = [...(await inspect(sample))];
  const subset = (mask: number) => new Map(all.filter((_, i) => mask & (1 << i)));
  for (let i = 0; i < 16; i++)
    for (let j = 0; j < 16; j++) {
      const rows = compare(subset(i), subset(j), []);
      assert.equal(rows.length, subset(i | j).size);
      for (const [mask, label] of [
        [i & j, "Both"],
        [i & ~j, "A only"],
        [j & ~i, "B only"],
      ] as const) {
        assert.deepEqual(
          new Set(compare(subset(i), subset(j), [], label).map((row) => row.id)),
          new Set(subset(mask).keys()),
        );
      }
    }
});

test("oracle: every non-empty selection reopens with exactly the selected signed bytes and only cited files", async () => {
  const all = [...(await inspect({ ...sample, state: { private: "never copy" } }))];
  for (let mask = 1; mask < 1 << all.length; mask++) {
    const selection = new Map(all.filter((_, i) => mask & (1 << i)));
    const rows = compare(selection, null, []);
    const payload = await transfer(rows);
    const wire = JSON.parse(new TextDecoder().decode(payload));
    assert.deepEqual(Object.keys(wire).sort(), Object.keys(sample).sort());
    const restored = await inspect(wire);
    assert.deepEqual(restored, selection);
    const hashes = [...new Set(rows.flatMap((row) => (row.fileHash ? [row.fileHash] : [])))];
    assert.deepEqual(
      wire.blobs,
      sample.blobs.filter((blob) => hashes.includes(blob.hash)),
    );
    assert.deepEqual(await transfer([...rows].reverse()), payload);
  }
});

test("oracle: missing-only transfer closes the difference without modifying either input", async () => {
  const b = await inspect(sample);
  const a = new Map([...b].slice(0, 2));
  const incoming = await transfer(compare(a, b, [], "B only"));
  const added = await inspect(JSON.parse(new TextDecoder().decode(incoming)));
  const combined = await transfer(compare(a, added, []));
  const merged = await inspect(JSON.parse(new TextDecoder().decode(combined)));
  assert.deepEqual(merged, b);
  assert.deepEqual(compare(merged, b, [], "B only"), []);
  assert.equal(a.size, 2);
  assert.equal(b.size, 4);
  const [wanted] = [...added.values()];
  const area = readView(saveView([wanted.kind, wanted.author, wanted.id]));
  assert.deepEqual(
    compare(a, b, area, "B only").map((x) => x.id),
    [wanted.id],
  );
  assert.deepEqual(compare(a, b, area, "A only"), []);
});

test("oracle: no download from an empty, oversized, conflicting or damaged selection", async () => {
  const [row] = [...(await inspect(sample)).values()];
  await assert.rejects(transfer([]), /2,000/);
  await assert.rejects(transfer(Array(2001).fill(row)), /2,000/);
  await assert.rejects(transfer([row, { ...row, id: "0".repeat(64) }]), /conflicting/);
  await assert.rejects(transfer([{ ...row, file: undefined }]));
  const broken = row.bytes.slice();
  broken[40] ^= 1;
  await assert.rejects(transfer([{ ...row, bytes: broken }]));
});
