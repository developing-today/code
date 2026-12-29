import { Worker } from "node:worker_threads";
import { digest } from "../graph/pack.mjs";
import { captureDemo } from "../player/isolation/release-demo.mjs";
import { decideRocReview, readRocReviews } from "../scripts/roc-review-ledger.mjs";
import { reviewPrebuiltRoc, reviewRocEntry } from "../scripts/roc-submission.mjs";
import { setup } from "./roc-submission-fixture.mjs";
import { signIn } from "./roc-supervisor-connected.mjs";

export const graph = text => digest(new TextEncoder().encode(text));

export function runtime(authority, pins) {
  return {
    authority, pins, status: () => "active", budget: { source: "private-review", timeMs: 15000 },
    createWorker() {
      const thread = new Worker(new URL("./isolation-worker.mjs", import.meta.url), { workerData: {} });
      const adapter = { terminate: () => thread.terminate(), postMessage: (...args) => thread.postMessage(...args) };
      thread.on("message", data => adapter.onmessage({ data }));
      thread.on("error", err => adapter.onerror(err));
      return adapter;
    },
  };
}

export function listing(namespace, version = "2") {
  return { namespace, name: "checklist", shards: 1, kind: "app", description: "Keep a checklist",
    version, primaryGenre: "productivity", platforms: ["Web"], topology: "local" };
}

export async function reviewFixture(t, { first = false, group = false, services = [], large = false,
  route, priv, filename, keys } = {}) {
  const f = await setup(t, { first, group, filename, keys });
  const { host, upload, accounts, service, admission, publisher } = f;
  const reviewer = await signIn(accounts);
  const outsider = await signIn(accounts);
  const post = (request = upload()) => new Request(host.origin, {
    method: "POST", headers: { origin: host.origin, cookie: request.headers.get("cookie") },
  });
  if (large) service.budget.outputBytes = 2 << 20;
  const bytes = large ? new Uint8Array(f.wasm.length + (1 << 20) + 4) : f.wasm;
  if (large) {
    bytes.set(f.wasm);
    bytes.set([0, 128, 128, 64, 0], f.wasm.length);
    f.limits({ storageBytes: 4 << 20 });
  }
  const built = await f.warm(bytes);
  async function sign(changes) {
    const { app, publisher, abi, schema, buildSha256, expires, libraries, priv: effects } = JSON.parse(built.record);
    const record = JSON.stringify({ app, publisher, abi, schema, buildSha256, expires, libraries, route,
      approval: "a".repeat(64), priv: priv ?? effects, ...changes });
    const signature = new Uint8Array(await crypto.subtle.sign("Ed25519", admission.privateKey,
      new TextEncoder().encode(record)));
    return { record, signature, bytes, artifact: built.artifact };
  }
  const packet = route ? await sign() : built;
  host.runtime = runtime(admission.publicKey, service.pins);
  const { object } = await captureDemo(packet, host.runtime, { seed: "13",
    actions: [{ op: "input", participant: 1, text: "add one Milk" }] });
  host.review = { services, demos: [object.id], ...(!first && { listing: listing(publisher) }) };
  host.readPrebuilt = () => packet;
  host.readDemo = id => id === object.id ? object.bytes : undefined;
  host.reviewer = who => who === reviewer.reader;
  const stage = () => route ? reviewPrebuiltRoc(post(), host) : reviewRocEntry(upload(), host);
  const rows = (request = post()) => readRocReviews(request, host);
  const decide = (id, state, reason, request = post(reviewer.request)) =>
    decideRocReview(request, host, id, state, reason);
  return { ...f, post, stage, rows, decide, packet, sign, reviewer, outsider };
}
