// Design-only counterexamples for #32560. No provider inputs, SMTP, IMAP,
// transport, mailbox, persistence or runtime entry point. All values below
// are synthetic labels for equivalence classes, never actual route evidence.
import assert from "node:assert/strict";
import test from "node:test";
import { readFile } from "node:fs/promises";

const domains = ["developing.today", "developing-today.com"];
const recipients = domains.map(domain => "dmca@" + domain);
const protectedClasses = ["ordinary", "alias", "list", "plus", "case", "pointer", "forward",
  "filtered", "quarantine", "rejected", "disabled", "catch-all"];
const outcomes = ["rejected", "dedicated", "alias", "list", "shared", "catch-all", "unknown"];
const effects = ["destination", "routing", "senderPolicy", "filter", "quota", "copies"];
const controls = ["dns", "transport", "domainRules", "outbound", "capacity"];

function baseline([first, second]) {
  const controlsSnapshot = Object.fromEntries(controls.map(key => [key, "unchanged-" + key]));
  const rows = [];
  for (const [n, domain] of domains.entries()) {
    for (const kind of ["exact", ...protectedClasses]) {
      const key = kind === "exact" ? recipients[n] : kind + "@" + domain;
      const details = Object.fromEntries(effects.map(field => [field, field + "-" + key]));
      rows.push({ key, ...details, destination: kind === "exact" ? [first, second][n] : kind,
        exclusive: kind === "exact" && [first, second][n] === "dedicated", imported: false });
    }
  }
  return { complete: true, exactMatchOnly: true, controlsSnapshot, rows };
}

function proposal(before) {
  const result = structuredClone(before);
  for (const row of result.rows) {
    if (recipients.includes(row.key)) {
      row.destination = "dedicated";
      row.exclusive = true;
      row.imported = true;
    }
  }
  return result;
}

// Oracle for this finite design table only. The only permitted delta is
// marking exactly two isolated rows for import and, where previously
// rejected, allocating their exclusive destination. Unknown means blocked.
function checkPair(before, after) {
  assert.equal(before.complete, true);
  assert.equal(after.complete, true);
  for (const snapshot of [before, after]) {
    assert.equal(snapshot.exactMatchOnly, true);
    for (const field of controls) assert.equal(typeof snapshot.controlsSnapshot[field], "string");
    for (const row of snapshot.rows) {
      for (const field of effects) assert.equal(typeof row[field], "string");
    }
  }
  assert.deepEqual(after.controlsSnapshot, before.controlsSnapshot);
  const expected = baseline(["unknown", "unknown"]).rows.map(row => row.key).sort();
  for (const snapshot of [before, after])
    assert.deepEqual(snapshot.rows.map(row => row.key).sort(), expected);
  for (const prior of before.rows) {
    const next = after.rows.find(row => row.key === prior.key);
    assert.equal(prior.imported, false);
    if (!recipients.includes(prior.key)) {
      assert.deepEqual(next, prior);
      continue;
    }
    assert.ok(prior.destination === "rejected" || (prior.destination === "dedicated" && prior.exclusive));
    assert.deepEqual(next, { ...prior, destination: "dedicated", exclusive: true, imported: true });
  }
}

test("the two-recipient truth table admits only unused or already exclusive endpoints", () => {
  let candidates = 0;
  for (const one of outcomes) for (const two of outcomes) {
    const before = baseline([one, two]);
    const eligible = [one, two].every(value => ["dedicated", "rejected"].includes(value));
    if (eligible) {
      checkPair(before, proposal(before));
      candidates++;
    } else assert.throws(() => checkPair(before, proposal(before)), assert.AssertionError);
  }
  assert.equal(candidates, 4);
});

test("every modeled side effect blocks coexistence, including generated address variants", () => {
  const before = baseline(["dedicated", "rejected"]);
  const reject = change => {
    const after = proposal(before);
    change(after);
    assert.throws(() => checkPair(before, after), assert.AssertionError);
  };
  for (const field of controls) reject(after => { after.controlsSnapshot[field] = "drift"; });
  for (const [i, prior] of before.rows.entries()) {
    const exact = recipients.includes(prior.key);
    for (const field of effects) reject(after => { after.rows[i][field] = "changed"; });
    reject(after => { after.rows[i].imported = !exact; });
    reject(after => { after.rows[i].exclusive = !exact; });
    reject(after => { after.rows.splice(i, 1); });
    reject(after => { after.rows.push({ ...prior }); });
  }
  reject(after => { after.complete = false; });
  reject(after => { after.exactMatchOnly = false; });
  for (const change of [
    snapshot => { snapshot.complete = false; },
    snapshot => { snapshot.exactMatchOnly = false; },
    snapshot => { snapshot.rows[0].exclusive = false; },
    snapshot => { snapshot.rows[0].imported = true; },
    snapshot => { delete snapshot.controlsSnapshot.dns; },
    snapshot => { delete snapshot.rows[2].routing; },
    snapshot => { snapshot.rows.pop(); },
  ]) {
    const invalid = structuredClone(before);
    change(invalid);
    assert.throws(() => checkPair(invalid, proposal(invalid)), assert.AssertionError);
  }
});

// An abstract acknowledgment certificate is valid only after all evidence
// is independently durable and its review/index obligation is committed.
// The oracle enumerates all cuts of the finite prerequisite set.
test("no interrupted retention or review step can count as complete", () => {
  const obligations = ["exactOriginal", "allDocuments", "lockVerified", "independentCopy",
    "receiptBound", "indexCommitted", "priorityCommitted", "outboxCommitted"];
  const valid = evidence => obligations.every(field => evidence.has(field));
  for (let subset = 0; subset < 2 ** obligations.length; subset++) {
    const evidence = new Set(obligations.filter((_, i) => subset & (1 << i)));
    assert.equal(valid(evidence), subset === 2 ** obligations.length - 1);
  }
});

test("a cursor may cover only the proven prefix of a complete stable scan", () => {
  // Synthetic UIDs need not be consecutive. A missing evidence receipt
  // differs from a gap in a complete discovery result.
  const discovered = [12, 15, 20];
  function advance({ receipts, complete = true, epoch = 9 }) {
    if (!complete || epoch !== 9) return null;
    let through = 0;
    for (const uid of discovered) {
      if (!receipts.has(uid)) break;
      through = uid;
    }
    return through;
  }
  const expected = [0, 12, 0, 15, 0, 12, 0, 20];
  for (const [subset, through] of expected.entries()) {
    const receipts = new Set(discovered.filter((_, i) => subset & (1 << i)));
    assert.equal(advance({ receipts }), through);
    assert.equal(advance({ receipts, complete: false }), null);
    assert.equal(advance({ receipts, epoch: 10 }), null);
  }
});

test("both indexes reference the dated design and the original proposal remains linked", async () => {
  const here = new URL("./", import.meta.url);
  const folder = here.pathname.split("/").at(-2), filename = folder + ".md";
  const design = await readFile(new URL(filename, here), "utf8");
  for (const recipient of recipients) assert.ok(design.includes(recipient));
  const original = "2026-12-27T09-04-00Z_design_platform_mail_coexistence";
  const prior = original + "/" + original + ".md";
  assert.ok(design.includes("../" + prior));
  const proposal = await readFile(new URL("../" + prior, here), "utf8");
  for (const recipient of recipients) assert.ok(proposal.includes(recipient));
  for (const [index, prefix] of [["../README.md", ""], ["../../planning/architecture/README.md", "../../doc/"]]) {
    const source = await readFile(new URL(index, here), "utf8");
    for (const record of [prior, folder + "/" + filename]) {
      assert.equal(source.split("](" + prefix + record + ")").length, 2);
    }
  }
});
