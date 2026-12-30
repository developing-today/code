// Run with Node after web/build.sh. Expected plans come from an independent
// IPv4 model here that compares networks by masking, not by division.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// Game-mode guidance (goal, challenge and button lines) sits beside the
// tool's own answer lines; these checks are about the answer. Config
// sections like [Interface] and [Peer] are answer lines.
const isAnswer = (line) =>
  !/^(GOAL|Challenge|Buttons):|^Goal: \d+ \||^Type play to start/.test(line);

const file = new URL("./web/wireguard-planner-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
let seed = 26035;
const rand = (n) => {
	seed = (seed * 48271) % 2147483647;
	return seed % n;
};
const dotted = (n) =>
	[n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255].join(".");
const mask = (bits) => (bits === 0 ? 0 : (0xffffffff << (32 - bits)) >>> 0);
const shown = (net) => dotted(net.base) + "/" + net.bits;
const overlap = (a, b) => {
	const m = mask(Math.min(a.bits, b.bits));
	return (a.base & m) >>> 0 === (b.base & m) >>> 0;
};
const holds = (net, addr) => (addr & mask(net.bits)) >>> 0 === net.base;
function expected(net, peers) {
	const size = 2 ** (32 - net.bits);
	const head = `Subnet ${shown(net)}: this interface is ${dotted(net.base + 1)}, ${peers.length} of ${size - 3} peer addresses used`;
	const rows = peers.map(
		(p) =>
			`${p.name} ${dotted(p.addr)}: AllowedIPs ${p.allowed.map(shown).join(", ")}; no endpoint; keepalive off`,
	);
	const found = [];
	peers.forEach((first, i) => {
		for (const second of peers.slice(i + 1)) {
			for (const a of first.allowed) {
				for (const b of second.allowed) {
					if (!overlap(a, b)) continue;
					if (a.bits === b.bits) {
						found.push(
							`Overlap: ${first.name} and ${second.name} both allow ${shown(a)}; WireGuard keeps it only for ${second.name}, the later peer.`,
						);
					} else {
						const [outer, outerName, inner, innerName] =
							a.bits < b.bits
								? [a, first.name, b, second.name]
								: [b, second.name, a, first.name];
						found.push(
							`Overlap: ${innerName}'s ${shown(inner)} is inside ${outerName}'s ${shown(outer)}, so traffic to ${shown(inner)} goes to ${innerName}, not ${outerName}.`,
						);
					}
				}
			}
		}
	});
	for (const p of peers) {
		if (!p.allowed.some((n) => holds(n, p.addr))) {
			found.push(
				`Check: ${p.name}'s AllowedIPs leave out its own address ${dotted(p.addr)}, so packets from it are dropped.`,
			);
		}
	}
	const tail =
		found.length === 0 && peers.length > 0 ? ["No AllowedIPs overlap."] : found;
	return [head, ...rows, ...tail];
}
let checked = 0;
for (let round = 0; round < 60; round++) {
	const bits = 20 + rand(9);
	const size = 2 ** (32 - bits);
	const base =
		(((10 << 24) | (rand(256) << 16) | (rand(256) << 8)) & mask(bits)) >>> 0;
	const net = { base, bits };
	app.update(1, "reset");
	app.update(1, "subnet " + shown(net));
	assert.equal(app.records().ok, true, app.records().message);
	const peers = [];
	const count = 1 + rand(5);
	for (let k = 0; k < count; k++) {
		const name = "p" + k;
		const used = new Set(peers.map((p) => p.addr));
		let addr = base + 2;
		while (used.has(addr)) addr++;
		if (addr + 1 >= base + size) break;
		app.update(1, "peer " + name);
		assert.equal(app.records().ok, true, app.records().message);
		const allowed = [];
		const n = 1 + rand(3);
		for (let j = 0; j < n; j++) {
			const b = bits + rand(33 - bits);
			const start = (base + rand(size)) & mask(b);
			allowed.push({ base: start >>> 0, bits: b });
		}
		app.update(1, `allow ${name} ${allowed.map(shown).join(",")}`);
		assert.equal(app.records().ok, true, app.records().message);
		peers.push({ name, addr, allowed });
	}
	const records = app.records();
	assert.deepEqual(records.lines.filter(isAnswer), expected(net, peers));
	const saved = app.snapshot();
	app.update(1, "reset");
	app.restore(saved);
	assert.deepEqual(app.records().lines.filter(isAnswer), records.lines.filter(isAnswer));
	app.update(1, "config");
	const config = app.records().lines.filter(isAnswer);
	assert.equal(config[1], `Address = ${dotted(base + 1)}/${bits}`);
	for (const p of peers) {
		assert.ok(
			config.includes(`AllowedIPs = ${p.allowed.map(shown).join(", ")}`),
		);
	}
	assert.ok(
		!config.some((line) => /PrivateKey = [A-Za-z0-9+/]{43}=/.test(line)),
	);
	checked++;
}
app.update(1, "example");
assert.equal(
	app.records().lines.filter(isAnswer).at(-1),
	"Overlap: phone's 10.6.0.0/25 is inside laptop's 10.6.0.0/24, so traffic to 10.6.0.0/25 goes to phone, not laptop.",
);
// Game checks from a restored seed-0 snapshot: cycling reset four
// times must not replay the identical campaign (job 3 has moved, so
// the memorised answer misses), and junk planner verbs after a win
// must not wipe the finished campaign.
const idleSeed0 =
	"wireguard-planner 1\nsubnet unset\nlisten 51820\nview summary\nok 1\nmessage hi\nwg2 0 1 1";
app.restore(idleSeed0);
for (const command of ["play", "reset", "reset", "reset", "reset", "answer 253", "answer 128", "answer 2"]) {
	app.update(1, command);
}
assert.equal(app.records().ok, true, app.records().message);
assert.ok(app.records().lines.some((line) => line.includes("Job 3/8")), app.records().lines.join("\n"));
assert.ok(app.records().message.includes("Too low"), app.records().message);
app.update(1, "answer 6");
assert.ok(app.records().lines.some((line) => line.includes("Job 4/8")), app.records().lines.join("\n"));
assert.ok(app.snapshot().includes("\nwg3 4\n"), app.snapshot());
app.restore(idleSeed0);
for (const command of ["play", "answer 253", "answer 128", "answer 2", "answer 3", "answer 25", "answer 14", "answer 51820", "answer 65534"]) {
	app.update(1, command);
}
assert.ok(app.records().lines.some((line) => line.includes("YOU WIN")), app.records().lines.join("\n"));
app.update(1, "subnet x");
assert.equal(app.records().ok, false, app.records().message);
assert.ok(app.records().lines.some((line) => line.includes("YOU WIN")), app.records().lines.join("\n"));
app.update(1, "config now");
assert.equal(app.records().ok, false, app.records().message);
assert.ok(app.records().message.startsWith("NOTICE:"), app.records().message);
assert.ok(app.records().lines.some((line) => line.includes("YOU WIN")), app.records().lines.join("\n"));
app.update(1, "subnet 10.6.0.0/24");
assert.equal(app.records().ok, true, app.records().message);
assert.ok(app.records().lines.some((line) => line.startsWith("Subnet 10.6.0.0/24")), app.records().lines.join("\n"));
console.log(`wireguard-planner web: ${checked} random plans passed`);
