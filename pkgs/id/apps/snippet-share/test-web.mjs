// Run with Node after web/build.sh. The reference below is a separate
// JavaScript snippet vault whose hashes come from node:crypto, so the Roc SHA-256,
// leases, line diff, log and snapshots are all checked against it.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";
const file = new URL("./web/snippet-share-web.wasm", import.meta.url);
const app = await WebWasmApp.instantiate(await readFile(file));
const { createHash } = await import("node:crypto");
const HELP = "Add text with line <text>, then paste to store it under its SHA-256 hash. Try example. Or challenge for the arcade game.";
const MORE = "Commands: line <text>, draft, clear, paste [lang <name>] [ttl <minutes>], get <hash>, raw <hash>, diff <hash> <hash>, list, wait <minutes>. Arcade: challenge, guess <number>, hint, next, restart, quit.";
const LIVE_MAX = 20, DRAFT_MAX = 50, TTL_MAX = 10080, WAIT_MAX = 1000000;
const VIEW = new Set(["get", "raw", "diff", "list", "draft"]);
const sha = lines => createHash("sha256").update(lines.join("\n"), "utf8").digest("hex");
const bytes = lines => Buffer.byteLength(lines.join("\n"), "utf8");
const short = h => h.slice(0, 12);
function init() {
  return { clock: 0, draft: [], snippets: [], mode: "none", a: "", b: "", log: [], message: HELP, ok: true };
}
const live = (m, s) => s.ttl === 0 || m.clock < s.at + s.ttl;
const plural = (n, w) => `${n} ${w}${n === 1 ? "" : "s"}`;
const lease = s => (s.ttl === 0 ? "no lease" : `lease ends at minute ${s.at + s.ttl}`);
const gone = s => `Snippet ${short(s.hash)} is gone: its lease ended at minute ${s.at + s.ttl}.`;
const numbered = lines => lines.map((t, i) => (t === "" ? `${String(i + 1).padStart(3)} |` : `${String(i + 1).padStart(3)} | ${t}`));
function diffLines(a, b) {
  const n = a.length, k = b.length;
  const t = Array.from({ length: n + 1 }, () => new Array(k + 1).fill(0));
  for (let i = n - 1; i >= 0; i--) for (let j = k - 1; j >= 0; j--) t[i][j] = a[i] === b[j] ? t[i + 1][j + 1] + 1 : Math.max(t[i + 1][j], t[i][j + 1]);
  const out = [];
  let i = 0, j = 0;
  while (i < n || j < k) {
    if (i < n && j < k && a[i] === b[j]) { out.push(`  ${a[i]}`); i++; j++; }
    else if (j >= k || (i < n && t[i + 1][j] >= t[i][j + 1])) { out.push(`- ${a[i]}`); i++; }
    else { out.push(`+ ${b[j]}`); j++; }
  }
  return out;
}
const find = (m, h) => m.snippets.find(s => s.hash === h);
function lines(m) {
  if (m.mode === "draft") return [`Draft, ${plural(m.draft.length, "line")}, ${plural(bytes(m.draft), "byte")}`, ...numbered(m.draft)];
  if (m.mode === "list") {
    const l = m.snippets.filter(s => live(m, s));
    return l.length ? l.map(s => `${short(s.hash)}  ${s.lang}  ${plural(s.lines.length, "line")}  ${lease(s)}`) : ["No live snippets."];
  }
  if (m.mode === "get" || m.mode === "raw") {
    const s = find(m, m.a);
    if (!live(m, s)) return [gone(s)];
    if (m.mode === "raw") return [...s.lines];
    return [`sha256 ${s.hash}`, `${s.lang}, ${plural(s.lines.length, "line")}, ${plural(bytes(s.lines), "byte")}, stored at minute ${s.at}, ${lease(s)}`, ...numbered(s.lines)];
  }
  if (m.mode === "diff") {
    const s = find(m, m.a), r = find(m, m.b);
    if (!live(m, s)) return [gone(s)];
    if (!live(m, r)) return [gone(r)];
    return [`--- ${short(s.hash)}`, `+++ ${short(r.hash)}`, ...diffLines(s.lines, r.lines)];
  }
  return [];
}
const refuse = (m, message) => ({ ...m, ok: false, message });
const isHex = w => /^[0-9a-f]+$/.test(w);
function resolve(m, word) {
  const p = word.toLowerCase();
  if (p.length < 4 || p.length > 64 || !isHex(p)) return { err: "Give at least 4 hex digits of a snippet's hash." };
  const hits = m.snippets.filter(s => s.hash.startsWith(p));
  if (hits.length === 0) return { err: `No snippet's hash starts with ${p}.` };
  if (hits.length > 1) return { err: `${hits.length} snippets' hashes start with ${p}; give more digits.` };
  if (!live(m, hits[0])) return { err: gone(hits[0]) };
  return { s: hits[0] };
}
function logged(m, entry) {
  const word = entry.split(" ")[0];
  const last = m.log[m.log.length - 1];
  const lastWord = last ? last.split(" ")[0] : "";
  if (word === "wait" && lastWord === "wait") return [...m.log.slice(0, -1), `wait ${Number(last.slice(5)) + Number(entry.slice(5))}`];
  if (VIEW.has(word) && VIEW.has(lastWord)) return [...m.log.slice(0, -1), entry];
  return [...m.log, entry];
}
const num = w => (/^[0-9]{1,7}$/.test(w) ? Number(w) : -1);
// `raw` is the whole line, `words` its whitespace-separated words.
function update(m, raw) {
  if (Buffer.byteLength(raw, "utf8") > 200) return refuse(m, "Use at most 200 UTF-8 bytes. Enter help for an example.");
  let line = raw.endsWith("\r\n") ? raw.slice(0, -2) : raw.endsWith("\n") ? raw.slice(0, -1) : raw;
  if (/[\r\n]/.test(line)) return refuse(m, "Enter one command at a time.");
  const words = line.trim().split(/[ \t]+/).filter(Boolean);
  const t = line.trim();
  if (t === "reset") return init();
  if (t === "example") return example();
  if (words.length === 1 && (words[0] === "help" || words[0] === "?")) return { ...m, ok: true, message: `${MORE} ${HELP}` };
  const cmd = (words[0] ?? "").toLowerCase();
  const n = words.length;
  if (cmd === "line") {
    const body = line.replace(/^[ \t]+/, "").slice(4);
    const text = body === "" ? "" : body.slice(1);
    if (/[\x00-\x08\x0a-\x1f\x7f]/.test(text)) return refuse(m, "Snippets hold printable text and tabs only.");
    if (m.draft.length >= DRAFT_MAX) return refuse(m, `A snippet holds at most ${DRAFT_MAX} lines. Enter paste to store this one.`);
    const draft = [...m.draft, text];
    return { ...m, draft, mode: "draft", log: logged(m, `line ${text}`), ok: true, message: "Enter more lines, or paste to store the draft." };
  }
  if (cmd === "draft" && n === 1) return { ...m, mode: "draft", log: logged(m, "draft"), ok: true, message: "Enter more lines, or paste to store the draft." };
  if (cmd === "clear" && n === 1) {
    if (m.draft.length === 0) return refuse(m, "The draft is already empty.");
    return { ...m, draft: [], mode: "draft", log: logged(m, "clear"), ok: true, message: "Cleared the draft." };
  }
  if (cmd === "paste") {
    let lang = "text", ttl = 0, seenLang = false, seenTtl = false;
    if (n % 2 === 0) return refuse(m, "Use paste, paste lang rust, paste ttl 60 or both.");
    for (let i = 1; i < n; i += 2) {
      const key = words[i].toLowerCase(), val = words[i + 1];
      if (key === "lang" && !seenLang) {
        const l = val.toLowerCase();
        if (!/^[a-z0-9+#.-]{1,16}$/.test(l)) return refuse(m, "A language name is 1 to 16 letters, digits or + # . -");
        lang = l; seenLang = true;
      } else if (key === "ttl" && !seenTtl) {
        const v = num(val);
        if (v < 1 || v > TTL_MAX) return refuse(m, `A lease runs 1 to ${TTL_MAX} minutes.`);
        ttl = v; seenTtl = true;
      } else return refuse(m, "Use paste, paste lang rust, paste ttl 60 or both.");
    }
    if (m.draft.length === 0) return refuse(m, "Nothing to paste. Add text with line <text> first.");
    const hash = sha(m.draft);
    const old = find(m, hash);
    const entry = `paste${seenLang ? ` lang ${lang}` : ""}${seenTtl ? ` ttl ${ttl}` : ""}`;
    if (old && live(m, old)) return { ...m, draft: [], mode: "get", a: hash, log: logged(m, entry), ok: true, message: `Already stored as ${short(hash)}; the same text always gets the same hash.` };
    const count = m.snippets.filter(s => live(m, s)).length;
    if (count >= LIVE_MAX) return refuse(m, `The snippet vault holds ${LIVE_MAX} live snippets. Wait for a lease to end, or reset.`);
    const s = { hash, lines: m.draft, lang, at: m.clock, ttl };
    const snippets = [...m.snippets.filter(x => x.hash !== hash), s];
    const message = old ? `Stored ${short(hash)} again with a new lease.` : `Stored ${short(hash)}. Fetch it with get ${short(hash)} or raw ${short(hash)}.`;
    return { ...m, draft: [], snippets, mode: "get", a: hash, log: logged(m, entry), ok: true, message };
  }
  if ((cmd === "get" || cmd === "raw") && n === 2) {
    const r = resolve(m, words[1]);
    if (r.err) return refuse(m, r.err);
    const message = cmd === "get" ? "Enter raw with the hash for the exact text." : "The exact stored text, byte for byte.";
    return { ...m, mode: cmd, a: r.s.hash, log: logged(m, `${cmd} ${words[1].toLowerCase()}`), ok: true, message };
  }
  if (cmd === "diff" && n === 3) {
    const r = resolve(m, words[1]);
    if (r.err) return refuse(m, r.err);
    const q = resolve(m, words[2]);
    if (q.err) return refuse(m, q.err);
    const d = diffLines(r.s.lines, q.s.lines);
    const message = d.every(x => x.startsWith("  ")) ? "No differences." : "Lines starting - are only in the first snippet, + only in the second.";
    return { ...m, mode: "diff", a: r.s.hash, b: q.s.hash, log: logged(m, `diff ${words[1].toLowerCase()} ${words[2].toLowerCase()}`), ok: true, message };
  }
  if (cmd === "list" && n === 1) {
    const l = m.snippets.filter(s => live(m, s)).length;
    return { ...m, mode: "list", log: logged(m, "list"), ok: true, message: `Minute ${m.clock}: ${plural(l, "live snippet")}.` };
  }
  if (cmd === "wait" && n === 2) {
    const v = num(words[1]);
    if (v < 1 || v > WAIT_MAX) return refuse(m, `Wait 1 to ${WAIT_MAX} minutes.`);
    const next = { ...m, clock: m.clock + v, log: logged(m, `wait ${v}`), ok: true };
    const l = next.snippets.filter(s => live(next, s)).length;
    return { ...next, message: `Minute ${next.clock}: ${plural(l, "live snippet")}, ${plural(next.snippets.length - l, "gone")}.`.replace(/1 gone|(\d+) gones/, x => x.replace("gones", "gone")) };
  }
  return refuse(m, `ERROR: ${MORE}`);
}
const EXAMPLE = ["line fn main() {", 'line     println!("hello");', "line }", "paste lang rust ttl 60"];
function example() { return EXAMPLE.reduce(update, init()); }
const snapshot = m => m.log.join("\n");
const KNOWN = new Set(["line", "paste", "get", "raw", "diff", "list", "wait", "clear", "draft"]);
// The app keeps its status line after the body, as Panel.with_status writes it.
function restore(text) {
  const [body, status, ...rest] = text.split("\n#status ");
  const m = restoreBody(body);
  if (status === undefined || rest.length > 0 || !/^[01] /.test(status)) return m;
  const message = status
    .slice(2)
    .split("\\\\")
    .map((piece) => piece.split("\\n").join("\n"))
    .join("\\");
  return snapshot(m) === body ? { ...m, message, ok: status[0] === "1" } : m;
}
function restoreBody(text) {
  if (text === "") return init();
  let m = init();
  for (const l of text.split("\n")) {
    if (!KNOWN.has(l.split(/[ \t]/)[0])) return init();
    m = update(m, l);
    if (!m.ok) return init();
  }
  return m;
}

// The paste desk's own lines, without the arcade's intro and button rows.
const deskLines = () =>
  app.records().lines.filter(
    (line) => !line.startsWith("Arcade challenge:") && !line.startsWith("Buttons:"),
  );
let checks = 0;
let ref = init();
const same = (cmd, where) => {
  const got = app.records();
  assert.equal(got.ok, ref.ok, `${where}: ${JSON.stringify(cmd)} ok`);
  assert.equal(got.message, ref.message, `${where}: ${JSON.stringify(cmd)} message`);
  // The reference model covers the paste desk; the arcade's intro and
  // button rows that sit beside it outside a challenge are the app's own.
  assert.deepEqual(deskLines(), lines(ref), `${where}: ${JSON.stringify(cmd)} lines`);
  checks++;
};
const send = (cmd, where) => {
  app.update(1, cmd);
  ref = update(ref, cmd);
  same(cmd, where);
};
// The worked example, then the fixture fetched raw and after its lease.
send("example", "fixture");
assert.equal(lines(ref)[0], "sha256 7144754e4118d67021af3214bbec474422a99bc10f5e531c21f712e9aa49c4ed");
send("raw 7144754e", "fixture");
assert.deepEqual(app.records().lines, ["fn main() {", '    println!("hello");', "}"]);
send("wait 60", "fixture");
send("raw 7144754e", "fixture");
assert.equal(app.records().message, "Snippet 7144754e4118 is gone: its lease ended at minute 60.");
// Random sessions: text with spaces, tabs, symbols and non-ASCII letters.
let seed = 2026;
const rand = n => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return Math.floor(seed / 65536) % n;
};
const pick = xs => xs[rand(xs.length)];
const pieces = ["a", "b", "x", "fn", "  ", "\t", "{", "}", "é", "✓", "λ", "0", "#", "\"", "\\", " "];
const word = () => Array.from({ length: rand(6) }, () => pick(pieces)).join("");
const prefix = () => {
  if (ref.snippets.length === 0 || rand(5) === 0) return pick(["beef", "0000", "zz", "abc", ""]);
  const h = pick(ref.snippets).hash;
  return (rand(2) ? h : h.toUpperCase()).slice(0, pick([3, 4, 6, 12, 64]));
};
for (let round = 0; round < 6; round++) {
  send("reset", `round ${round}`);
  for (let step = 0; step < 220; step++) {
    const r = rand(20);
    const cmd =
      r < 7 ? `${pick(["line", "LINE", "  line", "line\t"])}${rand(4) ? " " : ""}${word()}${rand(3) ? "" : " " + word()}`
      : r < 10 ? ["paste", `paste lang ${pick(["rust", "Go", "c++", "a/b", "md"])}`, `paste ttl ${pick([0, 1, 5, 60, 10080, 10081])}`, `paste ttl ${pick([3, 30])} lang js`, "paste ttl", "paste x y"][rand(6)]
      : r < 12 ? `${pick(["get", "raw", "RAW"])} ${prefix()}`
      : r === 12 ? `diff ${prefix()} ${prefix()}`
      : r === 13 ? pick(["list", "draft", "clear", "help"])
      : r === 14 ? `wait ${pick([1, 2, 10, 30, 0, 1000001])}`
      : r === 15 ? pick(["", "bogus", "line \u0007", "line a\nline b", "x".repeat(201), `line ${"é".repeat(97)}`])
      : `line ${word()}`;
    send(cmd, `round ${round} step ${step}`);
    if (step % 25 === 24) {
      const saved = app.snapshot();
      assert.equal(saved.split("\n#status ")[0], snapshot(ref), `round ${round} step ${step} snapshot`);
      app.update(1, "reset");
      app.restore(saved);
      ref = restore(saved);
      same("restore", `round ${round} step ${step}`);
    }
  }
}
// Byte-identical text through raw, and hashes against node:crypto.
send("reset", "bytes");
for (const text of ["  two leading", "", "tab\there", "trailing  ", "naïve ✓ λ"]) send(`line ${text}`, "bytes");
send("paste lang txt", "bytes");
send(`raw ${sha(["  two leading", "", "tab\there", "trailing  ", "naïve ✓ λ"]).slice(0, 8)}`, "bytes");
assert.deepEqual(app.records().lines, ["  two leading", "", "tab\there", "trailing  ", "naïve ✓ λ"]);
// Bad snapshots restore the empty snippet vault.
for (const bad of ["get beef", "help", "line a\nbogus", "paste"]) {
  app.restore(bad);
  assert.deepEqual(deskLines(), [], bad);
  checks++;
}
console.log(`Snippet Share web WASM matched the reference after ${checks} checks`);
