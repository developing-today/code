# Delegated namespace writes

The private catalog checks signed actions against the namespace genesis,
the current owner and the ownership era. The primary or named server
receipt is the initial era. A group principal is one group graph ID.
A trusted group resolver verifies the group-owned root and membership
record before returning it. Individual members sign as themselves.
Neither a co-owner array nor a group ID in the signer field is valid.

## Authority boundary

Compose `NamespaceDelegates(authority, trust)` with the same SQLite
catalog as `NamespaceAuthority`. The synchronous trust adapter supplies
the active Ed25519 public key for a verified account, the actor's read
ceiling, and a target existence check that also checks its eligibility
at the requested classification. For group roots it also supplies
`group(namespace)` and `membership(group, actor, operation, namespace, era)`.
The latter returns the verified membership record ID for this action.
An absent or changed membership proof blocks new uses of the old mandate.
These are private projections of verified records. A request cannot set
these values. The account root always takes precedence over group data.

## Grant and revocation

Use `namespaceArea` for namespace × segment prefix × time interval,
recipient and role. Creation fills an omitted expiry with 30 days.
Signing commits to the resulting explicit end and remaining depth.
Verification never supplies missing fields. The depth ceiling is the same
64 as in id-grants. The default publish grant has no further delegation.
The manager default permits one step to publish. Admin defaults to two
steps for a manager and a publisher. Explicit attenuation can reduce them.

- Publish binds or moves a name within the prefix.
- Manage-delegates issues or revokes publish grants within that prefix.
- Admin can publish and manage grants. A child grant must narrow depth
  and cannot widen the parent area or role.
- Ownership change and transfer have no representation in this algebra.

`signNamespaceAction` signs the exact event including actor, owner, era,
grant ID or null, nonce, time and operation. A delegated action names the
grant held by its signer. A grant ID commits to the actor signature, the
server's authorization receipt and the ordered ancestry. The catalog
verifies each ancestor and checks the live key, scope, revocation, time
and ownership again within the SQLite write transaction. The signature
of a valid user alone confers no namespace authority.

The append-only catalog retains previous versions, rebindings and
revocations. A replayed actor nonce fails. The host supplies the reader
ceiling to `history`, which pages newest first using the last sequence
number as an exclusive cursor. Revocation does not erase earlier records.
Existing public name routes are unchanged. No new public delegate endpoint,
group enrollment service or client-side authority is enabled here.
