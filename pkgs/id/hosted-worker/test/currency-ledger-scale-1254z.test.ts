// Scale, conservation, and idempotency invariants for InProcessLedger (#2298).
import { test } from "node:test";
import assert from "node:assert/strict";
import { InProcessLedger, LedgerError } from "../src/currency/ledger.ts";

test("InProcessLedger conserves total supply across 2,000 transfers with monotonic watermarks", () => {
  const ledger = new InProcessLedger();
  const accountCount = 25;
  const openingEach = 100_000;
  const ids = Array.from({ length: accountCount }, (_, i) => `acct-${i.toString().padStart(2, "0")}`);
  for (const id of ids) {
    ledger.createAccount(id, openingEach);
  }

  let prevSeq = 0;
  for (let i = 0; i < 2_000; i++) {
    const from = ids[i % accountCount];
    const to = ids[(i * 7 + 3) % accountCount];
    if (from === to) continue;
    const amount = (i % 97) + 1;
    const reqId = `tx-scale-${i}`;
    const hash = `hash-${reqId}-${from}-${to}-${amount}`;
    const res = ledger.transfer({
      request_id: reqId,
      debit_account: from,
      credit_account: to,
      amount,
      intent_hash: hash,
    });
    assert.equal(res.deduplicated, false);
    assert.equal(res.transfer.state, "posted");
    assert.ok(res.transfer.seq > prevSeq);
    prevSeq = res.transfer.seq;
    assert.equal(ledger.balance(from).watermark, res.transfer.seq);
    assert.equal(ledger.balance(to).watermark, res.transfer.seq);

    // Identical retry deduplicates without mutating balances or sequence.
    const retry = ledger.transfer({
      request_id: reqId,
      debit_account: from,
      credit_account: to,
      amount,
      intent_hash: hash,
    });
    assert.equal(retry.deduplicated, true);
    assert.equal(retry.transfer.seq, res.transfer.seq);
  }

  let totalPosted = 0;
  let totalPending = 0;
  for (const id of ids) {
    const bal = ledger.balance(id);
    assert.ok(bal.balance >= 0);
    totalPosted += bal.balance;
    totalPending += bal.pending;
  }
  assert.equal(totalPosted, accountCount * openingEach);
  assert.equal(totalPending, 0);
  assert.equal(ledger.transferCount(), prevSeq);
});

test("InProcessLedger two-phase holds reserve available balance and settle cleanly at scale", () => {
  const ledger = new InProcessLedger();
  ledger.createAccount("payer", 50_000);
  ledger.createAccount("merchant", 0);

  // Create 500 holds of 100 each, consuming 100% of available balance.
  for (let i = 0; i < 500; i++) {
    const res = ledger.hold({
      request_id: `hold-${i}`,
      debit_account: "payer",
      credit_account: "merchant",
      amount: 100,
      intent_hash: `hhash-${i}`,
    });
    assert.equal(res.deduplicated, false);
    assert.equal(res.transfer.state, "pending");
  }

  assert.equal(ledger.balance("payer").balance, 50_000);
  assert.equal(ledger.balance("payer").pending, 50_000);
  assert.equal(ledger.balance("merchant").balance, 0);

  // Additional transfer or hold must fail with insufficient_funds while pending fills balance.
  assert.throws(
    () =>
      ledger.transfer({
        request_id: "over-limit-tx",
        debit_account: "payer",
        credit_account: "merchant",
        amount: 1,
        intent_hash: "over-limit-hash",
      }),
    (err: unknown) => err instanceof LedgerError && err.code === "insufficient_funds",
  );

  // Post even holds (250 * 100 = 25,000) and void odd holds (250 * 100 = 25,000).
  for (let i = 0; i < 500; i++) {
    if (i % 2 === 0) {
      const posted = ledger.postHold(`hold-${i}`);
      assert.equal(posted.state, "posted");
    } else {
      const voided = ledger.voidHold(`hold-${i}`);
      assert.equal(voided.state, "voided");
    }
  }

  assert.equal(ledger.balance("payer").balance, 25_000);
  assert.equal(ledger.balance("payer").pending, 0);
  assert.equal(ledger.balance("merchant").balance, 25_000);

  // Double-post or void after terminal state is rejected with transfer_not_pending.
  assert.throws(
    () => ledger.postHold("hold-0"),
    (err: unknown) => err instanceof LedgerError && err.code === "transfer_not_pending",
  );
  assert.throws(
    () => ledger.voidHold("hold-1"),
    (err: unknown) => err instanceof LedgerError && err.code === "transfer_not_pending",
  );
});

test("InProcessLedger enforces conflict, account, and amount validation invariants", () => {
  const ledger = new InProcessLedger();
  ledger.createAccount("a", 1_000);
  ledger.createAccount("b", 0);

  assert.throws(
    () => ledger.createAccount("a", 500),
    (err: unknown) => err instanceof LedgerError && err.code === "account_exists",
  );
  assert.throws(
    () => ledger.balance("missing"),
    (err: unknown) => err instanceof LedgerError && err.code === "account_not_found",
  );

  for (const badAmount of [0, -1, 1.5, Number.NaN, Number.POSITIVE_INFINITY, Number.MAX_SAFE_INTEGER + 1]) {
    assert.throws(
      () =>
        ledger.transfer({
          request_id: `bad-amt-${String(badAmount)}`,
          debit_account: "a",
          credit_account: "b",
          amount: badAmount,
          intent_hash: `bad-hash-${String(badAmount)}`,
        }),
      (err: unknown) => err instanceof LedgerError && err.code === "invalid_amount",
    );
  }

  ledger.transfer({
    request_id: "idem-1",
    debit_account: "a",
    credit_account: "b",
    amount: 250,
    intent_hash: "hash-original",
  });

  // Mutated intent hash under the same request_id must fail hard.
  assert.throws(
    () =>
      ledger.transfer({
        request_id: "idem-1",
        debit_account: "a",
        credit_account: "b",
        amount: 251,
        intent_hash: "hash-mutated",
      }),
    (err: unknown) => err instanceof LedgerError && err.code === "exists_with_different_fields",
  );

  assert.equal(ledger.lookupByRequestId("idem-1")?.amount, 250);
  assert.equal(ledger.lookupByRequestId("never-seen"), null);
  assert.throws(
    () => ledger.postHold("never-seen"),
    (err: unknown) => err instanceof LedgerError && err.code === "transfer_not_found",
  );
});
