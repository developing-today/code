# Global namespace registry (#32497)

The global directory records which home currently attests each public claim.
A server can discover two homes claiming the same spelling even before it
recognizes either as a mirror. A registration confers no permission to
publish, transfer, delegate or edit. Bare strings still resolve locally.
Qualified references and exact graph IDs identify a specific candidate.

This implementation is a private protocol adapter. It opens no route and
exports no catalog automatically. It does not enroll a live operator or
ship a key. Operators and homes must opt into the same registry.

## Trust and governance

Developing Today operates the registry with multiple independent operator
keys. Configure `GlobalRegistry(authority, {registry, operators, threshold,
normalize})` using a dedicated transactional SQLite catalog, a trusted
registry graph ID, the operator public keys, the threshold and the shared
#32490 normalizer. These pins come from trusted deployment configuration.
An entry cannot supply them. The reference profile accepts 2–32 distinct
keys and requires at least two signatures. The default threshold is two.
Every admission, renewal, change and withdrawal requires a quorum.

The first opening persists the graph ID of
`{schema:"id.namespace.governance/v1",registry,operators,threshold}` with
the keys sorted lexicographically. Later openings must match. Provision
a new registry ID and redistribute pins for a changed roster or threshold.
A client can withdraw its trust in a home or registry immediately. A
registry approval never overrides the receiving server's own home pins.

Each operator independently checks the expected home key and claim,
current state and eligibility before signing. Operators should compare
against a trusted source for that home, including ownership changes and
withdrawals. The home attests its current ownership era. The original
signed claim proves issuance, while later control events remain auditable
at the home. The directory does not replay a remote control log.

## Records and signatures

Use UTF-8 JSON serialized as by `JSON.stringify`, with the field order
shown and no extra fields. For each signature concatenate the domain,
one LF byte and the serialized record. Keys are raw Ed25519 public keys
in lowercase hex, signatures are 128 lowercase hex characters. Each
graph ID below is `graphRecord(record).id`, the standard graph file
descriptor ID. The signed objects are bounded, copied and frozen before
asynchronous verification.

1. The home emits `{home,genesis,claim,current,signature}`. The genesis
   and original signed provenance record are the #32488 or #32490
   records. The home signs `current` under `id.namespace.home/v1`.
   Its exact shape is
   `{schema,registry,home,namespace,proof,owner,era,raw,normalized,classification,claimClass,sequence,previous,issued,expires,active}`.
   The schema equals the signature domain. The home key must match the
   genesis and receipt issuer. The namespace and proof are the graph IDs
   of the genesis and claim respectively. Both classifications must be
   public. The original receipt's timestamp cannot postdate issuance.
2. Each operator calls `approveHome(privateKey, operator, entry)` to
   produce `{operator,signature}`. The operator signs
   `{registry,home,registration,operator}` under
   `id.namespace.approval/v1`. Here `registration` is the graph ID of
   `{schema:"id.namespace.registration/v1",entry}`. Approval is scoped
   to this registry, home and exact signed statement.
3. The registry checks every vote, refusing unknown or repeated keys,
   and sorts approvals by operator key. `submit(entry, approvals)`
   commits and returns `{id,entry,approvals}`. Its ID commits to
   `{schema:"id.namespace.global/v1",entry,approvals}`. Save that ID as
   the predecessor for the next statement.

## Publication and renewal

Use `registerLocal(authority, {registry, namespace, normalize, sequence,
previous, expires, active})` to produce an entry through the local home
signer. The private key stays inside the authority. The exporter checks the
public live projection before and after signing. It rejects a fully frozen
or released spelling for active publication. A withdrawal can use the
original spelling if the live spelling is already gone. Independent homes
can implement the same encoding using `signHome`. Use `verifyHome` with
independently pinned registry and home IDs to verify a statement. This
check alone does not establish the current registry head.

Raw and normalized strings each have a 256-byte limit. Primary aliases
retain their original spelling and genesis across account consolidation.
A named claim can move to an account or a group. A change of owner needs
a new era. A verification badge can appear only for the original verified
spelling and era. A home may have at most one active registration per
normalized spelling. Different homes may use that spelling concurrently.

Start at sequence 1 with `previous: null` and `active: true`. Advance
exactly one sequence per commit, keeping the same home and original proof.
Use integer Unix milliseconds for issuance and expiry. Issuance cannot
move backward. The reference profile limits a statement to 30 days, valid
from issuance through the instant before expiry. Publish a new statement
to renew, change, or withdraw a listing. The newest statement supersedes
all older ones even after its own expiry. Withdrawal uses `active: false`.
The catalog retains history, including expired and withdrawn entries.
Expiry affects directory recognition only. It never releases a local name.

## Discovery and recognition

`discover(raw)` returns independently verified active proofs in stable
home and namespace order. A damaged proof fails closed. Consumers can
pass an entry and proof to `recognize(entry, proof)` to verify signatures
and current status again. Mirrors use the synchronous `current(id)` check
inside their final transaction and on later reads. It compares stored
proof bytes, graph ID, indexed fields and freshness against the latest
committed entry. SQLite is trusted for the append-only ordering of the
catalog. A restored deployment needs a complete up-to-date catalog.

The receiving catalog decides which homes to mirror read-only. #32463
ranks recognized candidates and preserves their separate IDs and
provenance. Directory ordering carries no ranking weight. No registry
lookup or collision can replace a local claim.
