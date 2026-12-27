// #32587. Run only in the trusted checkout. Import pure generators, never
// the simulator or an adapter from an artifact. All input is inert JSON.
// The caller owns branch, PR and issue operations.
import { createHash, randomUUID } from "node:crypto";
import { closeSync, constants, fstatSync, lstatSync, openSync, readFileSync, readdirSync,
  realpathSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";
import { classes, generate } from "./generate.mjs";
import { measuredCase } from "./signed-cases.mjs";
import { integratedClasses, generateIntegrated } from "./integrated-cases.mjs";

const corpus = fileURLToPath(new URL("corpus.jsonl", import.meta.url));
const check = value => { if (!value) throw Error("invalid payment failure data"); };
const sha = value => typeof value === "string" && /^[0-9a-f]{40}$/.test(value);
const positive = value => Number.isSafeInteger(value) && value > 0;
const natural = value => Number.isSafeInteger(value) && value >= 0;
const decimal = value => typeof value === "string" && /^-?(?:0|[1-9][0-9]{0,38})$/.test(value);
const object = value => value && Object.getPrototypeOf(value) === Object.prototype;
const fields = (value, required, optional = []) => object(value) && required.every(k => Object.hasOwn(value, k)) &&
  Object.keys(value).every(k => required.includes(k) || optional.includes(k));
const list = (value, predicate) => Array.isArray(value) && value.length <= 256 && value.every(predicate);
const table = (value, allowed, predicate) => object(value) &&
  Object.entries(value).every(([key, item]) => allowed.has(key) && predicate(item));

function canonical(value) {
  if (Array.isArray(value)) return value.map(canonical);
  if (!object(value)) return value;
  return Object.fromEntries(Object.keys(value).sort().map(k => [k, canonical(value[k])]));
}

// Order in arrays matters (including stage and arrival order). Alias key
// insertion order, seed, source commit and triage do not change a case.
export function identity({ version, backend, kind, input, expected, observed }) {
  return JSON.stringify(canonical([version, backend, kind, input, expected, observed]));
}

// The occurrence ID survives fix links and status changes. The same
// failure after a fix on another commit has its own history and links.
export function failureId(row) {
  check(sha(row.commit));
  return createHash("sha256").update("payment-failure/v1\n" + row.commit + "\n" + identity(row)).digest("hex");
}

const outcome = value => typeof value === "string" &&
  /^(?:intent|deny-combine|delegation|held|executor|exhausted|no-resume-point|receipt|settled|(?:condition|leg|stopped|already-frozen|frozen|bad-freeze-link|bad-reversal)@[0-9]{1,3})$/.test(value);
const exception = value => (fields(value, ["missing"]) && value.missing === true) ||
  (fields(value, ["threw"]) && ["Error", "TypeError", "RangeError", "ReferenceError", "SyntaxError", "LedgerError"]
    .includes(value.threw));

function modelOutput(value, input, events) {
  check(fields(input, ["balances", "orders", "events"], ["registry"]) && object(input.orders) &&
    object(input.balances) && Object.values(input.balances).every(decimal));
  const wallets = new Set(Object.keys(input.balances));
  const orders = new Set(Object.keys(input.orders));
  const receipts = new Set();
  check(input.events.every(e => orders.has(e.order) && typeof e.intent === "boolean"));
  for (const order of Object.values(input.orders)) {
    check(Array.isArray(order.executors) && order.executors.length && Array.isArray(order.stages) && order.stages.length);
    for (const stage of order.stages) {
      check(Array.isArray(stage.legs) && stage.legs.length && stage.legs.every(leg =>
        wallets.has(leg.unit + ":" + leg.from) && (leg.kind === "freeze" ||
          (decimal(leg.amount) && wallets.has(leg.unit + ":" + leg.to)))));
      if (stage.record) receipts.add(stage.legs[0].unit + ":" + stage.record);
    }
  }
  check(fields(value, ["balances", "counts", "journal"], ["frozen", "reversed", "obligations"]));
  check(table(value.balances, wallets, decimal) &&
    table(value.counts, orders, row => fields(row, ["attempts", "successes", "condition", "leg"]) &&
      Object.values(row).every(natural)));
  check(list(value.journal, row => Array.isArray(row) && row.length === 2 && events.has(row[0]) && outcome(row[1])));
  if (Object.hasOwn(value, "frozen")) check(table(value.frozen, wallets, v => events.has(v)));
  if (Object.hasOwn(value, "reversed")) check(table(value.reversed, receipts, v => events.has(v)));
  if (Object.hasOwn(value, "obligations")) check(list(value.obligations, row =>
    fields(row, ["from", "to", "amount", "reversal_of", "reason"]) && wallets.has(row.from) && wallets.has(row.to) &&
    decimal(row.amount) && receipts.has(row.reversal_of) && row.reason === "unreachable"));
}

// Capture unexpected ledger refusals with the same closed reason vocabulary
// as stage.mjs. Never import the ledger or persist free-form exception text.
const integratedStatus = new Set(["bad-amount", "bad-account", "amount-overflow", "bad-hold-id",
  "bad-instrument", "bad-batch", "bad-freeze", "already-frozen", "bad-revocation", "bad-conversion",
  "bad-destination", "bad-issuance", "bad-source", "bad-fee-policy", "bad-fee", "bad-hold",
  "bad-conditions", "bad-custodian", "bad-mint-reservation", "unknown-hold", "hold-party-mismatch",
  "hold-order-mismatch", "hold-expired", "bad-escrow-fee", "bad-reversal", "unsupported-kind",
  "settled", "insufficient-funds", "overdrawn-hold", "stopped", "condition",
  "receipt", "exhausted", "denied", "delegation", "held", "revoked", "frozen", "bad-freeze-link"]);

const signedStatus = new Set(["accepted", "advanced", "complete", "denied", "early", "failed", "held",
  "issued", "missing", "receipt", "refund", "release", "replay", "reversed", "settled", "rejected", "partial",
  "pending", "reversing", "expired", "cancelled", "stopped", "void", "armed", "approval"]);

function signedOutput(value, input) {
  check(fields(input, ["scenario", "amount", "delta", "at", "reverse"], ["deny"]) &&
    ["resume", "join", "deny", "return", "convert"].includes(input.scenario) &&
    positive(input.at) && decimal(input.amount) && decimal(input.delta) && typeof input.reverse === "boolean" &&
    (input.deny === undefined || typeof input.deny === "boolean"));
  if (exception(value)) return;
  check(fields(value, ["balances", "counters", "journal"]) && list(value.balances, decimal) &&
    list(value.counters, row => Array.isArray(row) && row.length === 4 && row.every(natural)) &&
    list(value.journal, status => signedStatus.has(status)));
}

function integratedOutput(value, input, events) {
  check(["cycle", "resume", "join", "revoke"].includes(input.scenario) && list(input.opening, decimal));
  const signed = Object.hasOwn(input, "signed");
  check(fields(value, ["balances", "held", "phases", "journal", "counts", "frozen", ...(signed ? ["signed"] : [])]));
  if (signed) signedOutput(value.signed, input.signed);
  check(list(value.balances, decimal) && decimal(value.held) && typeof value.frozen === "boolean" &&
    list(value.counts, row => Array.isArray(row) && row.length === 4 && row.every(natural)));
  check(list(value.phases, row => Array.isArray(row) && row.length === 4 && events.has(row[0]) &&
    ["u", "v"].includes(row[1]) && ["A", "B", "C"].includes(row[2]) &&
    (row[3] === null || natural(row[3]))));
  check(list(value.journal, row => Array.isArray(row) && row.length === 2 && events.has(row[0]) &&
    integratedStatus.has(row[1])));
}

const base = ["version", "status", "kind", "seed", "input", "expected"];
function validate(row, candidate = false) {
  check(row.version === 1 && (row.seed === null || (natural(row.seed) && row.seed <= 0xffffffff)));
  const integrated = row.backend === "integrated";
  check((integrated ? integratedClasses : classes).includes(row.kind));
  const { input } = row;
  check(object(input) && Array.isArray(input.events) && input.events.length > 0 &&
    input.events.every(event => natural(event.at) && natural(event.rank)));
  const events = new Set(input.events.map(event => event.id));
  check(events.size === input.events.length && [...events].every(id => typeof id === "string" && /^[a-z0-9-]{1,64}$/.test(id)));
  const result = integrated ? integratedOutput : modelOutput;
  result(row.expected, input, events);
  if (row.status === "fixture") {
    check(!candidate && fields(row, base, ["backend"]) && (row.backend === undefined || integrated));
    return;
  }
  check(fields(row, [...base, "backend", "commit", "observed", "fixes", ...(candidate ? [] : ["id"])]) &&
    ["model", "ledger", "integrated"].includes(row.backend) && sha(row.commit) &&
    Array.isArray(row.fixes) && row.fixes.every(positive) && new Set(row.fixes).size === row.fixes.length &&
    (row.status === "unresolved" || (row.status === "fixed" && row.fixes.length > 0)));
  if (candidate) check(row.status === "unresolved" && !row.fixes.length);
  else check(row.id === failureId(row));
  check(!isDeepStrictEqual(row.expected, row.observed));
  if (!exception(row.observed)) result(row.observed, input, events);
}

function lines(text) {
  check(typeof text === "string" && text.length);
  return text.replace(/\n$/, "").split("\n");
}
function parse(line, candidate) {
  check(line.length > 0 && line.length <= 131072);
  const row = JSON.parse(line, (key, value) => {
    check(!["__proto__", "constructor", "prototype"].includes(key));
    return value;
  });
  // Reject duplicate JSON keys, rounded integers and hidden characters.
  check(JSON.stringify(row) === line);
  validate(row, candidate);
  return row;
}

export function readCorpus(text = readFileSync(corpus, "utf8")) {
  const ids = new Set(), pending = new Set();
  return lines(text).map((line, index) => {
    try {
      const row = parse(line, false);
      if (row.status !== "fixture") {
        check(!ids.has(row.id));
        ids.add(row.id);
        if (row.status === "unresolved") {
          const key = identity(row);
          check(!pending.has(key));
          pending.add(key);
        }
      }
      return row;
    } catch { throw Error("invalid payment corpus row " + (index + 1)); }
  });
}

function read(path, limit = Infinity) {
  check(lstatSync(path).isFile());
  const fd = openSync(path, constants.O_RDONLY | constants.O_NOFOLLOW);
  try {
    const file = fstatSync(fd);
    check(file.isFile() && file.nlink === 1 && file.size <= limit);
    return new TextDecoder("utf-8", { fatal: true }).decode(readFileSync(fd));
  } finally { closeSync(fd); }
}

// Validate the entire proposed corpus before the only replacement. Keep
// all preexisting fixture bytes and observations, even on a second run.
function replace(path, original, next) {
  readCorpus(next);
  check(read(path) === original);
  const tmp = path + "." + randomUUID() + ".tmp";
  try {
    writeFileSync(tmp, next, { flag: "wx", mode: 0o644 });
    renameSync(tmp, path);
  } finally { rmSync(tmp, { force: true }); }
}

function projection({ version, kind, seed, input, expected }) {
  return { version, kind, seed, input, expected };
}

export function promote(directory, commit, { env = process.env, corpusPath = corpus } = {}) {
  check(sha(commit) && env.GITHUB_REPOSITORY === "developing-today/code" &&
    env.GITHUB_REF === "refs/heads/main" && env.RUNNER_TEMP &&
    (!env.PAYMENT_FUZZ_COMMIT || commit === env.PAYMENT_FUZZ_COMMIT) &&
    ((env.GITHUB_EVENT_NAME === "push" && !env.PAYMENT_FUZZ_SIGNIFICANT_WIP &&
      commit === (env.PAYMENT_FUZZ_COMMIT ?? env.GITHUB_SHA)) ||
     (env.GITHUB_EVENT_NAME === "workflow_dispatch" && commit === (env.PAYMENT_FUZZ_SIGNIFICANT_WIP || env.GITHUB_SHA))));
  const dir = resolve(directory);
  check(realpathSync(dir) === dir && dir.startsWith(realpathSync(env.RUNNER_TEMP) + sep) &&
    !resolve(corpusPath).startsWith(dir + sep));
  const original = read(corpusPath), known = readCorpus(original);
  const unresolved = new Set(known.filter(row => row.status === "unresolved").map(identity));
  const seen = new Set(known.map(row => row.id));
  const prior = new Set(known.map(row => JSON.stringify(canonical(projection(row)))));
  const added = [];
  let duplicates = 0, remaining = 256 * 1024 * 1024;
  for (const name of readdirSync(dir).sort()) {
    const file = join(dir, name);
    check(lstatSync(file).isFile());
    if (/^(?:payment-)?report[a-zA-Z0-9._-]*\.json$/.test(name)) continue;
    const match = /^payment-failures-[0-9]+-(model|ledger|integrated)\.jsonl$/.exec(name);
    check(match);
    const content = read(file, remaining);
    remaining -= Buffer.byteLength(content);
    for (const line of lines(content)) {
      const row = parse(line, true);
      check(row.commit === commit && row.backend === match[1]);
      // Old saved combinations remain replayable as generators evolve.
      // No new event, leg, expected output or free-form error can arrive
      // via the artifact without an independent trusted source.
      const replay = projection(row);
      if (!prior.has(JSON.stringify(canonical(replay)))) {
        check(row.seed !== null);
        const generateCase = row.backend !== "integrated" ? generate :
          row.input.signed ? measuredCase : generateIntegrated;
        check(isDeepStrictEqual(replay, generateCase(row.seed)));
      }
      const key = identity(row), id = failureId(row);
      if (unresolved.has(key) || seen.has(id)) { duplicates++; continue; }
      unresolved.add(key);
      seen.add(id);
      added.push({ ...row, id });
    }
  }
  if (added.length) replace(corpusPath, original, original + (original.endsWith("\n") ? "" : "\n") +
    added.map(row => JSON.stringify(row) + "\n").join(""));
  return { added: added.map(row => row.id), duplicates };
}

export function link(id, number, { fixed = false, corpusPath = corpus } = {}) {
  check(typeof id === "string" && /^[0-9a-f]{64}$/.test(id) && positive(number) && typeof fixed === "boolean");
  const original = read(corpusPath);
  const rows = readCorpus(original), index = rows.findIndex(row => row.id === id);
  check(index >= 0);
  const row = rows[index];
  if (!row.fixes.includes(number)) row.fixes.push(number);
  if (fixed) row.status = "fixed";
  const encoded = lines(original);
  if (encoded[index] !== JSON.stringify(row)) {
    encoded[index] = JSON.stringify(row);
    replace(corpusPath, original, encoded.join("\n") + (original.endsWith("\n") ? "\n" : ""));
  }
  return { id, status: row.status, fixes: row.fixes };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    const [arg, value, pr, flag, ...extra] = process.argv.slice(2);
    if (arg === "--link") {
      check(!extra.length && (flag === undefined || flag === "--fixed") && /^[1-9][0-9]*$/.test(pr));
      console.log(JSON.stringify(link(value, Number(pr), { fixed: flag === "--fixed" })));
    } else {
      check(arg && value && pr === undefined);
      console.log(JSON.stringify(promote(arg, value)));
    }
  } catch {
    // Avoid untrusted filenames, candidate data and Actions control strings.
    console.error("Rejected payment corpus operation.");
    process.exitCode = 1;
  }
}
