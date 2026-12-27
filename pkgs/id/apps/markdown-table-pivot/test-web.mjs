// Run with Node after web/build.sh. Expected tables come from an
// independent CSV writer, pivot and sort here, with BigInt for exact sums.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// Game-mode guidance (GOAL, Challenge and button lines) sits beside the
// tool's own answer lines; these checks are about the answer.
const isAnswer = (line) => !/^(GOAL|Challenge|Buttons):/.test(line) && !/^(\[[^\]]+\]\s*)+$/.test(line);
const file = new URL("./web/markdown-table-pivot-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
let seed = 26073;
const rand = (n) => {
	seed = (seed * 48271) % 2147483647;
	return seed % n;
};
const quote = (cell) =>
	/[,"]/.test(cell) || /^ | $/.test(cell)
		? '"' + cell.replaceAll('"', '""') + '"'
		: cell;
const csv = (table) => table.map((row) => row.map(quote).join(","));
const NUM = /^[+-]?\d{1,10}(\.\d{1,6})?$/;
function micros(text) {
	const [whole, fraction = ""] = text.replace(/^[+-]/, "").split(".");
	const value = BigInt(whole) * 1000000n + BigInt(fraction.padEnd(6, "0"));
	return text.startsWith("-") ? -value : value;
}
function show(value, places) {
	const sign = value < 0n ? "-" : "";
	const abs = value < 0n ? -value : value;
	const whole = (abs / 1000000n).toString();
	const fraction = (abs % 1000000n)
		.toString()
		.padStart(6, "0")
		.slice(0, places);
	return places === 0 ? sign + whole : sign + whole + "." + fraction;
}
const places = (text) => (text.split(".")[1] ?? "").length;
function load(table) {
	app.update(1, "reset");
	for (const line of csv(table)) app.update(1, "row " + line);
	assert.deepEqual(app.records().lines.filter(isAnswer).length > 0, true);
	app.update(1, "as csv");
	assert.deepEqual(app.records().lines.filter(isAnswer), csv(table));
}
let checked = 0;
function expectTable(command, table) {
	app.update(1, command);
	const records = app.records();
	assert.equal(records.ok, true, command + ": " + records.message);
	assert.deepEqual(records.lines.filter(isAnswer), csv(table), command);
	const saved = app.snapshot();
	app.update(1, "reset");
	app.restore(saved);
	assert.deepEqual(app.records().lines.filter(isAnswer), records.lines.filter(isAnswer));
	assert.equal(app.records().message, records.message);
	checked++;
}
function pivot(table, g, v, how) {
	const body = table.slice(1);
	const keys = [...new Set(body.map((r) => r[g]))];
	const rows = keys.map((key) => {
		const cells = body.filter((r) => r[g] === key).map((r) => r[v]);
		const values = cells.filter((c) => c !== "");
		if (how === "count") return [key, String(cells.length)];
		if (values.length === 0) return [key, how === "sum" ? "0" : ""];
		if (how === "sum")
			return [
				key,
				show(
					values.reduce((a, c) => a + micros(c), 0n),
					Math.max(...values.map(places)),
				),
			];
		const pick = values.reduce((best, c) =>
			(how === "min" ? micros(c) < micros(best) : micros(c) > micros(best))
				? c
				: best,
		);
		return [key, show(micros(pick), places(pick))];
	});
	return [
		[table[0][g], how === "count" ? "count" : `${table[0][v]} (${how})`],
		...rows,
	];
}
function sort(table, c, desc) {
	const body = table.slice(1).map((row, i) => ({ row, i }));
	const filled = body.map((e) => e.row[c]).filter((x) => x !== "");
	const numeric = filled.length > 0 && filled.every((x) => NUM.test(x));
	const cmpText = (a, b) => (a < b ? -1 : a > b ? 1 : 0);
	body.sort((a, b) => {
		const x = a.row[c];
		const y = b.row[c];
		if (x === "" || y === "") return x === y ? a.i - b.i : x === "" ? 1 : -1;
		let r = numeric
			? Number(micros(x) - micros(y) > 0n) - Number(micros(x) - micros(y) < 0n)
			: cmpText(x.toLowerCase(), y.toLowerCase()) || cmpText(x, y);
		if (desc) r = -r;
		return r || a.i - b.i;
	});
	return [table[0], ...body.map((e) => e.row)];
}
// The issue's worked examples.
app.update(1, "example");
app.update(1, "as csv");
assert.deepEqual(app.records().lines.filter(isAnswer), [
	"region,sales (sum)",
	"North,150",
	"South,250",
]);
load([
	["a", "b", "c"],
	["1", "2", "3"],
]);
expectTable("transpose", [
	["a", "1"],
	["b", "2"],
	["c", "3"],
]);
// Random tables: groups, numbers, text with commas, quotes and spaces.
const words = ["red", "Blue", "blue", "x,y", 'say "hi"', " pad ", "Zed", "é"];
const number = () =>
	rand(5) === 0
		? ""
		: (rand(3) === 0 ? "-" : "") +
			rand(100000) +
			(rand(2) ? "." + String(rand(1000)).padStart(1 + rand(3), "0") : "");
for (let t = 0; t < 40; t++) {
	const width = 2 + rand(4);
	const height = 1 + rand(12);
	const header = Array.from({ length: width }, (_, i) => "col" + i);
	const kinds = header.map(() => rand(2));
	const table = [
		header,
		...Array.from({ length: height }, () =>
			kinds.map((k, i) =>
				i === 0 ? words[rand(3)] : k ? number() : words[rand(words.length)],
			),
		),
	];
	load(table);
	expectTable(
		"transpose",
		table[0].map((_, c) => table.map((r) => r[c])),
	);
	for (const how of ["sum", "count", "min", "max"]) {
		const v = 1 + rand(width - 1);
		const okValues = table.slice(1).every((r) => r[v] === "" || NUM.test(r[v]));
		if (how !== "count" && !okValues) continue;
		load(table);
		expectTable(`pivot col0 ${v + 1} ${how}`, pivot(table, 0, v, how));
	}
	for (const desc of [false, true]) {
		const c = rand(width);
		load(table);
		expectTable(`sort col${c}${desc ? " desc" : ""}`, sort(table, c, desc));
	}
}
console.log(`markdown-table-pivot web: ${checked} tables checked`);
