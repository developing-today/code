// Run with Node after web/build.sh. The reference below spells chords and
// scales and picks shapes independently of core/App.roc; a second check
// works out the pitch of every string to prove each shape plays the chord.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
// A snapshot ends with the panel status line; the body is the app state.
const snapshotBody = (text) => text.split("\n#status ")[0];
const file = new URL("./web/chord-scale-finder-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const LETTERS = ["C", "D", "E", "F", "G", "A", "B"];
const LETTER_PC = [0, 2, 4, 5, 7, 9, 11];
// Quality key, display suffix, long name, chord tones as [degree, semitones].
const QUALITIES = [
  ["major", "", "major triad", [[1, 0], [3, 4], [5, 7]]],
  ["minor", "m", "minor triad", [[1, 0], [3, 3], [5, 7]]],
  ["dim", "dim", "diminished triad", [[1, 0], [3, 3], [5, 6]]],
  ["aug", "aug", "augmented triad", [[1, 0], [3, 4], [5, 8]]],
  ["sus2", "sus2", "suspended second", [[1, 0], [2, 2], [5, 7]]],
  ["sus4", "sus4", "suspended fourth", [[1, 0], [4, 5], [5, 7]]],
  ["7", "7", "dominant seventh", [[1, 0], [3, 4], [5, 7], [7, 10]]],
  ["maj7", "maj7", "major seventh", [[1, 0], [3, 4], [5, 7], [7, 11]]],
  ["m7", "m7", "minor seventh", [[1, 0], [3, 3], [5, 7], [7, 10]]],
  ["m7b5", "m7b5", "half-diminished seventh", [[1, 0], [3, 3], [5, 6], [7, 10]]],
  ["dim7", "dim7", "diminished seventh", [[1, 0], [3, 3], [5, 6], [7, 9]]],
  ["6", "6", "major sixth", [[1, 0], [3, 4], [5, 7], [6, 9]]],
  ["m6", "m6", "minor sixth", [[1, 0], [3, 3], [5, 7], [6, 9]]],
  ["9", "9", "dominant ninth", [[1, 0], [3, 4], [5, 7], [7, 10], [9, 14]]],
  ["add9", "add9", "added ninth", [[1, 0], [3, 4], [5, 7], [9, 14]]],
  ["5", "5", "power chord", [[1, 0], [5, 7]]],
];
const ALIASES = { "": "major", maj: "major", M: "major", major: "major", m: "minor", min: "minor", minor: "minor", "-": "minor",
  dim: "dim", o: "dim", aug: "aug", "+": "aug", sus2: "sus2", sus4: "sus4", sus: "sus4", 7: "7", dom7: "7",
  maj7: "maj7", M7: "maj7", m7: "m7", min7: "m7", "-7": "m7", m7b5: "m7b5", "m7-5": "m7b5", dim7: "dim7", o7: "dim7",
  6: "6", m6: "m6", 9: "9", add9: "add9", 5: "5" };
// Scale key, name, notes as [degree, semitones, label].
const SCALES = [
  ["major", "major", [[1, 0], [2, 2], [3, 4], [4, 5], [5, 7], [6, 9], [7, 11]], 1],
  ["minor", "natural minor", [[1, 0], [2, 2], [3, 3], [4, 5], [5, 7], [6, 8], [7, 10]], 6],
  ["dorian", "Dorian", [[1, 0], [2, 2], [3, 3], [4, 5], [5, 7], [6, 9], [7, 10]], 2],
  ["phrygian", "Phrygian", [[1, 0], [2, 1], [3, 3], [4, 5], [5, 7], [6, 8], [7, 10]], 3],
  ["lydian", "Lydian", [[1, 0], [2, 2], [3, 4], [4, 6], [5, 7], [6, 9], [7, 11]], 4],
  ["mixolydian", "Mixolydian", [[1, 0], [2, 2], [3, 4], [4, 5], [5, 7], [6, 9], [7, 10]], 5],
  ["locrian", "Locrian", [[1, 0], [2, 1], [3, 3], [4, 5], [5, 6], [6, 8], [7, 10]], 7],
  ["harmonic-minor", "harmonic minor", [[1, 0], [2, 2], [3, 3], [4, 5], [5, 7], [6, 8], [7, 11]], 0],
  ["melodic-minor", "melodic minor", [[1, 0], [2, 2], [3, 3], [4, 5], [5, 7], [6, 9], [7, 11]], 0],
  ["major-pentatonic", "major pentatonic", [[1, 0], [2, 2], [3, 4], [5, 7], [6, 9]], 0],
  ["minor-pentatonic", "minor pentatonic", [[1, 0], [3, 3], [4, 5], [5, 7], [7, 10]], 0],
  ["blues", "blues", [[1, 0], [3, 3], [4, 5], [5, 6], [5, 7], [7, 10]], 0],
];
const SCALE_ALIASES = { major: "major", ionian: "major", minor: "minor", aeolian: "minor", "natural-minor": "minor",
  dorian: "dorian", phrygian: "phrygian", lydian: "lydian", mixolydian: "mixolydian", locrian: "locrian",
  "harmonic-minor": "harmonic-minor", "melodic-minor": "melodic-minor", pentatonic: "major-pentatonic",
  "major-pentatonic": "major-pentatonic", "minor-pentatonic": "minor-pentatonic", blues: "blues" };
// A root: letter index and accidental (-1, 0, 1).
function parseRoot(text) {
  const c = text[0]; if (!c) return null;
  const letter = LETTERS.indexOf(c.toUpperCase()); if (letter < 0) return null;
  const rest = text.slice(1);
  if (rest.startsWith("#")) return { letter, acc: 1, rest: rest.slice(1) };
  if (rest.startsWith("b")) return { letter, acc: -1, rest: rest.slice(1) };
  return { letter, acc: 0, rest };
}
const mod = (a, n) => ((a % n) + n) % n;
const accText = a => (a < 0 ? "b".repeat(-a) : "#".repeat(a));
const rootName = r => LETTERS[r.letter] + accText(r.acc);
const rootPc = r => mod(LETTER_PC[r.letter] + r.acc, 12);
function spell(r, degree, semis) {
  const letter = (r.letter + degree - 1) % 7;
  const acc = mod(rootPc(r) + semis - LETTER_PC[letter] + 6, 12) - 6;
  return { letter, acc };
}
const name = n => LETTERS[n.letter] + accText(n.acc);
const DEGREE_LABEL = (degree, semis) => {
  const natural = { 1: 0, 2: 2, 3: 4, 4: 5, 5: 7, 6: 9, 7: 11, 9: 14 }[degree];
  return accText(semis - natural) + degree;
};
// Guitar strings low to high and their pitch classes.
const OPEN = [4, 9, 2, 7, 11, 4];
// Open shapes: chord display name to frets (-1 muted).
const OPEN_SHAPES = {
  C: [-1, 3, 2, 0, 1, 0], Cmaj7: [-1, 3, 2, 0, 0, 0], C7: [-1, 3, 2, 3, 1, 0], Cadd9: [-1, 3, 2, 0, 3, 0],
  D: [-1, -1, 0, 2, 3, 2], Dm: [-1, -1, 0, 2, 3, 1], D7: [-1, -1, 0, 2, 1, 2], Dm7: [-1, -1, 0, 2, 1, 1],
  Dmaj7: [-1, -1, 0, 2, 2, 2], Dsus2: [-1, -1, 0, 2, 3, 0], Dsus4: [-1, -1, 0, 2, 3, 3],
  G: [3, 2, 0, 0, 0, 3], G7: [3, 2, 0, 0, 0, 1], G6: [3, 2, 0, 0, 0, 0], Fmaj7: [-1, -1, 3, 2, 1, 0], B7: [-1, 2, 1, 2, 0, 2],
};
// Movable shapes: quality, root string (0 low E, 1 A), name, frets relative to the root fret.
const X = null;
const MOVABLE = [
  ["major", 0, "E", [0, 2, 2, 1, 0, 0]], ["major", 1, "A", [X, 0, 2, 2, 2, 0]],
  ["minor", 0, "E", [0, 2, 2, 0, 0, 0]], ["minor", 1, "A", [X, 0, 2, 2, 1, 0]],
  ["7", 0, "E", [0, 2, 0, 1, 0, 0]], ["7", 1, "A", [X, 0, 2, 0, 2, 0]],
  ["maj7", 0, "E", [0, 2, 1, 1, 0, 0]], ["maj7", 1, "A", [X, 0, 2, 1, 2, 0]],
  ["m7", 0, "E", [0, 2, 0, 0, 0, 0]], ["m7", 1, "A", [X, 0, 2, 0, 1, 0]],
  ["dim", 1, "A", [X, 0, 1, 2, 1, X]], ["aug", 1, "A", [X, 0, -1, -2, -2, X]],
  ["sus2", 1, "A", [X, 0, 2, 2, 0, 0]], ["sus4", 0, "E", [0, 2, 2, 2, 0, 0]], ["sus4", 1, "A", [X, 0, 2, 2, 3, 0]],
  ["m7b5", 1, "A", [X, 0, 1, 0, 1, X]], ["dim7", 1, "A", [X, 0, 1, -1, 1, X]],
  ["6", 1, "A", [X, 0, 2, 2, 2, 2]], ["m6", 1, "A", [X, 0, 2, 2, 1, 2]],
  ["9", 1, "A", [X, 0, -1, 0, 0, 0]], ["add9", 0, "E", [0, 2, 4, 1, 0, X]],
  ["5", 0, "E", [0, 2, 2, X, X, X]], ["5", 1, "A", [X, 0, 2, 2, X, X]],
];
function fingering(root, q) {
  const disp = rootName(root) + q[1];
  if (OPEN_SHAPES[disp]) return { frets: OPEN_SHAPES[disp], where: "open position" };
  let best = null;
  for (const [key, string, label, rel] of MOVABLE) {
    if (key !== q[0]) continue;
    let r = mod(rootPc(root) - OPEN[string], 12);
    const low = Math.min(...rel.filter(f => f !== X));
    if (r + low < 0) r += 12;
    const frets = rel.map(f => (f === X ? -1 : r + f));
    const top = Math.max(...frets);
    if (!best || top < best.top) best = { frets, top, where: r === 0 ? "open position" : `${label}-shape at fret ${r}` };
  }
  return best;
}
const fretText = frets => frets.map(f => (f < 0 ? "x" : `${f}`)).join(" ");
function diagram(frets) {
  const played = frets.filter(f => f > 0);
  const hi = Math.max(0, ...played), lo = played.length ? Math.min(...played) : 1;
  const base = hi <= 4 ? 1 : lo;
  const rows = Math.max(4, hi - base + 1);
  const marks = ("   " + frets.map(f => (f < 0 ? "x" : f === 0 ? "o" : " ")).join(" ")).replace(/ +$/, "");
  const lines = marks === "" ? ["   E A D G B e"] : ["   E A D G B e", marks];
  for (let k = 0; k < rows; k++) {
    const fret = base + k;
    lines.push(`${String(fret).padStart(2)} ` + frets.map(f => (f === fret ? "#" : "|")).join(" "));
  }
  return lines;
}
const HELP = "Try chord C, chord F#m7, chord Bb maj7, scale A minor or scale D dorian. Or play the arcade challenge: challenge starts a seeded 9-round quiz. GOAL: reach the tier goal (1200 points on the standard tier) in 9 rounds. DANGER: a wrong answer costs one of 3 lives and hint costs 25 points.";
function parseChord(words) {
  const joined = words.slice(1).join("");
  const r = parseRoot(joined); if (!r) return null;
  const key = Object.hasOwn(ALIASES, r.rest) ? ALIASES[r.rest] : null;
  if (!key) return null;
  return { root: r, q: QUALITIES.find(q => q[0] === key) };
}
function chordLines(root, q) {
  const notes = q[3].map(([d, s]) => name(spell(root, d, s)));
  const f = fingering(root, q);
  return [
    `${rootName(root)}${q[1]}: ${rootName(root)} ${q[2]}, ${notes.join(" ")}`,
    `Intervals: ${q[3].map(([d, s]) => DEGREE_LABEL(d, s)).join(" ")} (semitones ${q[3].map(([, s]) => s).join(" ")})`,
    `Fingering: ${fretText(f.frets)}, ${f.where}`,
    ...diagram(f.frets),
  ];
}
function parseScale(words) {
  const r = parseRoot(words[1] ?? ""); if (!r || r.rest !== "") return null;
  const mode = words.length > 2 ? words.slice(2).join("-").toLowerCase() : "major";
  if (!Object.hasOwn(SCALE_ALIASES, mode)) return null;
  return { root: r, s: SCALES.find(s => s[0] === SCALE_ALIASES[mode]) };
}
const stepName = n => (n === 1 ? "H" : n === 2 ? "W" : "WH");
function scaleLines(root, s) {
  const notes = s[2].map(([d, x]) => spell(root, d, x));
  const semis = s[2].map(([, x]) => x);
  const steps = semis.map((x, i) => (i + 1 < semis.length ? semis[i + 1] : 12) - x);
  const lines = [
    `${rootName(root)} ${s[1]}: ${notes.map(name).join(" ")}`,
    `Steps: ${steps.map(stepName).join(" ")} (semitones ${steps.join(" ")})`,
    `Degrees: ${s[2].map(([d, x]) => DEGREE_LABEL(d, x)).join(" ")}`,
  ];
  const k = s[3];
  if (k === 1) lines.push(`Relative minor: ${name(notes[5])} natural minor`);
  else if (k === 6) lines.push(`Relative major: ${name(notes[2])} major`);
  else if (k > 1) lines.push(`Parent major: ${name(notes[8 - k])} major`);
  return lines;
}

const roots = [];
for (let letter = 0; letter < 7; letter++) for (const acc of [-1, 0, 1]) roots.push({ letter, acc });
const stripButtons = lines => lines.filter(line => !line.startsWith("Buttons: "));
const run = line => {
  app.update(1, "reset");
  app.update(1, line);
  const rec = app.records();
  return { ...rec, lines: stripButtons(rec.lines) };
};
const roundTrip = lines => {
  const snap = app.snapshot();
  app.update(1, "reset");
  app.restore(snap);
  assert.deepEqual(stripButtons(app.records().lines), lines, snap);
};
let checks = 0;
assert.deepEqual(run("example").lines.slice(0, 3), ["C: C major triad, C E G", "Intervals: 1 3 5 (semitones 0 4 7)", "Fingering: x 3 2 0 1 0, open position"]);
assert.equal(run("scale A minor").lines[0], "A natural minor: A B C D E F G");
// Every quality's other spellings, from each root.
const spellings = Object.entries(ALIASES);
for (const root of roots) {
  for (const q of QUALITIES) {
    const want = chordLines(root, q);
    const forms = spellings.filter(([, key]) => key === q[0]).map(([alias]) => alias);
    for (const [i, alias] of forms.entries()) {
      const line = i % 2 ? `chord ${rootName(root)} ${alias}` : `chord ${rootName(root).toLowerCase()}${alias}`;
      const { ok, lines } = run(line);
      assert.equal(ok, true, line);
      assert.deepEqual(lines, want, line);
      checks++;
    }
    assert.equal(snapshotBody(app.snapshot()), `chord ${rootName(root)}${q[1]}`);
    roundTrip(want);
    const { frets } = fingering(root, q);
    const sounding = frets.flatMap((f, s) => (f < 0 ? [] : [mod(OPEN[s] + f, 12)]));
    const tones = q[3].map(([, s]) => mod(rootPc(root) + s, 12));
    // A chord of four or more notes may leave out its perfect fifth.
    const needed = q[3].length > 3 ? q[3].filter(([d, s]) => !(d === 5 && s === 7)).map(([, s]) => mod(rootPc(root) + s, 12)) : tones;
    assert.equal(sounding[0], rootPc(root), `${rootName(root)}${q[1]} bass`);
    assert.ok(sounding.every(p => tones.includes(p)), `${rootName(root)}${q[1]} extra notes`);
    assert.ok(needed.every(p => sounding.includes(p)), `${rootName(root)}${q[1]} missing notes`);
    assert.ok(Math.max(...frets) <= 15, `${rootName(root)}${q[1]} reach`);
    checks++;
  }
  for (const s of SCALES) {
    const want = scaleLines(root, s);
    for (const mode of Object.keys(SCALE_ALIASES).filter(m => SCALE_ALIASES[m] === s[0])) {
      const line = `scale ${rootName(root)} ${mode.toUpperCase().split("-").join(" ")}`;
      const { ok, lines } = run(line);
      assert.equal(ok, true, line);
      assert.deepEqual(lines, want, line);
      checks++;
    }
    assert.equal(snapshotBody(app.snapshot()), `scale ${rootName(root)} ${s[0]}`);
    roundTrip(want);
    const notes = s[2].map(([d, x]) => spell(root, d, x));
    assert.equal(new Set(notes.map(n => LETTERS[n.letter])).size, s[0] === "blues" ? 5 : notes.length);
    checks++;
  }
}
assert.deepEqual(run("scale C").lines, scaleLines({ letter: 0, acc: 0 }, SCALES[0]));
// Mistakes keep the last answer and say so.
app.update(1, "chord G");
const kept = stripButtons(app.records().lines);
for (const bad of ["chord H", "chord Cmaj9", "chord", "chord #", "scale Am", "scale C bebop", "scale", "notes C", "chord C\nchord D", "x".repeat(201)]) {
  app.update(1, bad);
  const { ok, lines } = app.records();
  assert.equal(ok, false, bad);
  assert.deepEqual(stripButtons(lines), kept, bad);
  checks++;
}
for (const bad of ["", "help", "chord Q", "scale"]) {
  app.update(1, "chord G");
  app.restore(bad);
  assert.deepEqual(stripButtons(app.records().lines), [], bad);
  checks++;
}
console.log(`Chord & Scale Finder web WASM matched the reference after ${checks} checks`);
