# Transfer threshold policy

The private [policy module](../graph/transfer-policy.mjs) resolves the
#32476 threshold settings. It makes no delivery decision. Authorization,
classification, owner rights, capability limits and resource budgets
remain independent mandatory checks. A preference or policy version
confers no permission to read, share, cache or transmit any item.

## Settings

| Key                  | Unit and interpretation                                         | Starting value | Tighter host limit |
| -------------------- | --------------------------------------------------------------- | -------------- | ------------------ |
| `cover`              | Minimum reusable bundle coverage of the miss set                | 0.80           | Higher             |
| `waste`              | Maximum reused bundle waste fraction                            | 0.35           | Lower              |
| `diff`               | Exclusive upper bound on differing bytes divided by object size | 0.70           | Lower              |
| `smallBatch`         | Inclusive upper bound on the small miss count                   | 8              | Lower              |
| `flatBytes`          | Upper byte limit for flat objects                               | Unset          | Lower              |
| `assemblyFloorBytes` | Minimum total miss bytes for assembly                           | Unset          | Higher             |
| `loadVeto`           | Server load fraction for an assembly veto                       | Unset          | Lower              |

Fractions are finite numbers from zero to one. Counts and bytes are
nonnegative safe integers. An absent optional threshold resolves to
`null`. Never interpret that as a measured zero. A configured zero is
a real value. The policy does not assign any fixed default to the last
three settings.

## Resolution and verification

The host obtains app, host and user preferences from their respective
authenticated sources. Each layer has a bounded opaque label, a nonempty
subset of settings and an optional metering evidence digest. Keep labels
free of private identifiers. Never accept the combined options or
trusted callbacks from an app.

```js
const policy = resolveTransferPolicy({
  app: { label: "release", settings: { smallBatch: 6 } },
  host: { label: "region", settings: { smallBatch: 7 } },
  user: { label: "local", settings: { smallBatch: 4 } },
});
```

The first available value per key wins in user, host, app, default order.
The example selects four. An independently supplied `ceilings` map can
only tighten a selected value, or configure an unset threshold with
evidence. A limit that already holds preserves the original winner.
Each limit has a label, a value and a reason of `safety` or
`classification`. No ordinary preference qualifies for the exception.

The host passes a separate authority object to resolution and verification.
Its checks receive a frozen object with `level`, `label`, `reason`, `knob`,
`value` and the applicable `evidence`. Both callbacks must return a
synchronous boolean. Only explicit approval succeeds.

- `allowCeiling` verifies each host limit against its actual safety or
  classification policy. A reason string alone cannot override a user.
- `acceptEvidence` validates a 64-character lowercase hexadecimal
  commitment to trusted #32474 measurements for the exact setting.
  Every configured optional threshold requires evidence. A level's
  evidence covers each setting it supplies, including shadowed values.

The frozen record contains the schema, normalized levels and limits,
effective settings and per-key provenance. Its version is lowercase
BLAKE3-256 over the UTF-8 JSON of those fields in schema order, excluding
the version itself. Keep the record in scoped storage. Record only its
version as the policy field of a transfer observation.

Before use, call `verifyTransferPolicy(record, expectedVersion, authority)`
with a version pinned independently by the host. Use the returned frozen
record. Verification reconstructs every field, checks the pin and
rechecks current authorizations. A digest by itself establishes neither
the origin of the preferences nor the right to use them.

## Verification on Fleet

Run `node --test test/graph-transfer-policy.test.mjs` from
`pkgs/id-explorer`. The tests cover all 4,096 presence masks for the
four starting thresholds across three levels, both permitted host
exceptions, evidence withdrawal, version changes and forged records.
Cache retention, offline installation and strategy selection are outside
this module.
