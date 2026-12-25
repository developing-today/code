// Scale, hibernation recovery, and bilateral cross-server tests for UserDORelay (#2298).
import { test } from "node:test";
import assert from "node:assert/strict";
import { Ed25519Key, signingPayload } from "../src/currency/crypto.ts";
import {
  CurrencyGateway,
  ENTRY_DOMAIN,
  signIntent,
  verifySnapshot,
  type TransferIntent,
} from "../src/currency/gateway.ts";
import { InProcessLedger } from "../src/currency/ledger.ts";
import { MemoryIntentStore, RelayError, UserDORelay, type GatewayLike } from "../src/currency/relay.ts";

test("UserDORelay recovers cleanly from hibernation after both landed and dropped submissions", async () => {
  const adminKey = await Ed25519Key.generate();
  const aliceKey = await Ed25519Key.generate();
  const ledger = new InProcessLedger();
  ledger.createAccount("alice", 10_000);
  ledger.createAccount("bob", 0);

  const gateway = new CurrencyGateway({
    serverId: "srv-alpha",
    adminKey,
    ledger,
    clientKeys: { alice: aliceKey.publicKeyHex },
  });

  const store = new MemoryIntentStore();

  // Case 1: Request reaches gateway, then response is lost before relay settles.
  const dropAfterSubmit: GatewayLike = {
    async fetch(req: Request): Promise<Response> {
      if (req.method === "POST" && new URL(req.url).pathname === "/v1/transfers") {
        await gateway.fetch(req);
        throw new Error("simulated DO hibernation drop after gateway commit");
      }
      return gateway.fetch(req);
    },
  };

  const relayBeforeCrash = new UserDORelay({
    store,
    gateway: dropAfterSubmit,
    serverId: "srv-alpha",
    adminPublicKeyHex: adminKey.publicKeyHex,
    account: "alice",
  });

  const landedIntent: TransferIntent = { request_id: "hib-landed-1", from: "alice", to: "bob", amount: 700 };
  const landedSig = await signIntent(aliceKey, landedIntent);

  await assert.rejects(
    () => relayBeforeCrash.submitTransfer(landedIntent, landedSig),
    (err: unknown) => err instanceof RelayError && err.code === "response_lost",
  );
  assert.equal((await relayBeforeCrash.intentState("hib-landed-1"))?.state, "submitted");

  // Wake into a fresh relay instance over the same durable store.
  const relayAfterWake = new UserDORelay({
    store,
    gateway,
    serverId: "srv-alpha",
    adminPublicKeyHex: adminKey.publicKeyHex,
    account: "alice",
  });

  const settled = await relayAfterWake.submitTransfer(landedIntent, landedSig);
  assert.equal(settled.state, "completed");
  assert.equal(ledger.transferCount(), 1);
  assert.equal((await relayAfterWake.cachedBalance()).balance, 9_300);

  // Case 2: Request fails before reaching gateway; reconcile marks not_submitted and retry succeeds once.
  const dropBeforeSubmit: GatewayLike = {
    async fetch(): Promise<Response> {
      throw new Error("simulated network partition before gateway");
    },
  };
  const relayPartitioned = new UserDORelay({
    store,
    gateway: dropBeforeSubmit,
    serverId: "srv-alpha",
    adminPublicKeyHex: adminKey.publicKeyHex,
    account: "alice",
  });
  const droppedIntent: TransferIntent = { request_id: "hib-dropped-2", from: "alice", to: "bob", amount: 300 };
  const droppedSig = await signIntent(aliceKey, droppedIntent);

  await assert.rejects(
    () => relayPartitioned.submitTransfer(droppedIntent, droppedSig),
    (err: unknown) => err instanceof RelayError && err.code === "response_lost",
  );

  const reconciled = await relayAfterWake.reconcile("hib-dropped-2");
  assert.equal(reconciled.state, "not_submitted");

  const retried = await relayAfterWake.submitTransfer(droppedIntent, droppedSig);
  assert.equal(retried.state, "completed");
  assert.equal(ledger.transferCount(), 2);
  assert.equal((await relayAfterWake.cachedBalance()).balance, 9_000);

  // Mutated retry under an already-persisted request_id is rejected locally before hitting gateway.
  const mutated: TransferIntent = { request_id: "hib-dropped-2", from: "alice", to: "bob", amount: 301 };
  const mutatedSig = await signIntent(aliceKey, mutated);
  await assert.rejects(
    () => relayAfterWake.submitTransfer(mutated, mutatedSig),
    (err: unknown) => err instanceof RelayError && err.code === "exists_with_different_fields",
  );
});

test("UserDORelay rejects wrong-server snapshots and completes batched hold post/void cycles", async () => {
  const adminKey = await Ed25519Key.generate();
  const aliceKey = await Ed25519Key.generate();
  const ledger = new InProcessLedger();
  ledger.createAccount("alice", 5_000);
  ledger.createAccount("bob", 0);

  const gateway = new CurrencyGateway({
    serverId: "srv-prod",
    adminKey,
    ledger,
    clientKeys: { alice: aliceKey.publicKeyHex },
  });

  // Relay configured for a different serverId must refuse the snapshot.
  const wrongServerRelay = new UserDORelay({
    store: new MemoryIntentStore(),
    gateway,
    serverId: "srv-other",
    adminPublicKeyHex: adminKey.publicKeyHex,
    account: "alice",
  });
  await assert.rejects(
    () => wrongServerRelay.refreshSnapshot(),
    (err: unknown) => err instanceof RelayError && err.code === "snapshot_unverifiable",
  );

  const relay = new UserDORelay({
    store: new MemoryIntentStore(),
    gateway,
    serverId: "srv-prod",
    adminPublicKeyHex: adminKey.publicKeyHex,
    account: "alice",
  });

  for (let i = 0; i < 20; i++) {
    const intent: TransferIntent = { request_id: `batch-hold-${i}`, from: "alice", to: "bob", amount: 50 };
    const sig = await signIntent(aliceKey, intent);
    const held = await relay.submitHold(intent, sig);
    assert.equal(held.transfer_state, "pending");
    const done = await relay.holdAction(intent.request_id, i % 2 === 0 ? "post" : "void");
    assert.equal(done.transfer_state, i % 2 === 0 ? "posted" : "voided");
  }

  const snap = await relay.cachedBalance();
  assert.equal(await verifySnapshot(snap, "srv-prod", adminKey.publicKeyHex), true);
  assert.equal(snap.balance, 4_500);
  assert.equal(snap.pending, 0);
});

test("CurrencyGateway bilateral cross-server double-entry signs both sides independently", async () => {
  const adminA = await Ed25519Key.generate();
  const adminB = await Ed25519Key.generate();
  const aliceKey = await Ed25519Key.generate();

  const ledgerA = new InProcessLedger();
  ledgerA.createAccount("alice", 2_000);
  ledgerA.createAccount("settlement", 0);

  const ledgerB = new InProcessLedger();
  ledgerB.createAccount("settlement", 2_000);
  ledgerB.createAccount("carol", 0);

  const gwA = new CurrencyGateway({
    serverId: "srv-a",
    adminKey: adminA,
    ledger: ledgerA,
    clientKeys: { alice: aliceKey.publicKeyHex },
    settlementAccount: "settlement",
  });
  const gwB = new CurrencyGateway({
    serverId: "srv-b",
    adminKey: adminB,
    ledger: ledgerB,
    clientKeys: {},
    settlementAccount: "settlement",
  });

  const intent: TransferIntent = { request_id: "xserver-1", from: "alice", to: "carol", amount: 650 };
  const sig = await signIntent(aliceKey, intent);
  const res = await gwA.executeCrossServerTransfer(gwB, intent, sig);

  assert.equal(ledgerA.balance("alice").balance, 1_350);
  assert.equal(ledgerA.balance("settlement").balance, 650);
  assert.equal(ledgerB.balance("settlement").balance, 1_350);
  assert.equal(ledgerB.balance("carol").balance, 650);

  const localEntryPayload = signingPayload(ENTRY_DOMAIN, {
    server_id: "srv-a",
    request_id: res.local.request_id,
    debit_account: res.local.debit_account,
    credit_account: res.local.credit_account,
    amount: res.local.amount,
  });
  const remoteEntryPayload = signingPayload(ENTRY_DOMAIN, {
    server_id: "srv-b",
    request_id: res.remote.request_id,
    debit_account: res.remote.debit_account,
    credit_account: res.remote.credit_account,
    amount: res.remote.amount,
  });

  assert.equal(await Ed25519Key.verifyHex(adminA.publicKeyHex, localEntryPayload, res.local_signature), true);
  assert.equal(await Ed25519Key.verifyHex(adminB.publicKeyHex, remoteEntryPayload, res.remote_signature), true);
  assert.equal(await Ed25519Key.verifyHex(adminB.publicKeyHex, localEntryPayload, res.local_signature), false);
});
