import assert from "node:assert/strict";
import test from "node:test";
import { commitment } from "../src/payments/signing.mjs";
import { createSteamMethod } from "../src/payments/steam-method.mjs";
import { catalogDb } from "./catalog-db.mjs";

const publisherKey = "AC".repeat(16), steamId = "76561197972751825", ip = "203.0.113.5";
const transid = "18446744073709551614", returnUrl = "https://payments.example/steam-return";
const steamurl = "https://store.steampowered.com/checkout/approvetxn/999/?session=example";
const purchase_id = commitment("purchase", "local-fixture");
const intent = { purchase_id, sku: "bundle", amount: "10", price: "499",
  currency: "USD", minor_units: 2, buyer: "02".repeat(32) };
const refused = /^Error: Steam purchase unavailable$/;
const returned = { returned: true, canCapture: () => true };

function fixture(t, input = intent) {
  const storage = catalogDb();
  t.after(() => storage.close());
  const calls = [];
  const state = { status: "Approved", info: { status: "Trusted", currency: input.currency },
    init: {}, order: {}, item: {}, final: {}, product: { ...input, itemId: 7, description: "Bundle" } };
  async function fetch(url, options) {
    const target = new URL(url);
    const path = target.pathname.split("/").slice(2, 4).join("/");
    const params = Object.fromEntries(new URLSearchParams(options.body ?? target.search));
    calls.push({ path, params, url, options });
    if (state.intercept) return state.intercept(path, params);
    const ok = params => Response.json({ response: { result: "OK", params } });
    if (path === "GetUserInfo/v2") return ok(state.info);
    if (path === "InitTxn/v3") {
      state.orderid = params.orderid;
      if (state.lostInit) throw Error("unavailable " + publisherKey);
      return ok({ orderid: state.orderid, transid, steamurl, ...state.init });
    }
    if (path === "QueryTxn/v3") {
      return ok({ orderid: state.orderid, transid, steamid: steamId, status: state.status,
        currency: input.currency, country: "US", time: "2026-12-27T18:00:00Z",
        items: [{ itemid: 7, qty: 1, amount: 460, vat: 39, itemstatus: state.status, ...state.item }], ...state.order });
    }
    if (path === "FinalizeTxn/v2") {
      if (state.lostCapture) throw Error("timeout " + transid);
      return ok({ orderid: state.orderid, transid, ...state.final });
    }
    if (path === "GetReport/v5") return ok(state.report);
    throw Error("Unexpected API");
  }
  const open = () => createSteamMethod({ storage, appId: 12345, publisherKey, returnUrl, fetch,
    buyer: key => key === input.buyer ? { steamId, ip } : null, catalog: sku => sku === input.sku ? state.product : null });
  return { method: open(), open, calls, state, storage, captures: () => calls.filter(c => c.path === "FinalizeTxn/v2") };
}

test("#32542 Steam hosted browser approval uses publisher authentication and a single exact server-confirmed capture", async t => {
  const { method, open, calls, state, storage, captures } = fixture(t);
  const [session, retry] = await Promise.all([method.begin(intent), method.begin(intent)]);
  assert.deepEqual(retry, session);
  assert.deepEqual(await open().begin(intent), session);
  assert.equal(calls.length, 2);
  assert.equal(calls[0].path, "GetUserInfo/v2");
  assert.equal(calls[0].options.method, "GET");
  assert.deepEqual(calls[0].params, { appid: "12345", steamid: steamId, ipaddress: ip });
  assert.equal(calls[1].path, "InitTxn/v3");
  assert.match(state.orderid, /^[1-9][0-9]{0,19}$/);
  assert.deepEqual(calls[1].params, { appid: "12345", orderid: state.orderid, steamid: steamId, usersession: "web",
    ipaddress: ip, language: "en", currency: "USD", itemcount: "1", "itemid[0]": "7", "qty[0]": "1",
    "amount[0]": "499", "description[0]": "Bundle" });
  const url = new URL(session.url);
  assert.equal(url.origin, "https://store.steampowered.com");
  assert.equal(url.searchParams.get("session"), "example");
  assert.equal(url.searchParams.get("returnurl"), returnUrl + "?purchase_id=" + encodeURIComponent(purchase_id));
  assert.equal(method.validatesURL(url.href, purchase_id), true);
  assert.equal(method.validatesURL(url.href + "&extra=1", purchase_id), false);
  assert.equal(method.validatesURL(url.href, commitment("purchase", "other")), false);
  assert.match(session.reference, /^[0-9a-f]{64}$/);
  for (const secret of [publisherKey, steamId, transid, session.reference]) assert.ok(!url.href.includes(secret));
  const row = storage.sql.exec("SELECT * FROM steam_purchases").toArray()[0];
  for (const secret of [publisherKey, ip, intent.buyer]) assert.ok(!JSON.stringify(row).includes(secret));
  assert.deepEqual(await method.check(intent, session.reference), { status: "pending" });
  await assert.rejects(method.check(intent, session.reference, { returned: true }), refused);
  await assert.rejects(method.check(intent, session.reference, { ...returned, canCapture: () => false }), refused);
  assert.equal(captures().length, 0);
  const paid = await method.check(intent, session.reference, returned);
  assert.deepEqual(paid, { status: "confirmed" });
  assert.equal(captures().length, 1);
  assert.deepEqual(captures()[0].params, { appid: "12345", orderid: state.orderid });
  state.status = "Succeeded";
  assert.deepEqual(await open().check(intent, session.reference, returned), paid);
  assert.equal(captures().length, 1);
  for (const { options, url, path } of calls) {
    assert.equal(new URL(url).origin, "https://partner.steam-api.com");
    assert.equal(options.redirect, "error");
    assert.equal(options.headers["x-webapi-key"], publisherKey);
    assert.ok(!url.includes(publisherKey));
    if (["InitTxn/v3", "FinalizeTxn/v2"].includes(path)) {
      assert.equal(options.method, "POST");
      assert.equal(options.headers["content-type"], "application/x-www-form-urlencoded");
    }
  }
});

test("#32542 price, quantity, buyer, order and transaction IDs are exact, including uint64 strings", async t => {
  const { method, calls, state, captures } = fixture(t);
  for (const change of [{ sku: "other" }, { price: "498" }, { amount: "11" }, { currency: "EUR" },
    { minor_units: 0 }, { price: "0" }, { price: "04" }, { price: "9007199254740993" }])
    await assert.rejects(method.begin({ ...intent, ...change }), refused);
  assert.equal(calls.length, 0);
  const { reference } = await method.begin(intent);
  await assert.rejects(method.check(intent, "other", returned), refused);
  await assert.rejects(method.check({ ...intent, amount: "12" }, reference, returned), refused);
  await assert.rejects(method.begin({ ...intent, price: "500" }), refused);
  for (const order of [{ orderid: "0" }, { transid: Number(transid) }, { transid: "18446744073709551615" },
    { steamid: "76561197972751826" }, { currency: "EUR" }, { items: [] }, { agreementid: "1234" }]) {
    state.order = order;
    await assert.rejects(method.check(intent, reference, returned), refused);
  }
  state.order = {};
  for (const item of [{ amount: 461 }, { vat: -1 }, { itemid: 8 }, { qty: 2 }, { itemstatus: "Refunded" }]) {
    state.item = item;
    await assert.rejects(method.check(intent, reference, returned), refused);
  }
  assert.equal(captures().length, 0);
  state.item = {};
  state.final = { transid: "1" };
  await assert.rejects(method.check(intent, reference, returned), refused);
});

test("#32542 no user return cannot capture, and unknown network outcomes recover without duplicate capture", async t => {
  const { method, open, state, captures } = fixture(t);
  state.lostInit = true;
  await assert.rejects(method.begin(intent), refused);
  const orderid = state.orderid;
  state.lostInit = false;
  const { reference } = await open().begin(intent);
  assert.equal(state.orderid, orderid);
  state.status = "Init";
  assert.deepEqual(await method.check(intent, reference, returned), { status: "pending" });
  state.status = "Failed";
  assert.deepEqual(await method.check(intent, reference, returned), { status: "failed" });
  assert.equal(captures().length, 0);
  state.status = "Approved";
  state.lostCapture = true;
  await assert.rejects(method.check(intent, reference, returned), refused);
  assert.deepEqual(await open().check(intent, reference, returned), { status: "pending" });
  state.status = "Succeeded";
  assert.deepEqual(await open().check(intent, reference), { status: "confirmed" });
  assert.equal(captures().length, 1);
});

test("#32542 authenticated status drives full refunds, fraud clawbacks, chargebacks and bounded reconciliation", async t => {
  for (const [status, reason] of [["Refunded", "refund"], ["PartialRefund", "refund"], ["Chargedback", "chargeback"],
    ["RefundedSuspectedFraud", "fraud"], ["RefundedFriendlyFraud", "fraud"]]) {
    const { method, open, state } = fixture(t);
    const { reference } = await method.begin(intent);
    assert.deepEqual(await method.check(intent, reference, returned), { status: "confirmed" });
    const since = "2026-12-27T17:00:00Z", next = "2026-12-27T18:00:00Z";
    state.report = { count: 2, orders: [{ orderid: "0", transid: "8", time: since },
      { orderid: state.orderid, transid, time: next, status }] };
    assert.deepEqual(await method.report(since), { next, purchases: [purchase_id] });
    state.status = status;
    if (status === "PartialRefund") {
      await assert.rejects(method.check(intent, reference), refused);
      state.item = { itemstatus: "Refunded" };
    }
    assert.deepEqual(await method.check(intent, reference), { status: "reversed", reason });
    state.status = "Succeeded";
    assert.deepEqual(await open().check(intent, reference), { status: "reversed", reason });
  }
});

test("#32542 reject unsafe redirects, locked accounts and malformed responses without provider details", async t => {
  const { method, state } = fixture(t);
  state.info.status = "Locked from purchasing";
  await assert.rejects(method.begin(intent), refused);
  state.info = { status: "Active", currency: "EUR" };
  await assert.rejects(method.begin(intent), refused);
  state.info.currency = "USD";
  for (const unsafe of ["http://store.steampowered.com/pay", "https://store.steampowered.com.evil.test/pay",
    "https://user@store.steampowered.com/pay", steamurl + "&ReturnURL=evil", steamurl + "#fragment"]) {
    state.init = { steamurl: unsafe };
    await assert.rejects(method.begin(intent), refused);
  }
  state.intercept = () => Response.json({ response: { result: "Failure", error: { errordesc: publisherKey } } });
  await assert.rejects(method.begin(intent), refused);
  state.intercept = () => new Response("x".repeat(65537));
  await assert.rejects(method.begin(intent), refused);
});

test("#32542 Steam hundredths and supported currency increments preserve the approved price", async t => {
  const yen = { ...intent, currency: "JPY", minor_units: 0, price: "500" };
  const { method, calls, state } = fixture(t, yen);
  const { reference } = await method.begin(yen);
  assert.equal(calls[1].params["amount[0]"], "50000");
  state.item = { amount: 50000, vat: 0 };
  assert.deepEqual(await method.check(yen, reference, returned), { status: "confirmed" });
  const bad = { ...yen, minor_units: 2, price: "499" };
  const invalid = fixture(t, bad);
  await assert.rejects(invalid.method.begin(bad), refused);
  assert.equal(invalid.calls.length, 0);
});
