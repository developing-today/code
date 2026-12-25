# Lane oc-code-06 verification

## Executed evidence

Remote-first attempt: `fleet actions exec start --repo dezren39/fleet --target-repo developing-today/code --timeout 900 --max-lifespan 1800 --detach` returned HTTP 403. Fleet queue dispatch of the standalone Rust test returned handle `fp_1201ef31e20f355e2a992088a54b1896`, coordinator queued position 13. Subsequent status encountered session-store lock contention; no remote success is claimed.

Fallback: `fleet shell --target laptop --cwd /tmp --build -- bash -lc '…'` fetched each committed module from raw.githubusercontent.com, compiled with `rustc --edition 2024 --test --crate-name signed_world_args`, then ran its test binary. Fleet build lock reported slot 1/2.

- Before (`6982381c46e`): 3 passed, 1 failed. `test_explicit_vm_bind_keeps_exact_host` fails on `Err("unexpected argument")`, not compilation or a missing fixture.
- After (`1e9ac9b298b`): 4 passed, 0 failed, 0.02 s.
- After review fix (`148d48bfcb2`, branch fetched after push): 4 passed, 0 failed, 0.02 s. Includes mixed-case host normalization, matching HTTP middleware.
- `git diff --check`: passed before implementation commit.
- Registry check: 46 unrelated violations; none names the new `signed_world_args.rs` module. New row maps to existing nightly `test-e2e` buildPhase invocation. The check is not globally green.

No full Cargo example compilation, Nix evaluation, HTTP socket, browser, or VM execution performed. No dependency additions. Read-only workhorse reviewer approved after normalization fix.

## Acceptance status (issue #19744)

1. **Unchecked / prerequisite delivered:** fixture can explicitly bind HTTP to a VM interface with one exact Host; no packaging or VM server provisioning yet.
2. **Unmeasured:** all five signed cases across Chromium/Firefox × file/iroh still require VM implementation and execution.
3. **Preserved by unchanged code, not runtime-reverified:** existing separate instances/clients untouched; signing, exact trust, install_bundle, consent and records verification paths untouched.
4. **Checked by scoped diff:** no admission weakening, unsigned bypass, production CLI changes, unrelated lobby replacement, or Chromium sandbox enablement. Only disposable example HTTP listener/allowlist configuration changes.
5. **Unmeasured:** VM matrix not run. Hosted Firefox config/spec/browser selection unchanged; only pure parser tests added before its existing fixture build.

Next slice: after a subsequent PR, the VM check packages this example and launches independently disposable signed fixture services on its server nodes, without replacing the existing file/iroh lobby services; then external client configuration and signed case matrix can be wired and verified. This PR does not close #19744.
