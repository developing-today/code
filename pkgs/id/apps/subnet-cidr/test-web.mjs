// Run with Node after web/build.sh. Oracles: BigInt bit masks for IPv4 and
// IPv6 prefixes, brute-force coverage for ranges and aggregation, and the
// WHATWG URL parser's IPv6 serializer, which follows RFC 5952.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const app = await WebWasmApp.instantiate(
  await readFile(new URL("./web/subnet-cidr-web.wasm", import.meta.url)),
);
const run = (command) => {
  app.update(1, command);
  return app.records();
};

let state = 0x2545f4914f6cdd1dn;
const rand = (n) => {
  state ^= (state << 13n) & 0xffffffffffffffffn;
  state ^= state >> 7n;
  state ^= (state << 17n) & 0xffffffffffffffffn;
  return Number(state % BigInt(n));
};
const ip4 = (n) => [24, 16, 8, 0].map((s) => (n >>> s) & 255).join(".");
const group = (n) => BigInt(n).toLocaleString("en-US");
const maskOf = (p) => (p === 0 ? 0 : (0xffffffff << (32 - p)) >>> 0);

// The golden fixture from #26032.
assert.deepEqual(run("192.168.1.0/26").lines, [
  "Network: 192.168.1.0/26",
  "Netmask: 255.255.255.192",
  "Wildcard mask: 0.0.0.63",
  "Broadcast: 192.168.1.63",
  "Usable hosts: 62, 192.168.1.1 to 192.168.1.62",
  "Total addresses: 64",
]);
const quarters = run("split 192.168.1.0/24 26").lines;
assert.equal(quarters.length, 5);
assert.deepEqual(
  quarters.slice(1).map((l) => l.split(":")[0]),
  ["192.168.1.0/26", "192.168.1.64/26", "192.168.1.128/26", "192.168.1.192/26"],
);

// IPv4 networks against bit masks.
let networks = 0;
for (let i = 0; i < 200; i++) {
  const addr = (rand(2 ** 32) >>> 0) >>> 0;
  const p = rand(33);
  const mask = maskOf(p);
  const net = (addr & mask) >>> 0;
  const size = 2 ** (32 - p);
  const lines = run(`${ip4(addr)}/${p}`).lines;
  const body = addr === net ? lines : lines.slice(1);
  if (addr !== net)
    assert.equal(lines[0], `Address ${ip4(addr)} is in this network`);
  assert.equal(body[0], `Network: ${ip4(net)}/${p}`);
  assert.equal(body[1], `Netmask: ${ip4(mask)}`);
  assert.equal(body[2], `Wildcard mask: ${ip4(~mask >>> 0)}`);
  if (p <= 30) {
    assert.equal(body[3], `Broadcast: ${ip4((net | ~mask) >>> 0)}`);
    assert.equal(
      body[4],
      `Usable hosts: ${group(size - 2)}, ${ip4(net + 1)} to ${ip4(net + size - 2)}`,
    );
  }
  assert.equal(body[5], `Total addresses: ${group(size)}`);
  networks++;
}

// Ranges: the blocks are aligned, disjoint, in order, and cover the range
// exactly; their count matches a greedy oracle.
const greedy = (a, b) => {
  const out = [];
  while (a <= b) {
    let k = 0;
    while (k < 32 && a % 2 ** (k + 1) === 0 && a + 2 ** (k + 1) - 1 <= b) k++;
    out.push(`${ip4(a)}/${32 - k}`);
    a += 2 ** k;
  }
  return out;
};
for (let i = 0; i < 60; i++) {
  const a = rand(2 ** 32);
  const b = Math.min(2 ** 32 - 1, a + rand(i % 2 ? 5000 : 2 ** 32));
  const r = run(`range ${ip4(a)} ${ip4(b)}`).lines;
  const blocks = greedy(a, b);
  assert.ok(
    r[0].endsWith(
      `in ${blocks.length} ${blocks.length === 1 ? "block" : "blocks"}:`,
    ),
    r[0],
  );
  const listed =
    blocks.length > 16
      ? [...blocks.slice(0, 16), `and ${blocks.length - 16} more`]
      : blocks;
  assert.deepEqual(r.slice(1), listed);
}

// Aggregation: the union of the result equals the union of the inputs,
// checked address by address inside a small universe, and no two result
// blocks could merge further.
const parse = (c) => {
  const [a, p] = c.split("/");
  const n = a.split(".").reduce((s, x) => s * 256 + Number(x), 0);
  const size = 2 ** (32 - Number(p));
  return [Math.floor(n / size) * size, Math.floor(n / size) * size + size - 1];
};
for (let i = 0; i < 40; i++) {
  const inputs = Array.from({ length: 1 + rand(8) }, () => {
    const p = 24 + rand(9);
    return `10.0.0.${rand(256)}/${p}`;
  });
  const out = run(`aggregate ${inputs.join(" ")}`).lines.slice(1);
  const covered = new Set();
  for (const c of inputs) {
    const [s, e] = parse(c);
    for (let x = s; x <= e; x++) covered.add(x);
  }
  const got = new Set();
  for (const c of out) {
    const [s, e] = parse(c);
    for (let x = s; x <= e; x++) {
      assert.ok(!got.has(x), `overlap in ${out}`);
      got.add(x);
    }
  }
  assert.deepEqual(
    [...got].sort((x, y) => x - y),
    [...covered].sort((x, y) => x - y),
  );
  for (let j = 0; j + 1 < out.length; j++) {
    const [s1, e1] = parse(out[j]);
    const [s2, e2] = parse(out[j + 1]);
    const merged =
      e1 - s1 === e2 - s2 && e1 + 1 === s2 && s1 % (2 * (e1 - s1 + 1)) === 0;
    assert.ok(!merged, `${out[j]} and ${out[j + 1]} should be one block`);
  }
}

// Masks and host counts.
const usableOf = (q) => (q === 32 ? 1 : q === 31 ? 2 : 2 ** (32 - q) - 2);
for (let p = 0; p <= 32; p++) {
  const lines = run(`mask ${ip4(maskOf(p))}`).lines;
  assert.equal(lines[0], `Prefix: /${p}`);
  const usable = usableOf(p);
  // The smallest block is the longest prefix that still holds the hosts:
  // a /30 and a /31 both hold 2 (RFC 3021, see README), so 2 needs a /31.
  let need = 0;
  for (let q = 0; q <= 32; q++) if (usableOf(q) >= usable) need = q;
  const hosts = run(`hosts ${usable}`).lines[0];
  assert.equal(
    hosts,
    `${group(usable)} ${usable === 1 ? "host needs" : "hosts need"} a /${need}`,
  );
}
assert.equal(run("mask 255.0.255.0").ok, false);

// IPv6 against the URL parser and BigInt masks.
const hex = () => (rand(5) === 0 ? 0 : rand(65536));
let sixes = 0;
for (let i = 0; i < 200; i++) {
  const groups = Array.from({ length: 8 }, () => (rand(3) === 0 ? 0 : hex()));
  const full = groups.map((g) => g.toString(16).padStart(4, "0")).join(":");
  const canonical = new URL(`http://[${full}]/`).hostname.slice(1, -1);
  const p = rand(129);
  const lines = run(`${full.toUpperCase()}/${p}`).lines;
  assert.equal(lines[0], `Compressed: ${canonical}`);
  assert.equal(lines[1], `Expanded: ${full}`);
  const value = BigInt(
    `0x${groups.map((g) => g.toString(16).padStart(4, "0")).join("")}`,
  );
  const hostBits = (1n << BigInt(128 - p)) - 1n;
  const toText = (v) => {
    const h = v.toString(16).padStart(32, "0");
    return new URL(`http://[${h.match(/..../g).join(":")}]/`).hostname.slice(
      1,
      -1,
    );
  };
  const net = value & ~hostBits & ((1n << 128n) - 1n);
  assert.equal(lines[2], `Network: ${toText(net)}/${p}`);
  assert.equal(lines[4], `Last: ${toText(net | hostBits)}`);
  assert.equal(
    lines[5],
    `Addresses: ${(1n << BigInt(128 - p)).toLocaleString("en-US")} (2^${128 - p})`,
  );
  // Its compressed form reads back the same.
  assert.equal(run(canonical).lines[0], `Compressed: ${canonical}`);
  sixes++;
}

// Errors keep the last result, and a snapshot restores the same panel.
const before = run("split 192.168.1.0/24 26");
for (const bad of [
  "256.1.1.1",
  "1::2::3",
  "10.0.0.0/33",
  "hosts 0",
  "aggregate",
]) {
  const after = run(bad);
  assert.equal(after.ok, false, bad);
  assert.deepEqual(after.lines, before.lines);
}
const saved = app.snapshot();
const parsed = JSON.parse(snapshotBody(saved));
assert.equal(parsed.schema, "id.workspace/v1");
assert.equal(parsed.app_id, "subnet-cidr");
assert.equal(parsed.command, "split 192.168.1.0/24 26");
app.update(1, "reset");
assert.deepEqual(app.records().lines, []);
app.restore(saved);
assert.deepEqual(app.records().lines, before.lines);
console.log(
  `Subnet Calculator web WASM matched ${networks} IPv4 networks and ${sixes} IPv6 prefixes against BigInt and URL oracles`,
);
