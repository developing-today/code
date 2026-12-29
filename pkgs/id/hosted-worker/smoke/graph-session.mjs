// Private acceptance only. Use the same native client and hosted receiver
// as a provisioned session, with temporary callers and a local TLS gateway.
import assert from "node:assert/strict";
import { hostedGraphReplica } from "../scripts/graph-replica.mjs";
import { graphGateway } from "./graph-gateway.mjs";

export async function hostedReplica(editorOrigin, memberKeys) {
  const site = await graphGateway(editorOrigin, memberKeys);
  const { host, origin, ca, callers, paths } = site;
  const lifetime = new AbortController();
  const members = callers.map(() => new AbortController());
  return {
    async issue(sender, pair) {
      const connect = hostedGraphReplica({ origin, editorOrigin, ca, issue: async () => ({
        bearer: callers[sender], pair: await host.issue(sender, pair),
        target: pair.target, presence: pair.presence,
        signal: members[sender].signal, current: () => !members[sender].signal.aborted,
      }) });
      return connect(lifetime.signal);
    },
    async suspend(sender) {
      // Only the authoritative registry changes. Neither the browser nor
      // the replica gets a local disconnect or cancellation instruction.
      assert.equal((await host.counts()).active[sender], 2);
      await host.setAccount(sender, "suspended");
      assert.equal(await host.revalidate(sender), 1);
      assert.equal((await host.counts()).active[sender], 0);
    },
    async resume(sender) {
      await host.setAccount(sender, "active");
      assert.equal(await host.revalidate(sender), 0);
    },
    async checkNode(sender, joins) {
      const counts = await host.counts();
      assert.equal(counts.opened[sender], joins * 2);
      assert.equal(counts.opened[1 - sender], 0);
      assert.equal(counts.active[sender], 2);
      assert.equal(counts.pending, 0);
      assert.equal(counts.received, joins * 2);
      assert.equal(paths.length, joins * 2);
      for (const channel of ["control", "data"])
        assert.equal(paths.filter(path => path === "/ws/graph/" + channel).length, joins);
      return counts.received;
    },
    async withdraw(sender) {
      // Require the receiver to close its own sockets before client cleanup.
      await host.withdraw(sender);
      const { active } = await host.counts();
      assert.equal(active[sender], 0);
      assert.equal(active[1 - sender], 2);
    },
    async check() {
      const counts = await host.counts();
      assert.deepEqual(counts.opened, [4, 6]);
      assert.equal(counts.received, 10);
      assert.equal(counts.pending, 0);
      assert.deepEqual(counts.active, [0, 0]);
      assert.equal(paths.length, 10);
      for (const channel of ["control", "data"])
        assert.equal(paths.filter(path => path === "/ws/graph/" + channel).length, 5);
      console.log("Hosted workerd accepted paired native TLS upgrades", counts.opened);
    },
    async close() {
      lifetime.abort();
      for (const member of members) member.abort();
      await site.close();
    },
  };
}
