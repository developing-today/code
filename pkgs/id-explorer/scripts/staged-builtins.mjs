// Private operator adapter. Never published to the player. Read only an
// explicitly selected entry from a trusted, immutable release directory.
import { open } from "node:fs/promises";
import { join } from "node:path";
import { isNamedRelease } from "../src/named-release.mjs";

async function read(path, length) {
  const handle = await open(path, "r");
  try {
    const stat = await handle.stat();
    if (!stat.isFile() || stat.size !== length) throw Error("builtin-artifact");
    const bytes = new Uint8Array(length);
    for (let offset = 0; offset < length;) {
      const { bytesRead } = await handle.read(bytes, offset, length - offset, offset);
      if (!bytesRead) throw Error("builtin-artifact");
      offset += bytesRead;
    }
    if ((await handle.stat()).size !== length) throw Error("builtin-artifact");
    return bytes;
  } finally {
    await handle.close();
  }
}

// Use the entries already read by the release process. The index and the
// release host own all checks on graph identity, evidence and approval.
export function stagedPlayer(directory, entries) {
  const rows = new Map();
  for (const { id, version, wasmSha256, service } of entries) {
    if (service !== false || typeof id !== "string" || !/^[a-z0-9][a-z0-9_-]{0,127}$/.test(id) ||
      rows.has(id)) throw Error("builtin-catalog");
    rows.set(id, Object.freeze({ id, version, wasmSha256, service }));
  }
  return async function promote(id, release, index, host, { revision, previous }) {
    const entry = rows.get(id);
    if (!entry || !isNamedRelease(release) || release.route !== "first-party" ||
      !release.builtIn || !release.current()) throw Error("builtin-release");
    const bytes = await read(join(directory, "apps", id + "-web.wasm"), release.compiledBytes);
    return index.promoteStaged(release, host, { revision, previous, entry, bytes });
  };
}
