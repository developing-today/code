# Direct transfer of a named app to a private Launchpad host

The host operator chooses the expected owner's ID, exact name, signed binding
ID, reference inventory pin, file descriptor ID, file hash and file-only
pack root. Retain this selection privately. Independently review each value
before authorizing a transfer. A signed name can advance while its bytes
stay unchanged. A retained answer only describes the last local snapshot.

1. On the source, use `id graph --store STORE share --owner OWNER --name NAME`.
   Review the two descriptors and the pin. This adapter accepts one signed
   binding to one file with no external sources.
2. On the source, use `id graph --store STORE offer --owner OWNER --name NAME --expect-pin PIN --peer RECEIVER --ticket TICKET --content`. Give only
   the selected recipient the private ticket via a trusted channel.
3. On the receiving machine, use `id graph --store STORE fetch TICKET --from SENDER --expect-pin PIN --content --max-bytes BYTES`. Choose a
   reachable direct address and use the same identity directory throughout
   each side's commands. No public relay is required. These commands use
   the existing native Iroh transfer. Each offer accepts one connection.
4. In a trusted Node host, use `nativeFileReader` from
   `scripts/native-launchpad-file.mjs`. Give the host absolute paths
   `binary`, `directory` (identity data directory) and `store`, a positive
   `maxBytes` no larger than 8 MiB and a synchronous `authorize(selection)`.
   Return true only while the exact file is cleared for public export to
   this reader. Choose an independent selection for the second argument
   with fields `owner`, `name`, `binding`, `inventory`, `object`, `hash` and
   `root`. The total native pack including metadata must fit 8 MiB. Supply
   the returned function to `loadPack(root, true, read)` as its third argument.

The reader reopens the native store on every request. It returns only the
file pack and keeps the signed name private. A missing payload, changed
binding, conflict, failed check or denied export is unavailable to this
reader. No such result proves global absence. No publishing, execution or
custody signature follows from a local read. Supply explicit destination
policy and label missing sender receipts when making a separate public copy.

On Fleet, from `pkgs/id-explorer`, set `ID_OWNED_PLAYER` to the approved
Checklist player and run `node test/native-launchpad-file.mjs "$ID_BINARY"`.
The two temporary identities use direct sockets on one machine. No cloud
account is needed. Add `--hosted` to repeat the exercise with the separately
pinned public Checklist module and catalog instead. Only public GETs are
made. Review the module and update the hosted pin if it has changed.

Each run uses a fresh test issuer and a real isolated worker. The host
replays the original startup, restore, typing and touch steps against the
received file in fresh workers while the sender is gone and after a signed
name change. The test proves byte and replay compatibility for each build.
It does not establish deployed graph admission or production key custody.
