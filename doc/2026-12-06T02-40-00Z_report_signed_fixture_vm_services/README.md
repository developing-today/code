# Signed fixture VM provisioning prerequisite — #19744

Lane: **oc-code-06**. This is a bounded follow-up to merged PR #20222,
not completion of the signed browser/backend matrix.

## Intent and boundaries

Package the existing test-only `signed_world_e2e` Cargo example explicitly,
then start four independent disposable processes alongside the four unchanged
lobby services in `nixos-playwright-e2e`. The example is built with the
`ci-check` Cargo profile so `rust-embed` includes `web/dist` in the store-only
binary; VM smoke checks a manifest-referenced JS asset as well as `/world`. Chromium's server has fixture ports
4183/4185; Firefox's has 4184/4186. Each process uses a fresh publisher key,
trust list, in-memory world/store, and temporary identity through the existing
example, not a production CLI flag or unsigned admission path. The exact Host
is the corresponding server's VM hostname. Dynamic users and private temporary
directories isolate fixture state. Only those additional HTTP ports are opened.

The fixture derivation builds embedded web assets offline using the existing
Bun dependency cache and Cargo vendor inputs, and installs the Cargo example
explicitly. It does not launch a server or browser in the build sandbox.
The package output is `signed-world-e2e-fixture`.

**Verified when:** the pure configuration oracle finds four distinct signed
ExecStart/Host/port configurations and all four original lobbies; the VM check
then reaches each `/world` from the separate browser VM and receives HTTP 421
for an unlisted Host. The latter is runtime smoke only, not signature-consent
or release-binding proof.

## Decisions and prior history

Atlas query `19744 signed world fixture NixOS Chromium`, context
`public-surface`, query_id **01a2492b-985f-7d96-bedc-17a0199796da**, returned
no visible results. Context ceiling was **shareable**, caller ceiling
**personal**; 171 candidates were withheld. This is not evidence of no prior
work. Live issue comments and PR #20222 supplied the visible predecessor.

The existing Playwright signed configuration still requires a locally spawned
loopback fixture. Therefore this slice does not replace its browser invocation
with an external URL or claim that additional in-memory processes implement
file/iroh storage semantics. Those changes need their own normal consent and
records-binding evidence.

## Failing-first and verification

- Red commit `185bcb77ae0`: `nix-instantiate --eval --strict
  pkgs/id/nix/tests/signed-world-services-contract.nix` failed at the assertion
  that signed fixture services exist. The module imported successfully; this
  was not an argument/parse/missing-file failure.
- Green: the same command returned
  `{ existingLobbies = 4; signedFixtures = 4; success = true; }`.
- `nix-instantiate --parse` passed for the flake and VM module before the
  final asset-smoke addition.
- `nix eval --raw ./pkgs/id#packages.x86_64-linux.signed-world-e2e-fixture.drvPath`
  evaluated successfully (no build).
- `nix eval --raw ./pkgs/id#checks.x86_64-linux.nixos-playwright-e2e.drvPath`
  evaluated successfully, including NixOS module configuration (no VM run).
- Suite registry check reported 47 existing unrelated violations; none named
  the new contract file. A dedicated registry row maps it to a named flake
  check in the existing full nightly workflow.

Remote-first attempt: Fleet Actions exec returned HTTP 422 on workflow
dispatch. Placement dispatch of the red contract command returned queued,
handle `fp_7fdbbfc9664bc521bb97b40b17a839d5`, coordinator position 60, no run URL.
The quick pure-evaluation checks above ran on this NixOS seat after those
remote attempts; no local Cargo/Nix build or VM execution is claimed.

## Acceptance ledger and next slice

1. Disposable signed provenance on each VM server: provisioned in configuration;
   package build and runtime smoke still need successful remote execution.
2. Five signed browser cases × Chromium/Firefox × file/iroh: **unverified and
   not wired here**.
3. Existing lobbies/client split preserved by diff and topology oracle;
   normal consent and auxiliary records binding unchanged, not reverified.
4. No production/admission changes; no signed Chromium sandbox enablement;
   hosted Firefox check remains independent and unchanged.
5. All VM cases: **not verified here**.

Next slice: after its PR, an external-server signed Playwright configuration
runs each signed spec against a fresh disposable VM fixture, retains exact
normal verification/accept-once and auxiliary records release binding, and
records all browser/backend distinctions without calling in-memory fixtures
file/iroh equivalence. Keep #19744 open until all criteria have runtime evidence.
