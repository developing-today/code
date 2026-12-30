import { MessageChannel } from "node:worker_threads";
import { openConnectedRelease } from "../player/isolation/release-client.mjs";
import { admitPublisherApp } from "../src/payments/private-app-session.mjs";

export async function publisherApp(t, f, options) {
  const host = f.runtimeHost ?? f.host;
  const result = await admitPublisherApp(f.query, {
    request: f.request, accounts: f.accounts, publication: host, admission: f.trusted,
    readers: { storage: f.db, home: host.home, authority: host.authority, pins: host.pins,
      archive: f.archive, policy: f.policy },
    ...options,
  });
  t.after(result.disconnect);
  return result;
}

export async function openApp(t, f, publisher, request = f.request, signal) {
  const { port1, port2 } = new MessageChannel();
  const service = publisher.serve(port1, request, signal);
  t.after(() => { service.disconnect(); port2.close(); });
  const release = await openConnectedRelease(port2, f.query, f.runtime);
  t.after(release.disconnect);
  return { service, release };
}
