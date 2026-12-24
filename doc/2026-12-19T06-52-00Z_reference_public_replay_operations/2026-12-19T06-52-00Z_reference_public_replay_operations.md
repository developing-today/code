# Operating a public ID replay peer

[Original plan](../../pkgs/id-explorer/docs/portable-verification.md) · [Issuer and score adapter](../../pkgs/id-explorer/docs/score-adapters.md) · [Rollout ledger](https://github.com/developing-today/code/issues/28052)

Run a relay, a storage peer, and a directory watcher independently. A relay forwards authenticated Iroh traffic. A storage peer serves a dedicated immutable graph under `public/replays`. A watcher only asks for expiring public advertisements. Discovery grants no signing authority, deposit access, or permission to upload files.

## Credentials and scope

From `pkgs/id`, the Fleet build target is `cargo build --locked -p id-cli --no-default-features --features dht --bin id-discover --bin id-replay`. Check the artifact digest against the run and both executable hashes against its output. Preserve the exact revision. The CLI needs no browser account.

Use a dedicated unprivileged account. Give the server a stable random 32-byte Iroh seed encoded as 64 hex characters in a mode 0600 file. Protect the directory with mode 0700. Keep a second independent seed on each authorized depositor. Obtain each public endpoint with `id-replay --store reader identity --key-file "$CLIENT_KEY"`. Never distribute private keys or reuse account keys. Back up the server identity separately from objects while the service is stopped.

Obtain the public score signer from the chosen host's `/.well-known/id-run-keys.json`. Check its issuer against the expected HTTPS origin, independently confirm the Ed25519 public key, and check that SHA-256 of the 32 raw bytes equals the key ID. Use the public key hex as PIN. During migration supply both pins explicitly, then remove the retired key when policy requires. The Iroh endpoint and signing key are separate. Pins classify envelope signatures. They cannot establish the score or the origin of a human input.

## Start services

For an HTTPS tunnel, run `iroh-relay --config-path tests/fixtures/relay/tunnel.toml` with a persistent public HTTPS hostname forwarding upgraded connections to 127.0.0.1:3340. Keep metrics on loopback port 9090. This profile disables QUIC address discovery. Check /ping and then make an actual relayed service query.

Set RELAY to the HTTPS relay URL. Use the following commands in separate services. Supply a private path for KEY and the server's dedicated data directory for STORE. Omit the allowlist option for a pull-only peer.

```sh
id-replay --store "$STORE" --pin "$PIN" --relay "$RELAY" serve \
  --key-file "$KEY" --listen 127.0.0.1:0 --allow-deposit "$CLIENT_ID" \
  --advertise replay:arcade --advertise replay:launchpad --dht
id-discover seek --watch --service replay:arcade --dht --relay "$RELAY"
```

Use a supervisor with restart on exit, 30-second delay, SIGINT shutdown, umask 0077, read-only binaries and configuration, and a dedicated writable state directory. The pilot uses user systemd units with lingering enabled, 768 MiB per native service, 125% CPU and 160 tasks. Apply a disk quota and monitor remaining space. Keep this store separate from the main ID graph, personal saves and encrypted group data. A running service owns its database. Use a distinct store for imports or reads by a second process.

Mainline and its signed address-index lookup are opt-in. Persistent peers retry bootstrap in the background. An empty lookup is inconclusive. Try a known peer with `id-discover seek --service replay:arcade --peer "$PEER" --relay "$RELAY"`. For isolated networks set ID_DHT_BOOTSTRAP and ID_DHT_INDEX to your own comma-separated IPv4 socket lists. Direct-only clients can omit the relay and use --addr with a known peer. A temporary provider can use `id-discover announce --service room:arcade --service board:arcade --dht --relay "$RELAY"`. These selectors advertise availability only. Use the application's protocol to join or play.

## Transfer only on request

```sh
id-replay --store reader --pin "$PIN" --relay "$RELAY" pull --peer "$PEER" --id "$ID"
id-replay --store reader --pin "$PIN" show --id "$ID" > run.json
id-replay --store reader --pin "$PIN" --relay "$RELAY" pull --peer "$PEER" --mirror
id-replay --store reader --pin "$PIN" fetch --origin "$ORIGIN" --mirror --pages 4
```

For a full public copy repeat the last page request with --after (Iroh) or --cursor (HTTPS) using the last returned continuation until next is null. Keep a checkpoint per provider. Do not mix cursors or publicly expose a reader directory. Retrying the same immutable object is safe. Never send the private database. To push a public object, the authorized client first imports it using `import --public --file run.json` then explicitly issues `deposit --public --peer "$PEER" --id "$ID" --key-file "$CLIENT_KEY"` with the same store and relay options. The server does not initiate pushes.

Unknown, invalid and unsigned signatures are quarantined. Put --include-untrusted before the command only for explicit inspection or quarantine replication. A valid envelope with a bad signature is preserved. Unsupported schemas, oversized envelopes (over 4 MiB), wrong content addresses and unauthorized requests can be rejected. Do not execute inspected objects.

## Verify as a reader

Export a run and its optional linked receipt using show. Open Public replays → Open files from a peer. Supply both files in either order and the independently obtained signer pin. Choose Open locally, inspect the details and choose Verify. The reader resolves links only inside the file selection. It can request a validator from its own release archive by digest or load a local Wasm. A receipt selects the archived runtime by revision. If unavailable, explicitly choose the current runtime comparison before opening the files again. A comparison cannot establish the original historical result. No peer-supplied JavaScript runs and no score is posted.

To test the transfer set ID_REPLAY_BIN to the absolute path of the verified executable when running `test/score-release-browser.mjs` from a staged ID Explorer build. The oracle uses independent temporary keys and stores, shuts down the origin, transfers from the second server to the reader and compares the exact bytes before mobile Chromium verification.

## Monitor and withdraw

Check the supervisor's restart counts and journal. Once a minute confirm continuity from a different network by looking up the public selector and checking the endpoint ID. A successful /ping alone is insufficient. If a rollout fails, switch both binaries to the previous verified pair and keep stores and keys intact. Stop announcements and the watcher to withdraw, then stop the replica and any dedicated relay. Allow outstanding advertisements to expire. Withdrawing cannot delete copies already pulled by other peers.

## References

- [Acceptance plan](../../pkgs/id-explorer/docs/portable-verification.md)
- [Native CLI](../../pkgs/id/crates/id-cli/src/bin/id-replay.rs)
- [Relay configuration](../../pkgs/id/tests/fixtures/relay/tunnel.toml)
- [Browser and Iroh test](../../pkgs/id-explorer/test/peer-handoff.mjs)
