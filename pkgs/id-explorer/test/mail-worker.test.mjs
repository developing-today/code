import assert from "node:assert/strict";
import test from "node:test";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { policy } from "../src/mail/feed.mjs";
import { routes, routedMailbox } from "../src/mail/routes.mjs";
import { addresses } from "../src/mail/journal.mjs";

test("oracle: only the two exact relay envelopes can wake the corresponding mailbox", () => {
  assert.deepEqual(addresses, ["dmca@developing.today", "dmca@developing-today.com"]);
  assert.deepEqual(routes.map(r => r.relay), ["dmca-today@agents.security.cab", "dmca-com@agents.security.cab"]);
  for (const { address, relay } of routes) {
    assert.equal(routedMailbox(relay), address);
    assert.equal(routedMailbox(relay.toUpperCase()), address);
    for (const other of [address, relay + ".", " " + relay, relay.replace("@", "+copy@"),
      relay + "\n", relay.replace("agents.", ""), "codes@agents.security.cab", "inbox@agents.security.cab",
      "dmca@agents.security.cab", null, [], {}, undefined]) assert.equal(routedMailbox(other), undefined);
  }
});

const { Miniflare, convertV4MiniflareOptions } = createRequire(import.meta.url)("miniflare");
const review = {
  sources: addresses.map((address, i) => ({ address, hostname: "test.mxrouting.net", folders: ["INBOX", "Junk"],
    mailbox: "fixture-" + i, exclusive: true, variants: false, quarantineReviewed: true })),
  routingReview: "routing-receipt", dnsComparison: "identical-rrsets", primaryLock: "primary-receipt",
  backupLock: "recovery-receipt", restoreDrill: "restore-receipt", capacityReview: "spool-receipt",
  expiresAt: Date.now() + 3600000,
};
const config = { MAIL_ENABLED: "read-only-v1", MAIL_POLICY: JSON.stringify(review),
  MAIL_REVIEW_ACTORS: JSON.stringify(["u-" + "a".repeat(64)]),
  MAIL_TODAY: "dedicated-a", MAIL_COM: "dedicated-b", MAIL_RECEIPT_TOKEN: "private-fixture-mail-receipt-token" };

test("oracle: no partial domain, folder, authority or retention configuration starts the importer", () => {
  const env = { ...config, ORIGINALS: {}, RECOVERY: {} };
  const check = p => policy({ ...env, MAIL_POLICY: JSON.stringify(p) }, Date.now);
  assert.deepEqual(check(review), review);
  for (const k of Object.keys(review)) assert.throws(() => check({ ...review, [k]: null }));
  for (const change of [{ variants: true }, { exclusive: false }, { quarantineReviewed: false },
    { hostname: "example.com" }, { folders: ["Junk"] }, { mailbox: "fixture-1" }, { address: addresses[1] }])
    assert.throws(() => check({ ...review, sources: [{ ...review.sources[0], ...change }, review.sources[1]] }));
  assert.throws(() => check({ ...review, expiresAt: 1 }));
  assert.throws(() => check({ ...review, backupLock: review.primaryLock }));
  assert.throws(() => policy({ ...env, RECOVERY: env.ORIGINALS }, Date.now));
  assert.throws(() => policy({ ...env, MAIL_ENABLED: "off" }, Date.now));
});

// Only the socket is synthetic. The scheduled handler, actor selection,
// IMAP decoder, SQLite, both R2 stores and catalog request run in workerd.
const message = "To: unrelated@example.test\r\nMessage-ID: <duplicate@example.test>\r\n" +
  "Content-Type: text/plain\r\n\r\nSent by a public visitor.";
const socket = String.raw`
export function connect(target, options) {
  if (target.hostname !== "test.mxrouting.net" || target.port !== 993 || options.secureTransport !== "on")
    throw Error("wrong IMAP destination");
  let stream;
  const encode = value => new TextEncoder().encode(value);
  const raw = ${JSON.stringify(message)};
  return {
    readable: new ReadableStream({ start(c) { stream = c; c.enqueue(encode("* OK ready\r\n")); } }),
    writable: new WritableStream({ write(bytes) {
      const [, tag, cmd] = /^(A\d+) (.*)\r\n$/.exec(new TextDecoder().decode(bytes));
      let row;
      if (cmd === 'LOGIN "dmca@developing.today" "dedicated-a"' ||
          cmd === 'LOGIN "dmca@developing-today.com" "dedicated-b"') row = "";
      else if (cmd === 'LIST "" "*"') row = '* LIST () "." INBOX\r\n* LIST (\\Junk) "." Junk\r\n';
      else if (/^EXAMINE "(INBOX|Junk)"$/.test(cmd)) row = "* OK [UIDNEXT 2] next\r\n* OK [UIDVALIDITY 5] era\r\n";
      else if (cmd === "UID SEARCH UID 1:1") row = "* SEARCH 1\r\n";
      else if (cmd === "UID FETCH 1 (UID RFC822.SIZE)") row = "* 1 FETCH (UID 1 RFC822.SIZE " + raw.length + ")\r\n";
      else if (cmd === "UID FETCH 1 (UID BODY.PEEK[]<0." + raw.length + ">)")
        row = "* 1 FETCH (UID 1 BODY[]<0> {" + raw.length + "}\r\n" + raw + ")\r\n";
      else if (cmd === "CAPABILITY") row = "* CAPABILITY IMAP4rev1 QUOTA\r\n";
      else if (cmd === 'GETQUOTAROOT "INBOX"') row = '* QUOTA root (STORAGE 1 100)\r\n';
      else throw Error("unexpected command");
      stream.enqueue(encode(row + tag + " OK complete\r\n"));
    } }),
    opened: Promise.resolve(), closed: Promise.resolve(), close() {},
  };
}`;

test("workerd: two domains and two folders each produce four durable notices across repeated cron ticks", async t => {
  // Oracle: four independent delivery identities, identical original bytes
  // and two independently readable copies of every stored object.
  const { outputFiles } = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import worker, { Mailbox } from "./src/mail/worker.mjs";
      export { Mailbox };
      export default {
        async fetch(request, env) {
          if (request.url === "https://fixture.test/relay") {
            let rejected = false;
            await worker.email({
              to: await request.text(),
              get raw() { throw Error("do not read forwarded evidence"); },
              get headers() { throw Error("do not route by visible headers"); },
              setReject() { rejected = true; }
            }, env);
            return new Response(null,{ status:rejected ? 403 : 204 });
          }
          if (request.url === "https://fixture.test/tick") {
            await worker.scheduled({}, env);
            return new Response(null, {status:204});
          }
          if (request.url === "https://fixture.test/evidence") {
            const {address, ref, part, actor} = await request.json();
            const mailbox = env.MAILBOXES.get(env.MAILBOXES.idFromName(address));
            try {
              return (await mailbox.evidence(ref,actor,part)) ?? new Response(null,{status:404});
            } catch { return new Response(null,{status:403}); }
          }
          if (request.url === "https://fixture.test/events")
            return env.CATALOG.get(env.CATALOG.idFromName("catalog")).fetch(request);
          return worker.fetch(request, env);
        }
      };` },
    bundle: true, format: "esm", write: false, external: ["node:*", "cloudflare:workers"],
    plugins: [{ name: "private-mail-fixture", setup(builder) {
      builder.onResolve({ filter: /^cloudflare:sockets$/ }, () => ({ path:"fixture", namespace:"mail" }));
      builder.onLoad({ filter: /.*/, namespace:"mail" }, () => ({ contents: socket }));
    } }],
  });
  const catalog = await build({
    stdin: { resolveDir: fileURLToPath(new URL("../", import.meta.url)), contents: `
      import { PublicLaunchpad } from "./src/public.ts";
      export class TestCatalog extends PublicLaunchpad {
        async fetch(request) {
          if (request.url !== "https://fixture.test/events") return super.fetch(request);
          const {sql} = this.accounts.namespaces;
          return Response.json(sql("SELECT id,ref,kind,classification,actor,recipient FROM notification_events"));
        }
      }
      export default { fetch() { return new Response(null,{status:404}); } };` },
    bundle:true, format:"esm", write:false, external:["node:*","cloudflare:*"],
  });
  const options = { cf: {}, workers: [{
    name: "id-mail-intake", compatibilityDate:"2026-10-01", compatibilityFlags:["nodejs_compat"],
    modules:[{ type:"ESModule", path:"mail-test.mjs", contents:outputFiles[0].text }],
    durableObjects: { CATALOG: { className:"TestCatalog", scriptName:"id-launchpad", useSQLite:true },
      MAILBOXES: { className:"Mailbox", useSQLite:true } },
    r2Buckets: ["ORIGINALS", "RECOVERY"], bindings: config,
  }, {
    name: "id-launchpad", compatibilityDate:"2026-10-01", compatibilityFlags:["nodejs_compat"],
    modules:[{ type:"ESModule", path:"test-catalog.mjs", contents:catalog.outputFiles[0].text }],
    durableObjects: { STORE: { className:"TestCatalog", useSQLite:true } },
    bindings: {MAIL_RECEIPT_TOKEN:config.MAIL_RECEIPT_TOKEN},
  }] };
  const runtime = new Miniflare(convertV4MiniflareOptions ? convertV4MiniflareOptions(options) : options);
  t.after(() => runtime.dispose());
  await runtime.ready;
  assert.equal((await runtime.dispatchFetch("https://visitor.test/", { method:"POST", body: message })).status, 404);
  const relay = body => runtime.dispatchFetch("https://fixture.test/relay", {method:"POST", body});
  assert.equal((await relay("codes@agents.security.cab")).status,403);
  assert.equal((await relay("dmca-com+tag@agents.security.cab")).status,403);
  for (const _attempt of [1,2]) {
    assert.equal((await relay(routes[0].relay)).status,204);
    const rows = await (await runtime.dispatchFetch("https://fixture.test/events")).json();
    assert.equal(rows.length,2); // Only the first mailbox, both folders.
  }
  // Simulate a failed second forward. Cron recovers it without duplicating the first.
  for (let i = 0; i < 2; i++) {
    const tick = await runtime.dispatchFetch("https://fixture.test/tick");
    assert.equal(tick.status, 204, await tick.text());
    const rows = await (await runtime.dispatchFetch("https://fixture.test/events")).json();
    assert.equal(rows.length, 4);
    assert.equal(new Set(rows.map(r => r.ref)).size, 4);
    assert.ok(rows.every(r => r.kind === "dmca-email" && r.classification === "private" && !r.actor && !r.recipient));
    assert.doesNotMatch(JSON.stringify(rows), /public visitor|duplicate|unrelated|Junk|INBOX/);
  }
  for (const name of ["ORIGINALS","RECOVERY"]) {
    const bucket = await runtime.getR2Bucket(name, "id-mail-intake");
    const {objects} = await bucket.list();
    const keys = objects.map(o => o.key);
    assert.equal(keys.length, 12);
    for (const key of keys.filter(k => k.endsWith("/raw/0"))) assert.equal(await (await bucket.get(key)).text(), message);
    const manifests = await Promise.all(keys.filter(k => k.endsWith("/manifest/v1")).map(async k => (await bucket.get(k)).json()));
    const { address, ref } = manifests[0];
    const read = (part, actor = "u-" + "a".repeat(64)) =>
      runtime.dispatchFetch("https://fixture.test/evidence", {
        method:"POST", body: JSON.stringify({address,ref,part,actor}),
      });
    assert.equal((await read(null,"u-" + "b".repeat(64))).status, 403);
    assert.deepEqual(await (await read("summary")).json(),
      {bytes:message.length, parts:1, extraction:"complete", ambiguous:false});
    const original = await read(null);
    assert.equal(original.headers.get("content-disposition"), "attachment");
    assert.equal(await original.text(), message);
    assert.equal(await (await read(0)).text(), "Sent by a public visitor.");
    assert.deepEqual(manifests.map(m => [m.address,m.folder]).sort(),
      addresses.flatMap(a => [[a,"INBOX"],[a,"Junk"]]).sort());
  }
});

test("offline: private deployment schema resolves the real entrypoint with no public trigger or inbox credentials in source", async () => {
  // Oracle: the parser from the pinned cf package validates locally. No
  // version creation, authentication, network access or provider needed.
  const { loadAndParseConfig } = await import("@cloudflare/config");
  const path = fileURLToPath(new URL("../mail-private/cloudflare.config.ts",import.meta.url));
  const { config: { worker } } = await loadAndParseConfig(path,{});
  assert.equal(worker.entrypoint,fileURLToPath(new URL("../src/mail/worker.mjs",import.meta.url)));
  assert.equal(worker.name,"id-mail-intake");
  assert.equal(worker.workersDev,false);
  assert.equal(worker.previewUrls,false);
  assert.deepEqual(worker.domains,[]);
  assert.deepEqual(worker.triggers,[]);
  assert.deepEqual(worker.env.MAIL_ENABLED,{type:"text",value:"off"});
  assert.deepEqual(worker.env.CATALOG,{type:"durable-object",worker:"id-launchpad",exportName:"PublicLaunchpad"});
  assert.deepEqual(worker.env.MAILBOXES,{type:"durable-object",worker:worker.name,exportName:"Mailbox"});
  assert.equal(worker.exports.Mailbox.storage,"sqlite");
  for (const key of ["MAIL_POLICY","MAIL_TODAY","MAIL_COM","MAIL_RECEIPT_TOKEN","MAIL_REVIEW_ACTORS"])
    assert.deepEqual(worker.env[key],{type:"secret"});
  assert.notEqual(worker.env.ORIGINALS.name,worker.env.RECOVERY.name);
  const buildResult = await build({entryPoints:[worker.entrypoint], bundle:true, format:"esm", write:false,
    external:["node:*","cloudflare:*"], metafile:true});
  assert.deepEqual(Object.values(buildResult.metafile.outputs)[0].exports.sort(),["Mailbox","default"]);
});
