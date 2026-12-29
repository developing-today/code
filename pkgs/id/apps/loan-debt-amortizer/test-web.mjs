// Run with Node after web/build.sh. Expected schedules and payoff plans come
// from an independent BigInt model here, written from the README's rules.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

// Game-mode guidance (GOAL, Challenge and button lines) sits beside the
// tool's own answer lines; these checks are about the answer.
const isAnswer = (line) => !/^(GOAL|Challenge|Buttons):/.test(line) && !/^(\[[^\]]+\]\s*)+$/.test(line);
const file = new URL("./web/loan-debt-amortizer-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
let seed = 26097;
const rand = (n) => {
	seed = (seed * 48271) % 2147483647;
	return seed % n;
};
// cents, and APR in thousandths of a percent
const charge = (balance, rate) => (balance * rate * 2n + 1200000n) / 2400000n;
const money = (cents) => {
	const whole = (cents / 100n).toString().replace(/\B(?=(\d{3})+$)/g, ",");
	return "$" + whole + "." + (cents % 100n).toString().padStart(2, "0");
};
const percent = (rate) =>
	(Number(rate) / 1000).toFixed(3).replace(/\.?0+$/, "") + "%";
const months = (n) => (n === 1 ? "1 month" : n + " months");
function schedule(principal, rate, term) {
	const clears = (c) => {
		let b = principal;
		for (let k = 0; k < term; k++) {
			const owed = b + charge(b, rate);
			if (c >= owed) return true;
			b = owed - c;
		}
		return false;
	};
	// linear scan from the interest-free share keeps this independent of a bisection
	let c = (principal + BigInt(term) - 1n) / BigInt(term);
	let step = 1n << 20n;
	while (step > 0n) {
		while (!clears(c + step - 1n) && step > 0n) c += step;
		step /= 2n;
	}
	while (!clears(c)) c++;
	while (c > 1n && clears(c - 1n)) c--;
	const rows = [];
	let b = principal;
	while (b > 0n) {
		const i = charge(b, rate);
		const owed = b + i;
		const paid = c < owed ? c : owed;
		b = owed - paid;
		rows.push({ i, p: paid - i, b, paid });
	}
	return { c, rows };
}
function loanLines(principal, rate, term) {
	const { c, rows } = schedule(principal, rate, term);
	const interest = rows.reduce((s, r) => s + r.i, 0n);
	const last = rows.at(-1).paid;
	const note = last === c ? "" : `, with a last payment of ${money(last)}`;
	const out = [
		`Payment ${money(c)} a month for ${months(rows.length)} at ${percent(rate)} APR${note}`,
		`Total interest ${money(interest)}; total paid ${money(principal + interest)}`,
	];
	if (rows.length <= 24) {
		rows.forEach((r, k) =>
			out.push(
				`Month ${k + 1}: interest ${money(r.i)}, principal ${money(r.p)}, balance ${money(r.b)}`,
			),
		);
	} else {
		for (let y = 0; y * 12 < rows.length; y++) {
			const part = rows.slice(y * 12, y * 12 + 12);
			out.push(
				`Year ${y + 1}: interest ${money(part.reduce((s, r) => s + r.i, 0n))}, principal ${money(part.reduce((s, r) => s + r.p, 0n))}, balance ${money(part.at(-1).b)}`,
			);
		}
	}
	return out;
}
function payoff(debts, budget, key) {
	const order = debts.map((_, k) => k).sort(key);
	const left = debts.map((d) => d.balance);
	let month = 0;
	let interest = 0n;
	const done = [];
	while (left.some((b) => b > 0n)) {
		if (month >= 1200 || left.some((b) => b > 10000000000000n)) return null;
		month++;
		left.forEach((b, k) => {
			const i = charge(b, debts[k].rate);
			left[k] = b === 0n ? 0n : b + i;
			interest += i;
		});
		let pool = budget;
		left.forEach((b, k) => {
			const pay = b < debts[k].minimum ? b : debts[k].minimum;
			left[k] -= pay;
			pool -= pay;
		});
		for (const k of order) {
			const pay = left[k] < pool ? left[k] : pool;
			left[k] -= pay;
			pool -= pay;
		}
		left.forEach((b, k) => {
			if (b === 0n && !done.includes(k)) done.push(k);
		});
	}
	return { month, interest, names: done.map((k) => debts[k].name) };
}
const cmp = (x, y) => (x < y ? -1 : x > y ? 1 : 0);
let checked = 0;
for (let round = 0; round < 40; round++) {
	const principal = BigInt(100 + rand(5000000));
	const rate = BigInt(rand(4) === 0 ? 0 : rand(30000));
	const term = 1 + rand(rand(2) ? 24 : 480);
	app.update(1, "reset");
	app.update(1, `loan ${money(principal)} ${percent(rate)} ${term}`);
	assert.equal(app.records().ok, true, app.records().message);
	assert.deepEqual(app.records().lines.filter(isAnswer), loanLines(principal, rate, term));
	checked++;
}
for (let round = 0; round < 40; round++) {
	app.update(1, "reset");
	const debts = [];
	for (let k = 0; k < 2 + rand(4); k++) {
		const d = {
			name: "d" + k,
			balance: BigInt(1000 + rand(1000000)),
			rate: BigInt(rand(30000)),
			minimum: BigInt(500 + rand(10000)),
		};
		debts.push(d);
		app.update(
			1,
			`debt ${d.name} ${money(d.balance)} ${percent(d.rate)} ${money(d.minimum)}`,
		);
		assert.equal(app.records().ok, true, app.records().message);
	}
	const minimums = debts.reduce((s, d) => s + d.minimum, 0n);
	const budget = minimums + BigInt(rand(50000));
	app.update(1, `budget ${money(budget)}`);
	const avalanche = payoff(
		debts,
		budget,
		(a, b) =>
			cmp(debts[b].rate, debts[a].rate) ||
			cmp(debts[a].balance, debts[b].balance) ||
			a - b,
	);
	const snowball = payoff(
		debts,
		budget,
		(a, b) =>
			cmp(debts[a].balance, debts[b].balance) ||
			cmp(debts[b].rate, debts[a].rate) ||
			a - b,
	);
	const lines = app.records().lines.filter(isAnswer);
	assert.equal(lines.length, debts.length + (avalanche && snowball ? 4 : 2));
	if (avalanche && snowball) {
		assert.equal(
			lines[debts.length + 1],
			`Avalanche (highest APR first): debt-free in ${months(avalanche.month)}, interest ${money(avalanche.interest)}; pays off ${avalanche.names.join(", ")}`,
		);
		assert.equal(
			lines[debts.length + 2],
			`Snowball (smallest balance first): debt-free in ${months(snowball.month)}, interest ${money(snowball.interest)}; pays off ${snowball.names.join(", ")}`,
		);
		assert.ok(avalanche.interest <= snowball.interest);
	}
	const saved = app.snapshot();
	app.update(1, "reset");
	app.restore(saved);
	assert.deepEqual(app.records().lines.filter(isAnswer), lines);
	checked++;
}
app.update(1, "example");
assert.equal(
	app.records().lines.filter(isAnswer)[0],
	"Payment $88.85 a month for 12 months at 12% APR, with a last payment of $88.84",
);
app.update(1, "debts");
assert.equal(
	app.records().lines.filter(isAnswer).at(-1),
	"Avalanche saves $152.21 in interest.",
);
// Challenge mode: button words alone win level 1, typed dawdling
// loses it, hints are capped, and invalid input changes nothing.
app.update(1, "reset");
app.update(1, "challenge");
assert.ok(app.records().lines.some((line) => line.startsWith("GOAL:")));
assert.ok(app.records().lines.some((line) => line.startsWith("DANGER:")));
app.update(1, "frobnicate");
assert.equal(app.records().ok, false);
assert.match(app.records().message, /not a command/);
app.update(1, "loan 600 12% 6");
assert.equal(app.records().ok, false);
assert.match(app.records().message, /calculator is locked/);
for (let k = 0; k < 5; k++) app.update(1, "pay max");
assert.match(app.records().message, /^WIN!.*grade [SABCDEF]/);
assert.ok(app.records().lines.some((line) => line.includes("Grade ")));
app.update(1, "undo");
assert.equal(app.records().ok, false);
app.update(1, "next");
assert.match(app.records().message, /Level 2/);
app.update(1, "hint");
app.update(1, "hint");
app.update(1, "hint");
assert.equal(app.records().ok, false);
assert.match(app.records().message, /No hints left/);
app.update(1, "reset");
app.update(1, "challenge");
for (let k = 0; k < 6; k++) {
	app.update(1, "pay 100");
	if (app.records().message.startsWith("LOSE:")) break;
}
assert.match(app.records().message, /^LOSE:.*Grade F/);
assert.ok(app.records().lines.some((line) => line.includes("Grade F")));
console.log(
	`loan-debt-amortizer web: ${checked} random loans and debt sets passed`,
);
