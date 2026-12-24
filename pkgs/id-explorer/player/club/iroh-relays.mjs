// Slots 0–3 preserve invitations for n0 production hosts listed in iroh v1.2.0 iroh/src/defaults.rs.
// https://github.com/n0-computer/iroh/blob/v1.2.0/iroh/src/defaults.rs
// Canonical source: pkgs/id/contract/iroh-relay-ping-hosts.v1.json
// Keep this array literal browser-safe (copied directly without a build step);
// parity is verified by test/iroh-relays.test.mjs and check-android-shell.sh.
// Specify them explicitly. No lookup, address publishing or URL from a guest.
export const relayHosts = Object.freeze([
  "use1-1.relay.n0.iroh.link",
  "usw1-1.relay.n0.iroh.link",
  "euc1-1.relay.n0.iroh.link",
  "aps1-1.relay.n0.iroh.link",
  "relay.security.cab",
]);
