# Public replay replication

Issue #28058 calls for explicit deposits and bounded pulls independent of a central site.
The public replica is a separate redb file. Its keys are SHA-256 digests of exact UTF-8
envelopes. Each predecessor claim is an ID graph succeeds triple. The graph stores
opaque bytes, including ciphertext. It never follows links automatically. Missing
parents, issuer changes and forks can be inspected without replacing old evidence.

Use the shared id.replay.public/v1 format and Ed25519 pin sets for portability.
Recheck the local trust decision on reopen and before retrieval. Pinning authenticates
the envelope only. Game validation and receipt verification are separate decisions.
Iroh endpoint allowlists gate uploads. Public reads default to pinned signatures.
Quarantined evidence needs an explicit request and a warning at the consumer.

Verified when two independently keyed Iroh hosts can copy a deposit, a third endpoint
can retrieve identical bytes from the second host, and tests reject unauthorized writes,
tampering, over-budget objects, cursor regressions and private namespaces. A shared
fixture checks the browser and native encodings. Real cross-host deployment and relay
availability require separate operational evidence.

---

## 2026-12-19T06-08-00Z Update: operating one replica

Build the standalone binary in `pkgs/id` with
`cargo build --locked --no-default-features -p id-cli --bin id-replay`.
Run the following commands with that binary on PATH. Each operator generates
a separate private endpoint key, for example with
`(umask 077 && openssl rand -hex 32 > host.key)` in a fresh directory. Keep
these files outside the public store. Obtain the client endpoint ID with
`id-replay --store client identity --key-file client.key`. Only its public ID
goes on the server allowlist. An endpoint key authorizes transport. An issuer
pin authenticates evidence. They serve different purposes.

Pin the lowercase Ed25519 public key of the chosen issuer out of band.
For Launchpad compare it to the key published under
`/.well-known/id-run-keys.json` at the trusted origin. Repeat `--pin` for
each trusted key when rotating. Omit old keys to quarantine old evidence
on the next open. With zero pins, nothing appears by default.

On host A, to accept deposits from one client, use

```sh
id-replay --store a --pin "$PIN" serve --key-file host.key \
  --listen 0.0.0.0:4850 --allow-deposit "$CLIENT"
```

Use the printed endpoint ID as A. Set ADDR to a reachable IP and port.
For a private direct connection no lookup or relay is needed. For a configured
relay put `--relay "$RELAY_URL"` before the subcommand on both sides.
The relay carries traffic only. It does not store a copy.

On the client, review an existing public envelope before consenting to publish.
Import expects exact canonical JSON with no trailing newline. Alternatively
retrieve one object with `fetch --origin "$HTTPS_ORIGIN" --id "$ID"`.
The HTTPS route will not follow redirects.

```sh
ID=$(id-replay --store client --pin "$PIN" import --file public.json --public)
id-replay --store client --pin "$PIN" show --id "$ID"
id-replay --store client --pin "$PIN" deposit --peer "$A" --addr "$ADDR" \
  --key-file client.key --id "$ID" --public
```

Host B pulls before serving. Use a distinct host key. A database is exclusive,
so stop the service before importing or refreshing locally. Ctrl-C shuts down
the router. Restarting with the same directory retains the graph.

```sh
id-replay --store b --pin "$PIN" pull --peer "$A" --addr "$ADDR" --id "$ID"
id-replay --store b --pin "$PIN" serve --key-file host.key --listen 0.0.0.0:4851
```

For a public mirror use `--mirror` in place of `--id "$ID"`. Continue with
`--mirror --after "$NEXT"` until next is null. Retry the last page on
failure. Restart from the beginning periodically to catch concurrent inserts
that sort earlier than the cursor. Each round contacts one provider and copies
up to 32 objects, sequentially. Already present objects are skipped.

The reader can now `pull` from B into a fresh store and `show` the original
bytes even while A is offline. Use `list` for a local page. The global
`--include-untrusted` flag opts into quarantined entries on public reads.
Such entries remain publicly addressable. Never import anything private.
Only inspect the original bytes as inert data. An authenticated envelope
does not validate the simulation, the receipt inside, or its predecessor.

The service accepts eight concurrent exchanges with 30-second exchange
deadlines. Limits are 4 MiB per envelope and 4,096 objects or 256 MiB of
canonical envelope bytes per database, whichever comes first. New quarantine
writes have a tighter 1,024 object and 64 MiB budget. Local pin removal can
change classification without deleting evidence. Reserve additional disk
for redb indexes and transactions. A full replica rejects new entries.
Stop, back up and rotate directories for capacity or rollback. No implicit
pruning or automatic publication occurs.
