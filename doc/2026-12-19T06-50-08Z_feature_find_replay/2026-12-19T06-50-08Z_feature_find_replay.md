# Find a replay by ID on a public Iroh service

The find command added under #28058 combines the public service directory
and the replay reader. Use the id-cli binary built with the dht feature.
It needs an explicit relay, a public service name and a known lowercase
SHA-256 envelope ID. It does not need the provider's endpoint ID.

```sh
id-replay --store reader --pin "$PIN" --relay "$RELAY" find \
  --service replay:arcade --id "$ID" --dht
id-replay --store reader --pin "$PIN" show --id "$ID" > replay.json
```

Set RELAY to a bare HTTPS Iroh relay origin and PIN to the issuer's
independently authenticated Ed25519 public key in lowercase hex. Choose a
dedicated public reader directory. It must not already be open for serving.
The usual ID_DHT_BOOTSTRAP and ID_DHT_INDEX settings apply. To isolate a
test network set both to the testnet's IPv4:port lists before invoking find.

Mainline sees the service query. Each responding provider queried for the
object learns its ID. The client never advertises a service, sends a deposit,
enumerates another namespace or falls back to central object storage.
It considers up to eight distinct remote candidates from a bounded directory
result, one at a time, and asks for bytes only after a live service probe.
A two-minute deadline bounds the search. No watch or polling task remains.

Success prints a JSON record containing the requested id, size, provider,
service and local trust. A pinned signature authenticates the envelope only.
Untrusted bytes remain quarantined. Without a matching pin the command fails
unless the global --include-untrusted flag before find explicitly allows
inspection. With that flag, a warning goes to stderr and trust names the
actual decision. Do not execute or rank a result on the strength of discovery.

Verified when the CLI rejects missing or conflicting discovery arguments,
the reader skips wrong services and missing objects, and only a matching
signature and content ID produce a pinned response. The local transport
test supplies candidate addresses without contacting public infrastructure.
