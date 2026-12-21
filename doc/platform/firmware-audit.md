# Offline firmware/settings audit

This is a bounded software slice of #1081 / #1102. It compares **explicit**
JSON baselines with previously captured evidence, without contacting hardware,
changing firmware/settings, discovering addresses, or scheduling anything.
It does not complete the live collection, baseline definition, application,
or end-to-end KVM acceptance in #1099–#1102.

## Run

```bash
python3 -I scripts/firmware_audit.py \
  --baseline scripts/tests/fixtures/firmware_audit/baseline.json \
  --captures scripts/tests/fixtures/firmware_audit/captures.json
```

Those fixtures are **synthetic**, not an approved baseline for any real machine.
The entire command line is `--baseline FILE --captures FILE`, plus `-h/--help`.
Options accept either `--option=value` or `--option value`. Unknown flags,
abbreviations and stray arguments fail before input files are opened.
The script uses only the Python standard library.

Exit codes:

- **0:** every finding is `match` or `named-exception`.
- **1:** at least one finding is `drift` or `missing-evidence`.
- **2:** usage, unreadable files, malformed JSON, or invalid configuration.
  Diagnostics go to stderr; no partial report is emitted.

Stdout on exits 0/1 is a JSON object with `schema_version`, `compliant`, and
`findings`. Every finding names `machine`, `field`, `expected`, `observed`,
and `status`; adverse findings and named exceptions also have `reason`.
Order is deterministic by hostname and selected field, with screenshots last.

## Input contract (version 1)

Both roots contain exactly `schema_version: 1` and a `machines` array. Hostnames
are unique, nonblank, unpadded strings; capture hosts must be selected in the
baseline. The baseline must select at least one machine. A missing capture
machine produces missing-evidence findings, not a vacuous pass.

A baseline machine contains `hostname`, `expected`, and optional `exceptions`.
`expected` explicitly selects:

- `system.bios.version`: a nonblank version string.
- `system.bmc.firmware_version`: a nonblank version string.
- At least one `settings.NAME` field. NAME uses letters, digits, underscores
  or hyphens (no nested setting paths). Select **every** setting your audit
  intends to verify; unselected settings are not audited.

Settings values are strings, booleans, finite numbers, or nonempty lists of
these scalar values. Nulls, blank strings, empty lists, or lists containing
absent values are not valid baseline/exception values. `false` and `0` are
known values. Equality is exact and type-sensitive, including list order:
`false`, `0`, `0.0`, and `"0"` are distinct. Versions are compared as strings,
not ordered or normalized. No target version/value is inferred.

Each exception contains exactly `field`, `value`, and nonblank `reason`.
It belongs to that machine and selected field only; at most one per field.
Only an observed value exactly equal to the exception value is accepted as a
`named-exception`. An exception **cannot excuse absent evidence**. The baseline
value takes precedence when the observed value already matches it.

A capture machine contains `hostname`, a nested `system` object with `bios`
and `bmc` objects, a `settings` object, and `screenshots`. Firmware fields
align with hardware-doc's `machines/inventory-record.schema.json`; this tool
is not a validator for that entire inventory schema. Additional capture
metadata and unselected settings are ignored. Missing/null containers or
values are missing evidence; malformed selected-field containers/types are
configuration errors. A present BIOS/BMC version must be a string.

`screenshots` must be an array of nonblank reference strings. Missing/null,
empty arrays, or blank members produce missing evidence; wrong types are
configuration errors. **References are assertions, not content verification**:
this tool does not open files/URLs, prove captures are fresh, inspect screenshot
contents, associate each setting with a screen, or verify checksums. An
operator must independently establish those facts. A reference is mandatory
per machine even when selected settings have named exceptions.

Duplicate JSON keys, duplicate machines/exceptions, unknown baseline keys,
unsupported schema versions/selected paths, and non-finite selected values
are rejected rather than silently accepted.

## Verification and remaining work

```bash
python3 -I -m unittest discover -s scripts/tests -p 'test_firmware_audit.py' -v
```

Tests name their oracles: synthetic golden fixtures, a generated decision
table, coverage/order invariants, and fail-closed CLI/configuration checks.
Run through Fleet remote execution/CI per repository policy.

Real machine records belong in the separate `developing-today/hardware-doc`
repository (`doc/hardware` is only a symlink). #1099 still needs powered,
KVM-reachable machines and real captures. #1100 must derive the approved
baseline from that evidence. #1102 still needs hardware-specific KVM capture,
actual screenshot interpretation, filing of live reports, and a deliberate
live drift test. This offline report cannot substitute for those deliverables.
