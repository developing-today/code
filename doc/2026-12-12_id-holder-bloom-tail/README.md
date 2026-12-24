# Holder discovery: compact tails without changing v1 semantics

This is a compatibility design for #22340 (IDEA-0282), not a deployed wire
revision. The current public-world announcement carries up to 256 exact hashes
and optional per-hash range summaries. If truncated, omitted holdings are not
treated as absent; the existing rendezvous query remains how a reader gets
exact holdings beyond the prefix. A complete announcement keeps its existing
replacement behavior for that endpoint and world.

## Decision

Do not overload `truncated` or put filter bits in the v1 hash vector. A Bloom
filter may be useful as an optional lookup hint in an explicitly negotiated
revision. Legacy peers must continue to get the current exact prefix and
rendezvous behavior. An upgraded reader must be able to ignore a missing,
unsupported or invalid hint and make the same exact query.

A matching hint can prioritize a rendezvous request. It is not an exact holder
record, range claim, permission, or proof of possession. Do not insert a hash
into the provider table, delete a previously known holding, or make content
unfetchable solely because of a hint. Updates and withdrawals must continue
through the existing exact and staleness paths. This is for the same public
worlds and scope only: a probabilistic summary of private holdings is not a
privacy boundary.

## Size tradeoff

For an ideal filter sized for `n` entries and false-positive probability `p`,
the usual estimate is `ceil(-n * ln(p) / (ln(2)^2 * 8))` bytes of bits alone.
At 1%, 1,000 entries need about 1,199 bytes, 5,000 need 5,991 bytes, and 10,000
need 11,982 bytes. The current maximum of 256 exact 32-byte hashes uses 8,192
raw hash bytes, before framing or ranges. The hint is smaller than sending an
entire large set, not necessarily smaller than today's bounded prefix. Compare
serialized bytes and exact-query volume before choosing a budget or format.
These are calculations, not measurements of real announcements.

## Verification before implementation

- Pin the current v1 decode, exact prefix cap, world isolation, expiry and
  truncated-versus-complete replacement behavior.
- Match the same authoritative fetch results with hint absent, unsupported,
  false-positive, or stale. A mixed-version peer without the hint must still
  find holdings via rendezvous. No private-world advertisements.
- Measure total serialized bytes and rendezvous requests for representative
  public workloads before setting a size cap or enabling the new revision.

The existing v1 regressions can run independently on Fleet:

```sh
cd pkgs/id && cargo test --locked -p id-core --lib holders::tests
```
