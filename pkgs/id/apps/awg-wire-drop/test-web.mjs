// Run with Node after web/build.sh. Expected values come from the AWG
// diameter formula and IACS conductivity in floating point here, compared
// with the app's rounded text within half a unit of its last digit.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/awg-wire-drop-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
let seed = 26015;
const rand = (n) => {
	seed = (seed * 48271) % 2147483647;
	return seed % n;
};
const awg = [
	"18",
	"16",
	"14",
	"12",
	"10",
	"8",
	"6",
	"4",
	"3",
	"2",
	"1",
	"1/0",
	"2/0",
	"3/0",
	"4/0",
];
const metric = [
	"0.75",
	"1",
	"1.5",
	"2.5",
	"4",
	"6",
	"10",
	"16",
	"25",
	"35",
	"50",
	"70",
	"95",
	"120",
];
const number = (g) =>
	({ "1/0": 0, "2/0": -1, "3/0": -2, "4/0": -3 })[g] ?? Number(g);
const areaOf = (kind, g) =>
	kind === "awg"
		? (Math.PI / 4) * (0.127 * 92 ** ((36 - number(g)) / 39)) ** 2
		: Number(g);
// Ω per metre
const ohms = (area, metal) =>
	1 / (58e6 * (metal === "aluminium" ? 0.61 : 1) * area * 1e-6);
const near = (text, value, step) =>
	assert.ok(
		Math.abs(Number(text) - value) <= step / 2 + 1e-9,
		`${text} vs ${value}`,
	);
let checked = 0;
for (let round = 0; round < 120; round++) {
	const kind = rand(2) ? "awg" : "metric";
	const list = kind === "awg" ? awg : metric;
	const g = list[rand(list.length)];
	const metal = rand(3) ? "copper" : "aluminium";
	const run = (100 + rand(100000)) / 1000;
	const amps = (1 + rand(60000)) / 1000;
	const volts = [12, 24, 48, 120, 230][rand(5)];
	const most = (1 + rand(100)) / 10;
	app.update(1, "reset");
	for (const command of [
		`wire ${kind === "awg" ? g : g + "mm2"} ${metal}`,
		`run ${run}`,
		`current ${amps}`,
		`volts ${volts}`,
		`max ${most}`,
	]) {
		app.update(1, command);
		assert.equal(
			app.records().ok,
			true,
			command + ": " + app.records().message,
		);
	}
	const lines = app.records().lines;
	const area = areaOf(kind, g);
	const r = ohms(area, metal);
	const head = lines[0].match(/: ([\d.]+) mm², ([\d.]+) mΩ\/m at 20°C$/);
	near(head[1], area, 0.01);
	near(head[2], r * 1000, 0.001);
	const one = lines.find((l) => l.startsWith("Over "));
	const both = lines.find((l) => l.startsWith("Out and back"));
	const drop = r * amps * run;
	near(one.match(/drops ([\d.]+) V/)[1], drop, 0.001);
	near(both.match(/drops ([\d.]+) V/)[1], 2 * drop, 0.001);
	near(both.match(/\(([\d.]+)% of/)[1], (200 * drop) / volts, 0.1);
	const advice = lines.find((l) => l.startsWith("For at most") || l.startsWith("No size here"));
	assert.ok(lines.includes("Buttons: [play] [score] [example] [help]"));
	const fits = list.filter(
		(s) =>
			2 * ohms(areaOf(kind, s), metal) * amps * run <= (most / 100) * volts,
	);
	if (fits.length === 0) {
		assert.match(advice, /^No size here keeps the drop/);
	} else {
		assert.equal(
			advice,
			`For at most ${most.toFixed(1)}% out and back, use ${fits[0]}${kind === "awg" ? " AWG" : " mm²"} or thicker.`,
		);
	}
	const saved = app.snapshot();
	app.update(1, "reset");
	app.restore(saved);
	assert.deepEqual(app.records().lines, lines);
	checked++;
}
app.update(1, "example");
assert.equal(
	app.records().lines[4],
	"Over 15 m at 10 A, one conductor drops 0.782 V (6.5% of 12 V)",
);
console.log(`awg-wire-drop web: ${checked} random runs passed`);

// Oracle: the rendered form submitted through the player envelope must agree
// with the independent command path and must not commit partially valid input.
const submit = values => app.update(1, JSON.stringify({
  form_id:"calculate", action_id:"calculate", kind:"submit", values,
}));
const values = {wire:"2.5 mm²",metal:"aluminium",run:"50ft",current:"16",volts:"230",max:"3"};
app.update(1,"reset");
assert.match(app.view(), /Calculate/);
submit(values);
const calculated = app.records();
assert.equal(calculated.ok,true);
assert.match(calculated.lines.join("\n"), /5\.514 V/);
submit({...values,wire:"12 AWG",metal:"copper",max:"3%%"});
assert.equal(app.records().ok,false);
assert.deepEqual(app.records().lines,calculated.lines);
app.update(1,"reset");
for (const cmd of ["wire 2.5mm2 aluminium","run 50ft","current 16","volts 230","max 3"]) app.update(1,cmd);
assert.deepEqual(app.records(),calculated);
