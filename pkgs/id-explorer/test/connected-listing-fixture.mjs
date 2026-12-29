import { MessageChannel } from "node:worker_threads";
import { openConnectedRelease } from "../player/isolation/release-client.mjs";
import { PublisherAccounts } from "../src/identity.mjs";
import { serveAdmittedRelease, serveRelease } from "../src/release-service.mjs";
import { owner, setup, sha } from "./release-fixture.mjs";

export async function fixture(t, route = "reviewed", backing = false, owned) {
  const f = await setup(t, route, backing, owned);
  const { host, db, status } = f;
  const accounts = new PublisherAccounts(db);
  const request = new Request("https://id.test", { headers: { cookie: "__Host-launchpad=" + "a".repeat(64) } });
  const session = await accounts.session(request);
  db.sql.exec("INSERT INTO web_sessions VALUES(?,?,?)", session, owner, Date.now() + 60_000);
  const receipts = [], readers = [];
  const runtime = {
    reader: owner, home: host.home, authority: host.authority, pins: host.pins,
    budget: host.budget, createWorker: host.createWorker, observe: meter => receipts.push(meter),
  };
  const policy = {
    ceiling: host.ceiling, eligible: reader => reader === owner && status.eligible,
    sourceAllowed: (reader, id) => reader === owner && host.sourceAllowed(id),
    evidenceAllowed: reader => reader === owner,
  };
  const archive = {
    read(reader, id) {
      readers.push(reader);
      return { ...host.read(id), privateAnnotation: "archive-only" };
    },
    buildEvidence: (reader, id) => reader === owner ? host.buildEvidence(id) : null,
    admission: (reader, id) => reader === owner ? host.admission(id) : null,
    status: (reader, app, hash, signal, record) => reader === owner && app === f.app &&
      hash === sha(f.wasm.bytes) && record === status.packet.record && !signal.aborted ? "active" : "revoked",
  };
  function pair(options = {}) {
    const { port1, port2 } = new MessageChannel();
    const serve = Object.hasOwn(options, "appRelease") ? serveAdmittedRelease : serveRelease;
    const service = serve(port1, options.request ?? request, {
      storage: db, accounts, home: host.home, authority: host.authority,
      pins: host.pins, archive, policy, signal: options.signal,
    }, options.appRelease);
    t.after(() => { service.disconnect(); port2.close(); });
    return { service, server: port1, client: port2 };
  }
  async function open(options = {}) {
    const { service, server, client } = pair(options);
    const release = await openConnectedRelease(client, options.query ?? f.query, { ...runtime, ...options.runtime });
    t.after(release.disconnect);
    return { service, release, server, client };
  }
  return { ...f, runtime, session, accounts, request, policy, receipts, readers, archive, pair, open };
}
