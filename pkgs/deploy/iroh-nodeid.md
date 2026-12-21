# Host iroh NodeId: custody and registry binding (#14719)

This page is the lifecycle contract for a fleet host's iroh NodeId: how it
is issued, where its public half is recorded, and what rotation, loss and
decommission do. It covers work item 2b of the fleet transport & pooling
design (#13752, §2.2/§2.5). The relay (`iroh-relay.nix`) and discovery
(`iroh-dns-server.nix`) configs beside this file are the loopback-only
service slices; activation under real zones and the 2a pilot (#14718) are
separate work.

## The rule

A host's iroh NodeId is a host key. Its private key is held in the
machine-local host-key custody class of the fleet secrets model (#9158),
the same class as the host's other leaf keys. No parallel class exists for
iroh. Only the public NodeId is ever written down, and only in that host's
`transports` offer in `doc/fleet-machine-registry.yaml`, bound to the
host's registry identity (its record `id`).

What the machine-local class means here:

- **Generated on the host.** The key is created by the host that will use
  it, with the iroh generator (#9162). It is never generated elsewhere and
  copied in.
- **Never exported, escrowed or replicated.** No broker, backup, vault,
  repo, issue or queue item holds the private key, and no other host has a
  copy. The secrets broker names no credential for it: the iroh offer's
  `credentials` list is empty because iroh authenticates by the NodeId
  itself.
- **Fail-closed.** Losing the key is not recovered from a copy. Loss means
  a new key and a new NodeId (see below).

## Issuance

1. The host generates its key in place, in the machine-local class.
2. The operator reads the NodeId from the running node, which reports its
   public key. Never read it from the key file: the private key is also
   32 bytes and has the same shape, so a key read from disk could be the
   wrong half.
3. A reviewed edit adds one `iroh` offer to that host's record:

   ```yaml
   transports:
     - name: iroh
       kind: iroh
       endpoint:
         node_id: <64 lowercase hex, as the node prints it>
         relay: https://<our relay> # optional; our self-hosted relay
       credentials: []
   ```

4. Enrollment lists the offer name for the agent classes that may use it.

## Rotation

Rotation is a new key, not a change to the old one. The host generates a
new key in place, the reviewed edit replaces the `node_id` in the same
offer, and the old key is destroyed on the host. Peers that pinned the old
NodeId stop reaching the host, which is the intended effect.

## Lost key

Treat loss exactly like rotation: generate a new key on the host, publish
the new NodeId in the same offer, and nothing else changes. There is no
restore path, by design.

## Decommission

Decommissioning a host retires its registry identity and its iroh offer
together, so it is one revocation:

- the record's `state` becomes `retired` (ids are never reused);
- the `iroh` offer is removed in the same edit, and the validator rejects
  a `retired` record that still carries one;
- the private key is destroyed on the host as part of the wipe.

Because a NodeId may appear in only one record, a retired host's NodeId
cannot be quietly reattached to another identity.

## What the validator enforces

`scripts/validate-fleet-machine-registry.py` checks the parts of this
contract that the registry can see:

- an `iroh` endpoint's `node_id` is a public NodeId in display form: 64
  lowercase hex characters, or the 52-character z-base-32 form that pkarr
  and the DNS plane use;
- an `iroh` endpoint carries only `node_id` and an optional `relay`;
- an `iroh` offer names no credentials;
- a record has at most one `iroh` offer, so one NodeId per host identity;
- a NodeId appears in at most one record across the registry;
- a `retired` record carries no `iroh` offer.

The registry cannot tell a public key from a private key of the same
length. That half of the contract is the issuance step above: the NodeId
comes from the running node, never from the key file.

The production registry carries no `iroh` offer yet. One is added when a
host joins the pilot, by the reviewed edit described under Issuance.
