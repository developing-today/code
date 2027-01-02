# fleet cert

`fleet cert` (alias `fleet pki`) is the CLI over the library-first
`fleet-cert` PKI/X.509 API. It manages CA hierarchy material, leaf
certificates, chains, bundles and read-only inventory. The built surface is:

```text
fleet cert <group> <verb> [options]
fleet pki  <group> <verb> [options]

root       create | renew | rotate | replace | inspect | list | validate
issuer     create | renew | rotate | replace | inspect | list
leaf       issue | renew | rotate | inspect | list
ocsp       sign | inspect | test
revoke     leaf | issuer | root
crl        generate | inspect | verify
chain      build | test
bundle     inspect
format     convert | verify
inventory  list | show | search | audit
key        generate | inspect | import | export | escrow | restore | rotate
publish    plan | apply [--staging-dir <dir> | --to r2|git|both] | status | verify [--live] (live backends: #9164)
dns        plan | render | verify (offline CAA + TLSA/DANE change-sets)
batch      validate | plan | apply | status (reviewed, all-or-nothing)
trust      export | stage | ack | activate | retire | status | inspect | pin | verify | install-plan
profile    list | show | validate | scaffold
algorithms list | describe | benchmark | doctor
explain    [topic]
doctor
new-set | new-intermediate | new-leaf | renew-any | publish-now | completions   (sugar verbs, top-level)
new-root-bundle | cycle-intermediate | revoke-any | intermediate-for | ssh new |
make-bundle | package-leaf   (bundle sugar, 2027-01-02)
```

Use `fleet cert --help` for the usage summary, `fleet cert explain <topic>`
for a topic, and `fleet cert doctor` to distinguish implemented capabilities
from deferred ones. Unknown groups, verbs, options or malformed values are
usage errors (exit 2); operational, validation and policy failures exit 1.

## Common options and signing policy

| Option                                                     | Meaning                                                                                                                                                                                                                                           |
| ---------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `--json`                                                   | Emit one JSON value instead of text.                                                                                                                                                                                                              |
| `--not-before RFC3339`                                     | Set validity start; defaults to now.                                                                                                                                                                                                              |
| `--not-after RFC3339`                                      | Set an exact validity end; mutually exclusive with `--valid-for`.                                                                                                                                                                                 |
| `--valid-for DURATION`                                     | Set lifetime from not-before (for example `20y`, `90d`, or `15 years 7 days`).                                                                                                                                                                    |
| `--cross-not-after RFC3339` / `--cross-valid-for DURATION` | Root cross-certificate expiry (root create/renew/rotate, `new-set`, `renew-any`). Default cap: `min(root not-after, not-before + 15y)`; cross-certificates never clone a long root expiry, and an explicit value past the cap is refused (#9163). |

Signing never discovers keys from ambient locations. Root and issuer creation
must name their key destination/source explicitly; issuer creation also names
its root and root key directory, and leaf issuance names an issuer key
directory. Consult `fleet cert explain signer-source` for the exact rule.

## Group guide

- **`root`** creates, renews, rotates, replaces, inspects, lists and validates
  root sets, including their cross-signing graph.
- **`issuer`** creates, renews, rotates, replaces, inspects and lists issuer
  sets under a named root.
- **`leaf`** issues, renews, rotates, inspects and lists leaves for the
  built-in `server`, `client`, `saml-signing` and `oidc-signing` profiles.
- **`ocsp`** signs, inspects and tests RFC 6960 responses. Signing can use an
  issuer directly or a delegated `ocsp-responder` leaf.
- **`revoke`** revokes a `leaf`, `issuer` or `root`.
- **`crl`** generates, inspects and verifies certificate revocation lists for
  an issuer bundle.
- **`chain`** builds and tests signature-verified certificate paths under
  selected trust sets.
- **`bundle inspect`** verifies and reads a bundle manifest and its indexed
  artifacts.
- **`format`** converts and verifies certificate/key formats (PEM/DER,
  PKCS#12 identity archives, and public JWK for Ed25519 and P-256).
- **`inventory`** provides read-only `list`, `show`, `search` and `audit`
  across certificate bundles. Audit reports drift, missing/orphaned material
  and upcoming expiries; it exits 1 when expired material or drift is found.
- **`key`** generates, inspects, imports, exports, escrows, restores and rotates keys. Import
  takes an unencrypted PKCS#8 key (DER or PEM) and refuses it unless it loads
  under the named algorithm, before anything is written. Export is the
  public half only by default (SubjectPublicKeyInfo, PEM or DER). Private
  export (`export --private`) and `escrow` require `--recipient <age1pq...>`
  and write an age v1 encrypted file; they never write raw private key bytes.
  `restore` requires `--identity-file`, an explicit algorithm, and a new
  output path; the decrypted PKCS#8 key is validated before an owner-only
  file is created. Tests use synthetic keys and ephemeral post-quantum age
  identities only. Production root escrow remains behind the #9155 custody
  gate. Rotate mints a fresh successor key
  in a new owner-only file and leaves the previous key in place; retiring it
  is a separate, explicit step. Escrow and restore are not part of the
  production-root workflow until its gate is cleared.
- **`publish plan|apply|status|verify`** — `plan` and the local half operate
  offline on local publication mirrors. `apply --bundle <dir> --staging-dir <dir>` stages public artifacts;
  `status` takes those same two required flags plus optional `--json` and
  checks each public file against the bundle's SHA-256 and size manifest.
  Status never writes or creates an absent staging directory. It exits 0
  for in-sync, 1 for drift/error, 2 for usage; no positionals or output-file
  flags are accepted. JSON is the verification report
  (`bundle`, `published_dir`, `valid`, `checks`), not a publication receipt.
  Live publication landed 2026-12-14 (#25639; backends #9164, in the crate's
  `publish_live` module): `apply --bundle <dir> --to r2|git|both` publishes
  every public bundle artifact to the R2 bucket backing
  `pki.developing.today` and/or as one commit to the artifacts repo
  `developing-today/pki` (served at `pki.developing-today.com`); objects
  whose bytes already match the bundle manifest are left untouched, and a
  no-change git publish makes no commit. With `--to both` the git publish runs first — the artifacts repo is the authoritative publish source — and the R2 mirror second (#26589); if R2 fails after git succeeds, the error names the partial state and the safe retry (`publish apply --to both`). `verify --live` (also accepted by
  `status`) GETs every artifact from each live host (defaults
  `pki.developing.today`, `pki.developing-today.com`; `--hosts` overrides)
  and checks HTTP 200 (a redirect is a failure), the spec §24.7 content
  type, and a byte-exact SHA-256 match against the bundle manifest. Live
  credentials come from the environment only, by variable name:
  `FLEET_PKI_R2_ENDPOINT`, `FLEET_PKI_R2_ACCESS_KEY_ID` and
  `FLEET_PKI_R2_SECRET_ACCESS_KEY`, plus optional `FLEET_PKI_R2_BUCKET`
  (default `pki-artifacts`), `FLEET_PKI_REPO_URL` and
  `FLEET_PKI_REPO_BRANCH` (default `main`). The 2026-12-14 decision record
  superseded the #9155 gate for these backends; the remaining deferred
  publish verbs (`stage`, `check`, `commit`, `rollback`, `render`) stay
  production-gated.
- **`dns`** plans, renders and verifies offline CAA + TLSA/DANE change-sets.
- **`batch`** validates, plans, applies and reports status for reviewed,
  all-or-nothing batches.
- **`trust`** works over a root set: export, stage, ack, activate, retire,
  status, inspect, pin, verify and install-plan. It is documentation/output
  only; nothing installs trust.
- **`profile`** lists, shows, validates and scaffolds profiles.
- **`algorithms`** lists, describes, benchmarks and doctor-checks supported
  signature algorithms.
- **Sugar verbs** (`new-set`, `new-intermediate`, `new-leaf`, `renew-any`,
  `publish-now`, `completions`; landed 2026-12-15, #26162) are defaults-first
  top-level shortcuts: every field they set is also a flag on the group verbs
  above. `new-set` creates a root set plus the Base and Internal Web issuer
  sets in one run (`--name`, `--domain`, `--base`, `--algorithms`,
  `--custody`, `--escrow-recipient`, `--publish`). `new-intermediate
--set <name-or-dir>` adds an issuer set (default name `Base`; `--purpose`,
  `--custody`, `--publish`). `new-leaf --issuer <name-or-dir> --name <leaf>`
  issues a leaf (`--profile`, default `server`; repeat `--dns` for names;
  `--publish`). `renew-any --bundle <dir>` renews whatever kind of bundle the
  directory holds and refuses trust bundles; `--rotate` rotates instead.
  `publish-now --bundle <dir>` runs `publish apply --to both` and then
  `verify --live`, exiting 1 when live verification fails. `completions
<bash|zsh|fish>` prints the shell completion script.

Validity uses RFC 3339 instants and Gregorian calendar arithmetic. The crate
clamps issuer/leaf validity to the signer's validity window and records the
clamp as a manifest warning. Bundle manifests index artifacts with SHA-256;
tampering is rejected on load. See the [`fleet-cert` crate record](../library/crates.md#fleet-cert)
for supported algorithms, bundle layout, deferred verbs and crate-level test
evidence.

## Drive escrow environment variables

Age-encrypted escrow files (`<set>--<owner>--<stem>.pk8.age`; raw private keys never upload to Drive) land flat in the `pki-escrow` folder under the fleet Drive root (`upload_escrow_to_drive` in `fleet-cert/src/cli_sugar.rs`).

| Variable                         | Default                                | Meaning                                                                                                                                                 |
| -------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `FLEET_CERT_ESCROW_DRIVE_FOLDER` | unset (resolve or create `pki-escrow`) | Pin the exact Google Drive destination folder ID for age-escrow uploads, skipping name resolution and folder creation.                                  |
| `FLEET_CERT_ESCROW_DRIVE_ROOT`   | `1oeFOcWAizNBsEo6ZDfrJKYwb7DRi57R0`    | Override the parent Google Drive root folder ID under which `pki-escrow` is resolved. Empty or whitespace-only values fall back to the default root ID. |

## Related documentation

- [Fleet schedule registry](../../../../doc/fleet-schedule-registry.md) — canonical inventory of recurring fleet automation, scheduled GitHub Actions workflows, and host timer cadences across the estate.

## Bundle sugar (2027-01-02)

One command per common job; defaults match the plan (roots Ed25519 +
P-256 + RSA-4096 + ML-DSA-44 quantum root; intermediates fetched from
the secrets store by canonical name `pki.<set>.<issuer>.<crypto>.key`).
No new URLs are needed: AIA/CRL/OCSP ride `pki.developing.today` /
`pki.developing-today.com`.

```text
fleet cert new-root-bundle [--name main] [--custody vault,drive] [--publish]
fleet cert new-intermediate --set main --name Base
fleet cert cycle-intermediate --set main --name Base [--rotate]
fleet cert revoke-any --bundle <dir> [--reason key-compromise]
fleet cert intermediate-for --set main --algorithm ml-dsa-65 [--fetch <dir>]
fleet cert ssh new [--name id_ed25519] [--install user|machine|dir:<path>|this-dir|none]
fleet cert make-bundle --kind http --issuer Base --name example.com --dns example.com
fleet cert make-bundle --kind ssh --issuer Base --name laptop --install user
fleet cert make-bundle --kind signing --issuer Base --name release
fleet cert make-bundle --kind client --issuer Base --name phone
fleet cert make-bundle --kind http --renew <leaf-dir>
fleet cert package-leaf --bundle <leaf-dir> [--kind http]
```

`make-bundle`/`package-leaf` write a folder AND a zip beside it:
cert.pem/cert.der, key.pem/key.pk8 (owner-only), chain.pem,
fullchain.pem, ca.pem, key.pub.*, manifest.json, README, and
`install/` setup scripts (nginx/caddy/apache, ssh install scopes
user/machine/dir, git signing, mTLS curl). `--kind ssh` also mints
an Ed25519 SSH keypair into the bundle.
