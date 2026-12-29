import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { relayHosts } from "../player/club/iroh-relays.mjs";

const contractUrl = new URL(
  "../../id/contract/iroh-relay-ping-hosts.v1.json",
  import.meta.url,
);

test("relayHosts matches canonical iroh-relay-ping-hosts.v1.json contract", () => {
  const contract = JSON.parse(readFileSync(contractUrl, "utf8"));
  assert.equal(contract.schema, "iroh-relay-ping-hosts/v1");
  assert.ok(Array.isArray(contract.hosts) && contract.hosts.length > 0);
  assert.deepEqual([...relayHosts], contract.hosts);
});
