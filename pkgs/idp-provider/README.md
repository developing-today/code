# idp-provider

Minimal OIDC provider for the self-hosted identity provider program —
Slice 3 of #13658, implementing #13409. Step 1 was the scaffold: OIDC
discovery plus a JWKS endpoint serving the **real Slice 2 signing
certificate** (serial 1001) published by `pkgs/idp-pki`. Step 2 adds
the rest of the plan's surface — authorize / token / userinfo — and
completes the authorization-code + PKCE loop.

No private key material is ever in the repo. The provider loads the
Slice 2 OIDC private key from its on-host path under `IDP_CA_HOME`
(`~/idp-ca/issued/oidc-signing/oidc-signing.key`), where it sits
passphrase-encrypted; the passphrase reaches the process in memory
only (the launcher fetches it from the vault by name,
`idp.ca-passphrase`, into the process environment) and the key is
decrypted in memory. At startup the provider proves the loaded key
matches the published certificate behind the JWKS, and fails closed
if it does not. There is no provider-local key generation, ever.

Standing constraints: no pkgs/id keypair custody in the login path;
SSO never rebinds an id key (#2060).

## Flow shape (the whole of it)

- Authorization code + PKCE, **S256 only**. No password grant, no
  implicit flow, no dynamic client registration — clients are a
  static registry in the provider config (see
  `config.example.json`).
- Short-lived (300 s) ID + access tokens, RS256, signed with the
  Slice 2 key. Authorization codes live 120 s and are single-use.
- ID token claims carry the account's **#1253 role set** (owner /
  orchestrator / agent / read-only) from the account row, so
  consumers check roles server-side.
- One config account row (the owner) with its declared linked
  external identities; roles live on the account, not the door.
  Any other allowlisted identity enrolls at first door login into
  its own account holding only `read-only` (#15249, design #9086
  §4.4); enrolled accounts live in the identity store, and grants
  beyond read-only are explicit operator actions afterwards. The
  stand-up door is the design's _devtoday local_ identity:
  `GET /authorize` with valid client parameters serves a login
  form that POSTs back to `/authorize`; the presented credential
  is verified against a PBKDF2-HMAC-SHA256 hash held in the
  **on-host** provider config (never in the repo — generate it
  on-host with `IDP_LOCAL_CREDENTIAL=... idp-provider hash-credential`).
- **Deny-by-default allowlist** of identity keys permitted to
  sign in or enroll, enforced in the provider before the
  credential is checked.
  **Every** authorize/token attempt — allowed, denied, or login-form
  challenge — is appended to an append-only audit record (SQLite;
  UPDATE/DELETE are blocked by triggers, and a failed audit write
  fails the attempt closed).

## Integrating an app (the consumer pattern)

How an application consumes this provider (#13416). The
reference implementation is the crate's `verify` module plus
`examples/role-gated-app.rs`; the aggregator integration
(#13798) is the first production consumer.

1. **Register the app.** Add a row to the provider config's
   `clients` (a `client_id` and its exact redirect URIs). There
   are no client secrets: public clients with PKCE (S256) only.
2. **Configure from discovery.** Point the app at the issuer and
   read the endpoints and `jwks_uri` from
   `/.well-known/openid-configuration`. Never hardcode a key or
   an endpoint.
3. **Sign in with code + PKCE.** The ID token proves who signed
   in; the access token is what the app checks on API calls.
   Tokens live 300 s and there are no refresh tokens — when one
   expires, run the flow again.
4. **Verify every request.** RS256 against the JWKS, selecting
   the key by the token's `kid` — so a provider key rollover
   (Slice 5) needs no app change — then check `iss`, `exp`, and
   `token_use=access`. `verify::TokenVerifier` does exactly
   this; verification is offline once the JWKS is fetched (a
   long-lived app re-fetches it on a schedule).
5. **Enforce roles on the server.** Roles are read only from
   the verified token — never from request bodies, headers, or
   client-side state. The reference gate: reads accept any valid
   token; writes require `owner` or `orchestrator`
   (`verify::require_any_role`). A valid token without a write
   role gets **403**; an invalid or expired one gets **401**.

The reference consumer serves `/read` and `/write` under that
gate and is configured by environment alone (`APP_ISSUER`,
`APP_BIND`); `tests/consumer.rs` proves the gate against tokens
from the provider's real loop, including the read-only denial.

Cloudflare Access and this provider compose rather than
compete: Access decides who can _reach_ an app, the IdP token
decides what the app lets them _do_. For the PM stack, the
#9608 break-glass owner token remains the path when the IdP
itself is down.

## Configuration (environment)

SAML IdP metadata is served at `/saml/metadata` when
`IDP_PROVIDER_SAML_KEY` points to the encrypted Slice 2 SAML private
key. The passphrase comes from the existing `IDP_CA_PASSPHRASE`
environment variable. Startup checks that the key matches the
published SAML certificate.

The SAML signing key is a served set, following the Slice 5 OIDC
rollover pattern (S4 parity): `IDP_PROVIDER_SAML_KEYS` /
`IDP_PROVIDER_SAML_CERTS` configure parallel key/certificate lists,
metadata publishes every certificate in the set as its own
`KeyDescriptor`, responses and metadata are signed with the key
named by `IDP_PROVIDER_SAML_ACTIVE_KID`, and a rollover is publish
the successor alongside the incumbent, flip the active kid, then
retire the incumbent by removing its pair — no SP flag day.

| Variable                                                                                | Default                                                                   | Meaning                                                                                                                                                                                                   |
| --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `IDP_PROVIDER_ISSUER`                                                                   | `http://127.0.0.1:8911`                                                   | Issuer URL used in discovery and endpoint URLs.                                                                                                                                                           |
| `IDP_PROVIDER_BIND`                                                                     | `127.0.0.1:8911`                                                          | Listen address.                                                                                                                                                                                           |
| `IDP_PROVIDER_OIDC_CERT`                                                                | `pkgs/idp-pki/trust/oidc-signing.crt.pem` (relative to the repo checkout) | Path to the OIDC signing certificate PEM the JWKS is built from.                                                                                                                                          |
| `IDP_PROVIDER_OIDC_CERTS`                                                               | _(unset)_                                                                 | Comma-separated certificate list for the JWKS (Slice 5 rollover); overrides `IDP_PROVIDER_OIDC_CERT` when set.                                                                                            |
| `IDP_PROVIDER_OIDC_KEYS`                                                                | _(unset)_                                                                 | Comma-separated signing-key list, parallel to `IDP_PROVIDER_OIDC_CERTS`; overrides `IDP_PROVIDER_OIDC_KEY` when set.                                                                                      |
| `IDP_PROVIDER_OIDC_ACTIVE_KID`                                                          | _(first certificate's kid)_                                               | Which key in the set signs new tokens; the rest still verify.                                                                                                                                             |
| `IDP_PROVIDER_CONFIG`                                                                   | _(unset)_                                                                 | Path to the provider registry config JSON. Unset = public-only mode (discovery + JWKS; flow endpoints refuse service).                                                                                    |
| `IDP_PROVIDER_OIDC_KEY`                                                                 | _(unset)_                                                                 | Path to the encrypted Slice 2 OIDC private key. Required when `IDP_PROVIDER_CONFIG` is set.                                                                                                               |
| `IDP_PROVIDER_SAML_KEY`                                                                 | _(unset)_                                                                 | Path to the encrypted Slice 2 SAML private key; enables signed SAML metadata. Uses `IDP_CA_PASSPHRASE`.                                                                                                   |
| `IDP_PROVIDER_SAML_CERT`                                                                | `pkgs/idp-pki/trust/saml-signing.crt.pem` (relative to the repo checkout) | Optional path override for the published SAML signing certificate.                                                                                                                                        |
| `IDP_PROVIDER_SAML_KEYS`                                                                | _(unset)_                                                                 | Comma-separated SAML signing-key list, parallel to `IDP_PROVIDER_SAML_CERTS` (S4 rollover); overrides `IDP_PROVIDER_SAML_KEY` when set.                                                                   |
| `IDP_PROVIDER_SAML_CERTS`                                                               | _(unset)_                                                                 | Comma-separated SAML certificate list for the metadata served set; overrides `IDP_PROVIDER_SAML_CERT` when set.                                                                                           |
| `IDP_PROVIDER_SAML_ACTIVE_KID`                                                          | _(first certificate's kid)_                                               | Which key in the SAML set signs responses and metadata; the rest are still published.                                                                                                                     |
| `IDP_CA_PASSPHRASE`                                                                     | _(unset)_                                                                 | Passphrase for the signing key, in process memory only (vault name `idp.ca-passphrase`). Required when `IDP_PROVIDER_CONFIG` is set. Never logged, never written to disk by the provider.                 |
| `IDP_PROVIDER_AUDIT_DB`                                                                 | _(registry config's `audit_db_path`, else in-memory)_                     | Append-only audit SQLite path override.                                                                                                                                                                   |
| `IDP_PROVIDER_IDENTITY_DB`                                                              | _(registry config's `identity_db_path`, else in-memory)_                  | Identity store (#13415) SQLite path override.                                                                                                                                                             |
| `IDP_PROVIDER_PASSKEY_DB`                                                               | _(`passkeys.sqlite3` beside the identity DB)_                             | Passkey store (#13973) SQLite path override. Unset, the passkey store lives alongside the identity store.                                                                                                 |
| `IDP_GITHUB_CLIENT_SECRET` / `IDP_GOOGLE_CLIENT_SECRET` / `IDP_MICROSOFT_CLIENT_SECRET` | _(unset)_                                                                 | Federated-door client secrets, in process memory only (vault names `idp.github.client-secret` / `idp.google.client-secret` / `idp.microsoft.client-secret`). A door whose secret is unset stays disabled. |

## Endpoints

The router (`src/lib.rs`) serves 21 paths / 23 method routes:

- `GET /healthz` — `{"status":"ok"}`.
- `GET /.well-known/openid-configuration` — OIDC discovery document
  (code flow, PKCE S256, RS256).
- `GET /jwks` — `{"keys":[JWK]}` built at startup by parsing the
  configured certificate.
- `GET /authorize` — with valid client parameters and no credential,
  serves the local-door login form; with the local credential fields
  (the form's POST), runs the gate and issues a code by redirect.
- `POST /authorize` — the login form's submission target; same
  handler as the credentialed GET.
- `POST /token` — `grant_type=authorization_code` exchange with
  PKCE verification; returns short-lived ID + access tokens.
- `GET /userinfo` — Bearer access token in, account claims out.
- `GET /door/{name}/start` — federated door entry: re-validates the authorize request, parks it, redirects upstream.
- `GET /door/{name}/callback` — upstream return: verifies the upstream identity, enforces the allowlist and link state, mints our code, redirects to the relying party.
- `GET /saml/metadata` — SAML IdP metadata, signed when the SAML signing key is configured (see the SAML paragraphs above).
- `GET /saml/sso` — SAML SSO entry (redirect binding): validates the AuthnRequest, parks it, and serves the login form; the signed response is issued after authentication.
- `POST /saml/sso` — SAML SSO entry (POST binding); same flow as the GET.
- `GET /account/pending` — account surface: list the identity claims awaiting an operator decision.
- `POST /account/pending/approve` — approve a pending claim (`provider` + `subject` form fields).
- `POST /account/pending/reject` — reject a pending claim; same form fields.
- `GET /account/passkeys` — account surface: list the signed-in account's passkeys.
- `POST /account/passkeys/register/begin` — begin registering a new passkey (ceremony options).
- `POST /account/passkeys/register/finish` — finish passkey registration.
- `POST /account/passkeys/attach` — attach a provider identity to a passkey.
- `POST /account/passkeys/detach` — detach a provider identity from a passkey.
- `POST /account/passkeys/rename` — rename a passkey.
- `POST /account/passkeys/rebind` — rebind a passkey to another account.
- `POST /account/passkeys/revoke` — revoke a passkey.
- `GET /account/factors` — account surface: the two-factor policy (or `null`), whether this session's sign-in satisfied it, the sign-in paths a policy can name, and the policy history.
- `POST /account/factors/set` — enable two-factor or change the pair (`slot_a`, `slot_b`, each a factor reference such as `provider:<provider>:<subject>`, `passkey:<credential-id>`, `any-passkey` or `any-other-provider`). While a policy is active, only a session signed in with both of its factors may change it; a pair the account cannot complete with the paths it holds is refused. Takes effect on the next sign-in.
- `POST /account/factors/clear` — back to single-factor sign-in, under the same full-session rule.
- `GET /account/merge` — account surface: the open merge offers this account takes part in, with the merge preview once claimed.
- `POST /account/merge/offer` — the primary account's session opens a merge offer and gets its one-time `offer` code.
- `POST /account/merge/claim` — the other account's session presents the `offer` code, consenting to be merged in; answers with the preview (identities that repoint, secondary-only roles).
- `POST /account/merge/confirm` — the primary's session completes a claimed offer (`offer`, plus comma-separated `keep` / `drop` covering every secondary-only role).
- `POST /account/merge/cancel` — either party ends an open offer (`offer`).
- `GET /account/profile` — where each profile attribute reads from now, and the accounts it may be sourced from.
- `POST /account/profile/repoint` — source one profile attribute (`attribute`, `source`) from this account or an account merged into it.

## Federated doors (#13411 / #13412 / #13414)

Configured doors appear on the login form as "Sign in with …"
links to `GET /door/{name}/start`, which re-validates the relying
party's authorize request, parks it server-side under a random
single-use state handle (300 s), and redirects to the upstream.
`GET /door/{name}/callback` consumes the handle, exchanges the
upstream code, and verifies the upstream identity:

- **OIDC doors** (Google, Microsoft): the upstream ID token's
  signature is verified against the upstream JWKS, and `iss` /
  `aud` / `exp` / `nonce` are checked. The recorded subject is the
  configured claim (`sub`; Microsoft records `oid`, falling back
  to `sub`). The provider also sends PKCE (S256) upstream.
- **GitHub door**: the code is exchanged and the user document is
  fetched; the subject is the numeric user `id`.

The deny-by-default allowlist is then enforced in the provider,
exactly as for the local door, and a code of _our own_ is minted
into the same code store, bound to the account the identity
resolved to — the config account for its declared identities, the
identity's own enrolled read-only account otherwise (#15249) —
so a door login's tokens carry that account's `sub` and role
claims in the same shape as a local login's. Door client secrets
are never in the config file:
each door names an environment variable (`client_secret_env`) the
launcher fills from the vault by name (`idp.github.client-secret`
→ `IDP_GITHUB_CLIENT_SECRET`, `idp.google.client-secret` →
`IDP_GOOGLE_CLIENT_SECRET`, `idp.microsoft.client-secret` →
`IDP_MICROSOFT_CLIENT_SECRET`). A door whose secret is unset — or
an OIDC door without an issuer/JWKS configured — is disabled: its
start endpoint denies with an audit record and the rest of the
provider is unaffected.

## Account linking (#13415)

Link state lives in a runtime identity store (SQLite,
`identity_db_path`), not in the config: the config's
`account.identities` list is only the seed. The store keeps one
row per `(provider, subject)` with `active | unlinked` status and
an append-only event history (`seed` / `link` / `relink` /
`unlink`, trigger-protected like the audit table). Rows are never
hard-deleted while the account lives.

- An allowlisted identity arriving at a door for the first time
  **enrolls by that login** (actor `door-login`): unless it is one
  of the config account's declared identities (seeded), it is
  linked to a fresh account of its own holding only `read-only`
  (#15249); the event lands in the identity history _and_ the
  audit record.
- An operator unlinks with `idp-provider unlink <provider>
<subject>` (relink: `link`, which also moves the identity onto
  the config account — the explicit grant path for an enrolled
  identity; inspect: `links`). An unlinked identity's door login
  is denied (`identity_unlinked`, audited) — a login never
  silently undoes an unlink — while the account stays reachable
  via the other doors.

### Account, passkey, merge, and step-up HTTP routes (`src/lib.rs`)

Beyond OIDC/SAML door login, the router exposes self-service account
management and passkey/factor endpoints:

- **Account & door links** (`src/account.rs`, `src/doors.rs`): `GET /account`,
  `GET /account/links`, `POST /account/doors/{name}/start`,
  `POST /account/doors/{name}/unlink`, `GET /account/pending`,
  `POST /account/pending/approve`, and `POST /account/pending/reject`.
- **Passkeys** (`src/account.rs`): `GET /account/passkeys`,
  `POST /account/passkeys/register/begin`,
  `POST /account/passkeys/register/finish`, `POST /account/passkeys/attach`,
  `POST /account/passkeys/detach`, `POST /account/passkeys/rename`,
  `POST /account/passkeys/rebind`, `POST /account/passkeys/revoke`,
  `POST /account/passkeys/login/begin`, and
  `POST /account/passkeys/login/finish`.
- **Account merge & profile** (`src/merge.rs`): `GET /account/merge`,
  `POST /account/merge/offer`, `POST /account/merge/claim`,
  `POST /account/merge/confirm`, `POST /account/merge/cancel`,
  `GET /account/profile`, and `POST /account/profile/repoint`.
- **Step-up factors** (`src/factors.rs`): `GET /account/factors`,
  `POST /account/factors/set`, `POST /account/factors/clear`,
  `POST /factor/passkey/begin`, and `POST /factor/passkey/finish`.

## Key rollover (Slice 5)

The signer is a _set_ of keys, one per published certificate.
Configure the set with `IDP_PROVIDER_OIDC_CERTS` /
`IDP_PROVIDER_OIDC_KEYS` (comma-separated, parallel lists);
the JWKS publishes every certificate, new tokens are signed
with `IDP_PROVIDER_OIDC_ACTIVE_KID`, and verification accepts
any key in the set, selected by the token's `kid`. A rollover
is therefore three configurations of the same binary:

1. **Overlap, old active** — both certificates/keys listed,
   active = old kid. Relying parties pick up the new key
   from the JWKS while tokens still carry the old kid.
2. **Overlap, new active** — active = new kid. Pre-rollover
   tokens keep verifying against the old key until they
   expire (token TTL is 300 s, so the window is minutes).
3. **Retired** — the old certificate/key leave the lists;
   old-kid tokens are rejected (`unexpected jwt kid`). The
   old key stays escrowed in the vault, so retirement is a
   configuration change, not a destruction.

Startup stays fail-closed throughout: the key and
certificate counts must match, and every loaded key must
match the certificate at its position in the list.

## kid convention

The JWKS `kid` is the certificate's SHA-256 thumbprint in base64url
form — the `x5t#S256` convention recorded on #13686 — and is also
served as the key's `x5t#S256` field, so relying parties can pin
either form. `n`/`e` are the base64url RSA modulus/exponent taken
from the certificate's public key. Tokens are signed with that same
`kid`.

## Loop proof (step 3)

`examples/test-rp.rs` is a minimal relying party that completes the
full code + PKCE loop over real HTTP against a running provider —
discovery, JWKS, authorize through the local door, token exchange,
ID-token verification against the JWKS key, and userinfo — and
prints a one-line JSON verdict with the in-process loop latency
(`RP_MODE=deny` runs the non-allowlisted attempt instead). It is the
harness behind step 3's proof record on #13409.

## Scheduled CI verification

- **Nightly Rust test suite**: `.github/workflows/idp-provider-tests.yml`
  (`idp-provider-tests`) runs the hermetic `pkgs/idp-provider` Rust test suite
  daily at `07:29 UTC` (`cron: "29 7 * * *"`) and via `workflow_dispatch`
  (`#18082`).
- **Nightly C FFI sanitizers**: `.github/workflows/sanitizers-nightly.yml`
  (`sanitizers-nightly`) runs AddressSanitizer (`address`) and ThreadSanitizer
  (`thread`) over `pkgs/idp-provider` (OpenSSL and xmlsec C FFI boundary,
  `timeout-minutes: 120`) daily at `08:41 UTC` (`cron: "41 8 * * *"`) and via
  `workflow_dispatch` (`#25156`).
- Both workflows are main-tier scheduled/dispatch only with no `push` or
  `pull_request` triggers per `.github/ci-policy.md`.
- **Weekly Cargo fresh-resolution audit**:
  `.github/workflows/cargo-fresh-resolution.yml` (`cargo fresh-resolution drift`)
  verifies `pkgs/idp-provider/Cargo.toml` against its committed lockfile and
  fresh SemVer resolution every Monday at `05:23 UTC` (`cron: "23 5 * * 1"`)
  and via `workflow_dispatch` (`#24809`).
- See `doc/fleet-schedule-registry.md` (Surface 4) for the fleet-wide
  scheduled workflow inventory.
