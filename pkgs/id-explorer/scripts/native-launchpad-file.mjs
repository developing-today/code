// Trusted Node host only. The native store checks the signed head. A reader
// must select the owner, inventory and file independently of the transport.
// Return a file-only public pack to the ordinary Launchpad graph reader.
// Never forward a private name, a transport ticket or a native identity.
import { execFile } from "node:child_process";
import { mkdtemp, readFile, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join } from "node:path";
import { promisify } from "node:util";
import { digest, pack, unpack } from "../graph/pack.mjs";

const execute = promisify(execFile);
const limit = 8 << 20;
const refusal = () => Error("native-selection-unavailable");
function requireSelection(ok) {
  if (!ok) throw refusal();
}

export function nativeFileReader({ binary, directory, store, authorize, maxBytes },
  { owner, name, binding, inventory, object, hash, root }) {
  const selected = Object.freeze({ owner, name, binding, inventory, object, hash, root });
  requireSelection([binary, directory, store].every(isAbsolute) &&
    typeof authorize === "function" && Number.isSafeInteger(maxBytes) && maxBytes > 0 && maxBytes <= limit &&
    typeof owner === "string" && /^[a-f0-9]{64}$/.test(owner) &&
    typeof name === "string" && name.length > 0 && name.length <= 1024 && !name.includes("\0") &&
    [binding, inventory, object, hash, root].every(id =>
      typeof id === "string" && /^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(id)));
  const path = "/try/graph/api?" + new URLSearchParams({ pack: root, full: "1" });
  const check = () => requireSelection(authorize(selected) === true);
  async function cli(...args) {
    check();
    const { stdout } = await execute(binary,
      ["--data-dir", directory, "graph", "--store", store, ...args],
      { timeout: 5000, maxBuffer: 128 << 10 });
    check();
    return JSON.parse(stdout);
  }
  async function verifyHead() {
    const answer = await cli("resolve", "--owner", owner, "--", name);
    const head = answer.heads?.[0];
    requireSelection(answer.status === "resolved" && answer.owner === owner &&
      answer.heads.length === 1 && head.id === binding && head.path === name &&
      head.owner === owner && head.target === object);
  }
  return async function read(request) {
    requireSelection(request === path);
    check();
    const dir = await mkdtemp(join(tmpdir(), "launchpad-selection-"));
    let data;
    try {
      await verifyHead();
      const selection = ["share", "--owner", owner, "--name=" + name, "--expect-pin", inventory];
      const preview = await cli(...selection);
      const file = preview.objects[object];
      requireSelection(preview.pin === inventory && preview.descriptors === 2 &&
        preview.objects[binding]?.subject === object && file.kind === "file" &&
        file.hash === hash && file.sources.length === 0 && file.size <= maxBytes &&
        preview.source_bytes === file.size);
      const output = join(dir, "selection.pack");
      const saved = await cli(...selection, "--pack", output, "--full");
      requireSelection(saved.pin === inventory && saved.included_bytes === file.size &&
        (await stat(output)).size <= limit);
      check();
      const state = unpack(new Uint8Array(await readFile(output)));
      requireSelection(digest(pack(state)) === inventory && state.blobs.size === 1);
      // Export the exact selected descriptor only. The binding remains private.
      const single = { objects: new Map([[object, state.objects.get(object)]]), blobs: state.blobs };
      requireSelection(digest(pack(single)) === root);
      data = pack(single, true);
      await verifyHead();
    } catch {
      throw refusal();
    } finally {
      await rm(dir, { recursive: true, force: true });
    }
    check();
    return new Response(data, { headers: { "content-length": String(data.length),
      "content-type": "application/octet-stream", "cache-control": "no-store" } });
  };
}
