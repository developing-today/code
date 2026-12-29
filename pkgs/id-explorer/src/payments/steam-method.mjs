// #32542. Private server adapter. Only the checkout URL crosses the host
// boundary. QueryTxn/FinalizeTxn over the publisher channel authenticate
// outcomes. A browser redirect is not evidence of payment.
// https://partner.steamgames.com/doc/features/microtransactions/implementation
// https://partner.steamgames.com/doc/webapi/ISteamMicroTxn
import { readBoundedJson } from "../bounded-body.mjs";
import { commitment, hex } from "./signing.mjs";
import { amountOf, identifier, publicKey } from "./stage.mjs";

const partner = "https://partner.steam-api.com/ISteamMicroTxn/";
const store = "https://store.steampowered.com";
const reversals = new Map([["Refunded", "refund"], ["Chargedback", "chargeback"],
  ["RefundedSuspectedFraud", "fraud"], ["RefundedFriendlyFraud", "fraud"]]);
const graph = s => typeof s === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(s);
const uint32 = n => Number.isSafeInteger(n) && n > 0 && n <= 0xffffffff;
const uint64 = s => typeof s === "string" && /^[1-9][0-9]{0,19}$/.test(s) && BigInt(s) < 1n << 64n;
const nonnegative = n => Number.isSafeInteger(n) && n >= 0;
// Steam reports in hundredths even for whole-yen prices. The signed
// checkout may use a different decimal scale. Never round a price.
// https://partner.steamgames.com/doc/store/pricing/currencies
const currencies = new Set(("AED AUD BRL CAD CHF CLP CNY COP CRC EUR GBP HKD ILS IDR INR JPY KRW KWD " +
  "KZT MXN MYR NOK NZD PEN PHP PLN QAR RUB SAR SGD THB TWD UAH USD UYU VND ZAR").split(" "));
const increments = { CLP: 100, COP: 100, CRC: 500, IDR: 100, INR: 100, JPY: 100, KRW: 1000,
  KZT: 100, TWD: 100, UAH: 100, UYU: 100, VND: 50000 };
const failure = () => Error("Steam purchase unavailable");
function requireValid(ok) {
  if (!ok) throw failure();
}

// Do not surface network exceptions, SQL errors, Steam descriptions or
// identifiers to a caller. Scope all external requests to fixed paths.
const safe = fn => async (...args) => {
  try { return await fn(...args); } catch { throw failure(); }
};

function intentOf(input) {
  const { purchase_id, buyer, sku, amount, price, currency, minor_units = 2 } = input;
  requireValid(graph(purchase_id) && publicKey(buyer) && identifier(sku) && currencies.has(currency) &&
    nonnegative(minor_units) && minor_units <= 6);
  amountOf(amount);
  const value = amountOf(price) * 100n, scale = 10n ** BigInt(minor_units);
  const gross = value / scale;
  requireValid(gross <= BigInt(Number.MAX_SAFE_INTEGER) && value % scale === 0n &&
    gross % BigInt(increments[currency] ?? 1) === 0n);
  return Object.freeze({ purchase_id, buyer, sku, amount, price, currency, minor_units, gross: String(gross) });
}

function secure(text) {
  requireValid(typeof text === "string" && text.length <= 4096 && !/[\s\\#\p{Cc}]/u.test(text));
  const url = new URL(text);
  requireValid(url.protocol === "https:" && !url.username && !url.password);
  return url;
}

function approvalUrl(text, returned, purchase) {
  const steam = secure(text);
  requireValid(steam.origin === store && steam.pathname !== "/" &&
    ![...steam.searchParams.keys()].some(key => key.toLowerCase() === "returnurl"));
  const callback = new URL(returned);
  callback.searchParams.set("purchase_id", purchase);
  steam.searchParams.set("returnurl", callback.href);
  requireValid(steam.href.length <= 4096);
  return steam.href;
}

function address(ip) {
  if (typeof ip !== "string" || ip.length > 45) return false;
  if (ip.includes(":")) return /^[a-f0-9:.]+$/i.test(ip) && new URL("https://[" + ip + "]/").hostname !== "";
  const parts = ip.split(".");
  return parts.length === 4 && parts.every(n => /^(0|[1-9][0-9]{0,2})$/.test(n) && Number(n) <= 255);
}

function checkItems(result, saved, intent) {
  requireValid(result.orderid === saved.order_id && result.transid === saved.transaction_id &&
    result.steamid === saved.steam_id && result.currency === intent.currency &&
    !Object.hasOwn(result, "agreementid") && Array.isArray(result.items) && result.items.length === 1);
  const item = result.items[0];
  // One indivisible SKU. QueryTxn reports the price net of VAT and the
  // VAT separately. Compare their exact sum with the approved gross price.
  requireValid(item.itemid === saved.item_id && item.qty === 1 &&
    nonnegative(item.amount) && nonnegative(item.vat) &&
    BigInt(item.amount) + BigInt(item.vat) === BigInt(intent.gross));
  if (result.status === "PartialRefund") {
    requireValid(reversals.has(item.itemstatus));
    return item.itemstatus;
  }
  requireValid(item.itemstatus === result.status);
  return result.status;
}

function timestamp(value) {
  return typeof value === "string" && /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$/.test(value) &&
    new Date(value).toISOString() === value.slice(0, -1) + ".000Z";
}

// buyer() resolves a verified linked Steam identity and trusted request
// IP. catalog() is operator-owned. One price is expressed in Steam's
// currency-specific integer units. Never accept browser-supplied line items.
export function createSteamMethod({ storage, appId, publisherKey, returnUrl, buyer, catalog, fetch }) {
  requireValid(uint32(appId) && typeof publisherKey === "string" && /^[A-Fa-f0-9]{32}$/.test(publisherKey) &&
    typeof buyer === "function" && typeof catalog === "function" && typeof fetch === "function" &&
    typeof storage?.transactionSync === "function");
  const returned = secure(returnUrl);
  requireValid(!returned.search && returned.origin !== store);
  const sql = (query, ...args) => storage.sql.exec(query, ...args).toArray();
  sql("CREATE TABLE IF NOT EXISTS steam_purchases (" +
    "purchase TEXT PRIMARY KEY, digest TEXT NOT NULL, app INTEGER NOT NULL, reference TEXT NOT NULL UNIQUE," +
    "steam_id TEXT NOT NULL, item_id INTEGER NOT NULL, order_id TEXT NOT NULL UNIQUE," +
    "transaction_id TEXT UNIQUE, url TEXT, capturing INTEGER NOT NULL DEFAULT 0, reversal TEXT)");
  const find = id => sql("SELECT * FROM steam_purchases WHERE purchase=? AND app=?", id, appId)[0];
  const match = (intent, row) => requireValid(row?.digest === commitment("steam-intent", intent));
  const jobs = new Map();
  function serial(id, task) {
    const pending = (jobs.get(id) ?? Promise.resolve()).then(task, task);
    jobs.set(id, pending);
    return pending.finally(() => { if (jobs.get(id) === pending) jobs.delete(id); });
  }

  async function api(path, fields, post = false, limit = 65536) {
    const params = new URLSearchParams({ appid: String(appId), ...fields });
    const headers = { "x-webapi-key": publisherKey, accept: "application/json" };
    if (post) headers["content-type"] = "application/x-www-form-urlencoded";
    const response = await fetch(partner + path + "/" + (post ? "" : "?" + params), {
      method: post ? "POST" : "GET", headers, ...(post ? { body: params.toString() } : {}),
      redirect: "error", cache: "no-store", credentials: "omit", signal: AbortSignal.timeout(15_000),
    });
    requireValid(response.status === 200 && !response.redirected);
    const { response: result } = await readBoundedJson(response, limit);
    requireValid(result?.result === "OK" && result.params && !result.error);
    return result.params;
  }

  async function start(intent) {
    const { purchase_id, amount, price, currency } = intent;
    let saved = find(purchase_id);
    if (saved) {
      match(intent, saved);
      if (saved.url) return { url: saved.url, reference: saved.reference };
    }
    const { steamId, ip } = await buyer(intent.buyer);
    const product = await catalog(intent.sku);
    const { itemId, description } = product;
    requireValid(uint64(steamId) && address(ip) && uint32(itemId) && product.amount === amount &&
      product.price === price && product.currency === currency && (product.minor_units ?? 2) === intent.minor_units &&
      typeof description === "string" &&
      description.trim().length > 0 && description.length <= 128 && !/[\p{Cc}\p{Cs}]/u.test(description));
    const info = await api("GetUserInfo/v2", { steamid: steamId, ipaddress: ip });
    requireValid(info.currency === currency && ["Active", "Trusted"].includes(info.status));
    // Reserve one positive uint64 before InitTxn. Never round via Number
    // or allocate a second order on timeout, retry or process restart.
    saved = storage.transactionSync(() => {
      if (!find(purchase_id)) {
        const order = crypto.getRandomValues(new BigUint64Array(1))[0];
        requireValid(order > 0n);
        sql("INSERT INTO steam_purchases(purchase,digest,app,reference,steam_id,item_id,order_id) VALUES(?,?,?,?,?,?,?)",
          purchase_id, commitment("steam-intent", intent), appId, hex(crypto.getRandomValues(new Uint8Array(32))),
          steamId, itemId, String(order));
      }
      return find(purchase_id);
    });
    match(intent, saved);
    requireValid(saved.steam_id === steamId && saved.item_id === itemId);
    if (saved.url) return { url: saved.url, reference: saved.reference };
    const init = await api("InitTxn/v3", { orderid: saved.order_id, steamid: steamId, usersession: "web",
      ipaddress: ip, language: "en", currency, itemcount: "1", "itemid[0]": String(itemId),
      "qty[0]": "1", "amount[0]": intent.gross, "description[0]": description }, true);
    requireValid(init.orderid === saved.order_id && uint64(init.transid));
    const url = approvalUrl(init.steamurl, returned, purchase_id);
    return storage.transactionSync(() => {
      sql("UPDATE steam_purchases SET transaction_id=?,url=? WHERE purchase=? AND url IS NULL",
        init.transid, url, purchase_id);
      const row = find(purchase_id);
      requireValid(row.transaction_id === init.transid && row.url);
      return { url: row.url, reference: row.reference };
    });
  }

  async function inspect(intent, reference, browserReturn, canCapture, observe) {
    const saved = find(intent.purchase_id);
    match(intent, saved);
    requireValid(saved.reference === reference && saved.transaction_id);
    if (saved.reversal) return { status: "reversed", reason: saved.reversal };
    const result = await api("QueryTxn/v3", { orderid: saved.order_id });
    const status = checkItems(result, saved, intent);
    if (reversals.has(status)) {
      // The purchase host commits this private cache entry with its own
      // observation clock and reconciliation work before check() resolves.
      const save = () => {
        sql("UPDATE steam_purchases SET reversal=? WHERE purchase=? AND reversal IS NULL",
          reversals.get(status), intent.purchase_id);
        return find(intent.purchase_id).reversal;
      };
      return { status: "reversed", reason: observe ? observe(storage, save) : save() };
    }
    if (status === "Failed") return { status: "failed" };
    if (status === "Init") return { status: "pending" };
    if (status === "Approved") {
      // Missing browser return must never cause capture during polling.
      if (!browserReturn) return { status: "pending" };
      const permitted = storage.transactionSync(() => {
        const current = find(intent.purchase_id);
        if (current.capturing || current.reversal) return false;
        // QueryTxn yielded. The signed offer, unit or session may no
        // longer authorize a new capture. A status read stays available.
        requireValid(typeof canCapture === "function" && canCapture() === true);
        sql("UPDATE steam_purchases SET capturing=1 WHERE purchase=?", intent.purchase_id);
        return true;
      });
      if (!permitted) return { status: "pending" };
      const final = await api("FinalizeTxn/v2", { orderid: saved.order_id }, true);
      requireValid(final.orderid === saved.order_id && final.transid === saved.transaction_id);
    } else requireValid(status === "Succeeded");
    // On ambiguous transport failure after capture, QueryTxn is the only
    // recovery path. Never send a second capture against the order.
    const current = find(intent.purchase_id);
    return current.reversal ? { status: "reversed", reason: current.reversal } : { status: "confirmed" };
  }

  // Poll from a private cursor. Reports only identify work to refresh.
  // A full QueryTxn check is still required before issuance or reversal.
  const report = safe(async since => {
    requireValid(timestamp(since));
    const result = await api("GetReport/v5", { type: "SETTLEMENT", time: since, maxresults: "1000" }, false, 4 << 20);
    const rows = result.orders ?? [];
    requireValid(Array.isArray(rows) && rows.length <= 1000 && result.count === rows.length);
    let next = since;
    const purchases = new Set();
    for (const row of rows) {
      requireValid(timestamp(row.time));
      if (row.time > next) next = row.time;
      if (!uint64(row.orderid) || !uint64(row.transid)) continue;
      const found = sql("SELECT purchase FROM steam_purchases WHERE app=? AND order_id=? AND transaction_id=?",
        appId, row.orderid, row.transid)[0];
      if (found) purchases.add(found.purchase);
    }
    return { next, purchases: [...purchases] };
  });

  return Object.freeze({
    name: "steam",
    begin: safe(input => {
      const intent = intentOf(input);
      return serial(intent.purchase_id, () => start(intent));
    }),
    check: safe((input, reference, { returned = false, canCapture } = {}, observe) => {
      const intent = intentOf(input);
      return serial(intent.purchase_id, () => inspect(intent, reference, returned === true, canCapture, observe));
    }),
    validatesURL(url, purchase) {
      return graph(purchase) && typeof url === "string" && find(purchase)?.url === url;
    },
    report,
  });
}
