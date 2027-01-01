# Recovering the offline cartridges

The release build creates `built/try/offline-recovery-v1.zip`. The original
Calculator source capture remains under `fixtures/offline-recovery-v1`.
The archive adds the release's runnable console, a separately readable copy
of all 22 machine notices and the combined attribution document. The original
Calculator capture time and revision describe only the original capture.

1. Extract the archive into an empty directory.
2. From a checkout run `python3 pkgs/id/scripts/preservation-fixture.py verify PATH/offline-recovery-v1`.
   Check the archive's provenance separately before trusting its manifest.
3. Disconnect networking. Open `offline-recovery-v1/cartridges/ID-Cartridges.html`
   in a browser with WebAssembly and gzip DecompressionStream support.
4. Pick a system. Read its first-load notice, open Licenses and sources,
   then pause, save, step and restore. A tab's in-memory save is lost on close.

The console uses the same machine formats and execution limits as the web
console. The archive includes no remote catalog, private library or player
credentials. Calculator recovery instructions in the original fixture still
apply to its own source and synthetic save.
