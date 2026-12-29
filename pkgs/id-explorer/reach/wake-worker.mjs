// Self-contained release worker, only served from a digest-checked archive.
// This environment receives no player, storage, clock, audio or network hooks.
import { WebWasmApp, computeWasmSha256 } from "../runtime.mjs";
import { verifyReplay } from "./surf-replay.mjs";

self.onmessage = async ({ data: { bytes, file } }) => {
  try {
    if (!(bytes instanceof Uint8Array) || !bytes.length || bytes.length > 16 << 20 ||
        await computeWasmSha256(bytes) !== file.build) throw Error("Wake Rush guest digest mismatch.");
    const module = await WebAssembly.compile(bytes);
    if (WebAssembly.Module.imports(module).length) throw Error("Guest imports are unsupported.");
    const guest = await WebWasmApp.fromModule(module, 0n, { buildSha256: file.build });
    self.postMessage({ result: verifyReplay(guest, file) });
  } catch (error) {
    self.postMessage({ error: String(error?.message || "Replay failed").slice(0, 180) });
  }
};
