// Private workerd fixture. The R2 inventory consists only of files and
// upload packets independently cleared for the receiving test host.
import { serveBatch } from "../graph/batch.mjs";
import { orderedPeer } from "../src/ordered-peer.mjs";

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    const channel = request.headers.get("x-test-channel") === env.CHANNEL;
    const current = () => channel && !request.signal.aborted;
    const authorize = row => current() && typeof row.args.ref === "string";
    async function resolve({ ref }) {
      const head = await env.MEMBERS.head(ref);
      if (!head) return { status: "not-held" };
      return { status: "ok", object: ref, file: JSON.parse(head.customMetadata.file) };
    }
    async function source({ object }) {
      return new Uint8Array(await (await env.MEMBERS.get(object)).arrayBuffer());
    }
    if (path === "/ordered") return orderedPeer({
      node: "sender", policy: "approved", session: () => channel ? { node: "receiver", current } : null,
      authorize: (_, row) => authorize(row),
      resolve: (_, args) => resolve(args), source: (_, row) => source(row),
    })(request);
    // The scalar ABI has a 44 KiB answer ceiling. Larger release members
    // use the same checked batch protocol with a host-side byte budget.
    if (!current() || path !== "/batch" || request.method !== "POST") return new Response(null, { status: 403 });
    const { batch, path: route } = await request.json();
    if (route.visited.join(",") !== "receiver" || route.left !== 0 || batch.items.length !== 1)
      return new Response(null, { status: 403 });
    return serveBatch(batch, { policy: "approved", authorize, resolve, source,
      signal: request.signal, budget: { effects: 1, maxObjectBytes: 2 << 20, inFlightBytes: 2 << 20,
        bandwidthBytes: 3 << 20, outputBytes: 2 << 20 } });
  },
};
