# Server-canonical answers

`CanonicalNamespaces` is a private account-catalog service. The global
layer uses it when it explicitly chooses a server answer. An ordinary
ranking result cannot become server-canonical by setting a label.
The service adds no public routes.

## Ownership

After enrolling the server operator's primary account, construct
`new CanonicalNamespaces(authority, { operator, key, normalize, exists })`.
The host supplies all four inputs. Use the pinned namespace Unicode
normalizer, the account key resolver and a synchronous
`exists(target, "public")` check that verifies the actual object and
its eligibility for public release. Only a literal `true` passes.

The catalog installs one immutable root for each entry in
`RESERVED_NAMESPACES`, the same list that blocks user claims. The
separate reservations for graph ID and primary ID syntax confer no
operator ownership. Each genesis commits to the catalog signing home,
operator account and normalized reserved key. Restarts recheck the
stored bytes and ID. Changing the configured account or signing home
cannot silently replace those roots.

`namespace("qotd")` or `namespace(stableId)` supplies the namespace ID,
owner, permanent era, normalized key, genesis and home. These roots
stay outside user claims, group membership, transfers and disputes.
Only the enrolled operator can publish. A merged-away operator account
loses its write authority.

## Publication and audit

Use `signNamespaceAction` with the returned `namespace`, `owner` and
`era`. The era is the genesis ID. Set `actor` to the operator,
`grant` to null and `operation` to `publish`. The signed event also
contains `schema` (`id.namespace.action/v1`), a fresh UUIDv4 nonce,
the signing time in milliseconds, path, version and exact target.
An empty version denotes an unversioned binding.

`await catalog.commit(signed)` verifies the operator signature against
the active account key. The server countersigns the exact action,
public classification, actor key, time and empty delegation chain.
The catalog checks account eligibility, target availability, replay
and key validity again in the final SQLite transaction. Initial
bindings and repointings append to the same immutable action journal
as other namespace publications.

## Resolution and history

- `await catalog.resolve(key, path, ceiling, version?)` selects the
  highest numeric version and then the latest binding at that rank.
  A supplied version pins the rank. Save the returned target ID for
  content replay because a path at any rank can move.
- `await catalog.history(key, path, ceiling, before?)` returns up to 50
  records newest first. Pass the last sequence number as an exclusive
  cursor. Each record retains its original operator signature and
  authorization receipt, including across operator key rotations.

The read host supplies the ceiling. Reads verify both signatures
against the pinned home and the historical actor key it attested.
Every answer carries `via: "server-canonical"` and a trace identifying
that source, the operator, the home, the selection rule and the
binding ID. The label applies equally to stable IDs and spelling
lookups, version selections, publications and historical rows.
If the selected target becomes unavailable or loses public eligibility,
resolution fails. History keeps a labeled `withheld` cursor entry and
omits that target and its evidence.
