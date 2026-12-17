// Run with Node after web/build.sh. Expected run times come from an
// independent field parser here and a day-by-day search with Date in UTC.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/cron-explain-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS = [
	"jan",
	"feb",
	"mar",
	"apr",
	"may",
	"jun",
	"jul",
	"aug",
	"sep",
	"oct",
	"nov",
	"dec",
];
const pad = (n) => String(n).padStart(2, "0");
function stamp(ms, seconds) {
	const d = new Date(ms);
	const tail = seconds ? ":" + pad(d.getUTCSeconds()) : "";
	return `${DAYS[d.getUTCDay()]} ${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())} ${pad(d.getUTCHours())}:${pad(d.getUTCMinutes())}${tail}`;
}
function name(text, names, base) {
	if (/^\d+$/.test(text)) return Number(text);
	const i = names.indexOf(text.toLowerCase());
	return i < 0 ? NaN : i + base;
}
// A set of allowed values for one field.
function parse(text, low, high, names = [], base = 0, dash = "-") {
	const set = new Set();
	for (const item of text.split(",")) {
		const [range, stepText] = item.split("/");
		const step = stepText === undefined ? 1 : Number(stepText);
		let a = low;
		let b = high;
		if (range !== "*") {
			const ends = range.split(dash).map((t) => name(t, names, base));
			a = ends[0];
			b = ends.length === 2 ? ends[1] : stepText === undefined ? a : high;
		}
		for (let v = a; v <= b; v += step) set.add(v);
	}
	return set;
}
function cronSpec(fields) {
	const [mi, h, dom, mo, dow] = fields;
	const weekdays = parse(
		dow,
		0,
		7,
		DAYS.map((d) => d.toLowerCase()),
		0,
	);
	if (weekdays.has(7)) weekdays.add(0);
	return {
		seconds: new Set([0]),
		minutes: parse(mi, 0, 59),
		hours: parse(h, 0, 23),
		days: parse(dom, 1, 31),
		months: parse(mo, 1, 12, MONTHS, 1),
		weekdays,
		either: !dom.startsWith("*") && !dow.startsWith("*"),
	};
}
function next(spec, fromSeconds, count) {
	const out = [];
	const start = (fromSeconds + 1) * 1000;
	let day = Math.floor(start / 86400000);
	const last = day + 4383;
	const times = [];
	for (const h of [...spec.hours].sort((a, b) => a - b))
		for (const m of [...spec.minutes].sort((a, b) => a - b))
			for (const s of [...spec.seconds].sort((a, b) => a - b))
				times.push((h * 3600 + m * 60 + s) * 1000);
	times.sort((a, b) => a - b);
	for (; day <= last && out.length < count; day++) {
		const d = new Date(day * 86400000);
		const dom = spec.days.has(d.getUTCDate());
		const dow = spec.weekdays.has(d.getUTCDay());
		const dayOk = spec.either ? dom || dow : dom && dow;
		if (!dayOk || !spec.months.has(d.getUTCMonth() + 1)) continue;
		if (spec.years && !spec.years.has(d.getUTCFullYear())) continue;
		for (const t of times) {
			const ms = day * 86400000 + t;
			if (ms >= start && out.length < count) out.push(ms);
		}
	}
	return out;
}
let checked = 0;
function check(command, from, spec, seconds) {
	app.update(1, "from " + new Date(from * 1000).toISOString().slice(0, 19));
	app.update(1, command);
	const records = app.records();
	assert.equal(records.ok, true, command + ": " + records.message);
	const runs = next(spec, from, 5).map((ms) => stamp(ms, seconds));
	assert.deepEqual(
		records.lines.slice(2),
		[
			`Next runs after ${stamp(from * 1000, seconds)} UTC:`,
			...(runs.length ? runs : ["none in the next 12 years"]),
		],
		command,
	);
	const saved = app.snapshot();
	app.update(1, "reset");
	app.restore(saved);
	assert.deepEqual(app.records().lines, records.lines);
	assert.equal(app.records().message, records.message);
	checked++;
}
// The issue's worked example.
app.update(1, "example");
assert.deepEqual(app.records().lines.slice(0, 4), [
	"Reads: 09:00 Monday–Friday",
	"Cron fields: 0 9 * * 1-5",
	"Next runs after Fri 2026-12-11 10:00 UTC:",
	"Mon 2026-12-14 09:00",
]);
const from = Date.UTC(2026, 11, 11, 10) / 1000;
for (const line of [
	"0 9 * * 1-5",
	"*/15 * * * *",
	"0 0 13 * 5",
	"0 0 29 2 *",
	"30 2 1 * *",
	"0 0 * * 7",
	"5 4 * * sun",
	"0 0 1 jan-mar *",
	"0 8-18/2 * * mon-fri",
	"0 22 * * 1-5",
	"15 14 1 * *",
	"23 0-20/2 * * *",
	"0 0 31 2 *",
]) {
	check("cron " + line, from, cronSpec(line.split(" ")), false);
}
// Random cron lines from many starting points, using names, lists, ranges and steps.
let seed = 26037;
const rand = (n) => {
	seed = (seed * 48271) % 2147483647;
	return seed % n;
};
function piece(low, high, names, base) {
	const a = low + rand(high - low + 1);
	const b = a + rand(high - a + 1);
	const word = (v) =>
		names && rand(2) ? names[v - base].toUpperCase() : String(v);
	switch (rand(6)) {
		case 0:
			return "*";
		case 1:
			return "*/" + (1 + rand(Math.max(1, Math.floor((high - low) / 2))));
		case 2:
			return word(a);
		case 3:
			return word(a) + "-" + word(b);
		case 4:
			return word(a) + "-" + word(b) + "/" + (1 + rand(3));
		default:
			return word(a) + "," + word(b);
	}
}
for (let i = 0; i < 300; i++) {
	const fields = [
		piece(0, 59),
		piece(0, 23),
		rand(3) ? "*" : piece(1, 28),
		rand(3) ? "*" : piece(1, 12, MONTHS, 1),
		rand(2) ? "*" : piece(0, 6, DAYS, 0),
	];
	const start =
		Date.UTC(1971 + rand(8000), rand(12), 1 + rand(28), rand(24), rand(60)) /
		1000;
	check("cron " + fields.join(" "), start, cronSpec(fields), false);
}
// systemd timers: weekday and date must both match, with seconds shown.
function timerSpec(dow, ymd, hms) {
	const [y, mo, d] = ymd.split("-");
	const [h, mi, s = "00"] = hms.split(":");
	return {
		seconds: parse(s, 0, 59, [], 0, ".."),
		minutes: parse(mi, 0, 59, [], 0, ".."),
		hours: parse(h, 0, 23, [], 0, ".."),
		days: parse(d, 1, 31, [], 0, ".."),
		months: parse(mo, 1, 12, [], 0, ".."),
		weekdays: parse(
			dow,
			0,
			6,
			DAYS.map((x) => x.toLowerCase()),
			0,
			"..",
		),
		years: parse(y, 1970, 9999, [], 0, ".."),
		either: false,
	};
}
for (const [dow, ymd, hms] of [
	["Mon..Fri", "*-*-*", "09:00"],
	["Fri", "*-*-13", "00:00"],
	["*", "*-*-01", "00:00:00"],
	["Sat,Sun", "2027..2028-*-*", "10:30:15"],
	["*", "*-01,04,07,10-01", "00:00"],
	["Wed", "*-*-*", "*:0/20"],
]) {
	check(
		`timer ${dow === "*" ? "" : dow + " "}${ymd} ${hms}`,
		from,
		timerSpec(dow, ymd, hms),
		true,
	);
}
check("timer daily", from, timerSpec("*", "*-*-*", "00:00:00"), true);
check("timer weekly", from, timerSpec("Mon", "*-*-*", "00:00:00"), true);
// Mistakes keep the view and say what is wrong.
app.update(1, "example");
const before = app.records().lines;
for (const [command, message] of [
	["cron 61 * * * *", "The minute must be from 0 to 59, not 61."],
	["cron 5-1 * * * *", "The minute range 5-1 runs backwards."],
	["cron * * * * 1-x", "Can't read '1-x' in the day of week field."],
	[
		"cron @reboot",
		"@reboot runs once when the machine starts, so it has no next run time.",
	],
]) {
	app.update(1, command);
	assert.equal(app.records().ok, false, command);
	assert.equal(app.records().message, message);
	assert.deepEqual(app.records().lines, before);
}
console.log(`cron-explain web: ${checked} schedules checked`);
