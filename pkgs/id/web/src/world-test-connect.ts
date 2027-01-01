import { createHash, createPrivateKey, createPublicKey, sign } from "node:crypto";

/**
 * Fixed, signed release used only by browser tests; production never imports this file.
 *
 * The publisher key is derived from a fixed test-only seed and the release
 * is signed when this module loads, so a change to the platform-bound list
 * (a provider added to the catalog) needs no hand re-signing. The seed is
 * public on purpose: it signs nothing but this fixture.
 */
const TEST_PUBLISHER_SEED = "92156a65848a184f9100c834c1659d6570d865b1d00308473ecdb2bf5d83ee6f";
const TEST_MODULE_HASH = "ab".repeat(32);
const TEST_MODULE_BASE64 = "Zml4dHVyZSB3b3JsZCBtb2R1bGUgYnl0ZXM=";
const TEST_AUTHOR = "2b2d6e752cf9ac96bb7372560943765048be42cd581b107051bd8548673218e1";
const TEST_PLATFORM_BOUND = [
  "AudioOut",
  "Key",
  "LayoutPure",
  "Line",
  "Pdf",
  "Qr",
  "RocCap",
  "RocGrid",
  "RocJson",
  "RocText",
  "Screen",
  "Term",
  "Ui",
  "audio.beep",
  "audio.pcm",
  "audio.tone",
  "blob.delete",
  "blob.get",
  "blob.put",
  "chat.history",
  "chat.say",
  "client.file.read",
  "client.notify",
  "clipboard.read",
  "clipboard.write",
  "device.info",
  "display.framebuffer",
  "display.text-stream",
  "display.tile-text",
  "embed.slot",
  "exec.python",
  "form.cancel",
  "form.present",
  "form.result",
  "fs.sandbox.read",
  "fs.sandbox.write",
  "http.fetch",
  "http.request",
  "input.controller",
  "input.gamepad",
  "input.keyboard",
  "input.keyboard-text",
  "input.keypad",
  "input.pointer",
  "ipc.call",
  "ipc.subscribe",
  "kv.delete",
  "kv.get",
  "kv.set",
  "layout.inspect.background",
  "layout.inspect.page",
  "layout.inspect.pages",
  "layout.integrate",
  "layout.self",
  "loc.position",
  "loc.watch",
  "net.close",
  "net.connect",
  "net.send",
  "netplay.rollback",
  "notify",
  "players",
  "players.list",
  "portal.send",
  "program.bundle",
  "program.cartridge",
  "program.com",
  "program.gba",
  "program.genesis",
  "program.mz-exe",
  "program.psx",
  "program.rom",
  "program.snes",
  "program.story",
  "program.world",
  "program.z64",
  "random.u64",
  "records.read",
  "schedule.at",
  "schedule.cancel",
  "speech.capture",
  "speech.synthesize",
  "speech.transcribe",
  "step.frame",
  "step.instruction",
  "step.turn",
  "storage.disk",
  "storage.memory-card",
  "storage.snapshot",
  "storage.sram",
  "stream.post",
  "time.now",
  "time.tick",
  "timer.delay",
  "timer.sound",
  "world.info",
  "ws.close",
  "ws.connect",
  "ws.send",
];
const TEST_MESSAGE_SET = [
  "app.ipc",
  "chat.read",
  "chat.write",
  "device.clipboard.read",
  "device.clipboard.write",
  "device.form",
  "device.keyboard",
  "device.location",
  "device.microphone.capture",
  "device.notify",
  "device.screen",
  "device.speaker",
  "exec.python",
  "fs.read.selected",
  "fs.sandbox",
  "layout.background",
  "layout.integrate",
  "net.out",
  "stream.write",
  "world.notify",
  "world.portal",
  "world.presence",
  "world.records",
  "world.schedule",
  "world.storage",
];
const TEST_MANIFEST = JSON.stringify({
  author: TEST_AUTHOR,
  name: "browser-test",
  version: 1,
  content_hash: TEST_MODULE_HASH,
  payload_sha256: "9d595a86ed0d5f633992f2863588225ad2062258189b652703c70e64a89326c9",
  capability_release: {
    module_hash: TEST_MODULE_HASH,
    table_version: 3,
    platform_profile: "id-world-default-v1",
    requested: ["chat.say"],
    platform_bound: TEST_PLATFORM_BOUND,
    optional: [],
    message_set: TEST_MESSAGE_SET,
  },
});
export const TEST_RELEASE_IDENTITY = createHash("sha256").update(TEST_MANIFEST).digest("hex");
const TEST_PUBLISHER_KEY = createPrivateKey({
  key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), Buffer.from(TEST_PUBLISHER_SEED, "hex")]),
  format: "der",
  type: "pkcs8",
});
const derivedAuthor = createPublicKey(TEST_PUBLISHER_KEY)
  .export({ format: "der", type: "spki" })
  .subarray(-32)
  .toString("hex");
if (derivedAuthor !== TEST_AUTHOR) throw new Error("world-test-connect fixture key does not match TEST_AUTHOR");
const TEST_RELEASE_SIGNATURE = ((): string => {
  const manifestBytes = Buffer.from(TEST_MANIFEST, "utf8");
  const length = Buffer.alloc(8);
  length.writeBigUInt64LE(BigInt(manifestBytes.length));
  const payloadDigest = Buffer.from(JSON.parse(TEST_MANIFEST).payload_sha256 as string, "hex");
  const message = Buffer.concat([
    Buffer.from("developing-today/id-program-release-proof/v1\0", "utf8"),
    length,
    manifestBytes,
    payloadDigest,
  ]);
  return sign(null, message, TEST_PUBLISHER_KEY).toString("hex");
})();

let restoreFetch: (() => void) | null = null;
const releaseFetchWrappers = new WeakSet<Function>();

export function verifiedWorldReleaseFixture(): { proof: Record<string, unknown>; moduleBytes: Uint8Array } {
  const moduleBytes = Uint8Array.from(atob(TEST_MODULE_BASE64), (character) => character.charCodeAt(0));
  return {
    proof: {
      active_module_hash: TEST_MODULE_HASH,
      active_module_provenance: {
        origin: "bundle",
        build: {
          program: { author: TEST_AUTHOR, name: "browser-test", version: 1, content_hash: TEST_MODULE_HASH },
          release_manifest: TEST_MANIFEST,
          release_proof_signature: TEST_RELEASE_SIGNATURE,
          publisher_trust: { basis: "signature_verified", publisher: TEST_AUTHOR },
        },
      },
    },
    moduleBytes,
  };
}

export function installVerifiedWorldReleaseMock(): void {
  const original = globalThis.fetch;
  if (releaseFetchWrappers.has(original)) return;
  const { proof, moduleBytes } = verifiedWorldReleaseFixture();
  const wrapped: typeof fetch = async (input, init) => {
    const url = String(input);
    if (url.startsWith("/api/world/current-release/module")) {
      const body = new ArrayBuffer(moduleBytes.byteLength);
      new Uint8Array(body).set(moduleBytes);
      return new Response(body, { headers: { "content-type": "application/wasm" } });
    }
    if (url.startsWith("/api/world/current-release")) {
      return new Response(JSON.stringify(proof), { headers: { "content-type": "application/json" } });
    }
    return original(input, init);
  };
  releaseFetchWrappers.add(wrapped);
  Object.defineProperty(globalThis, "fetch", { configurable: true, writable: true, value: wrapped });
  restoreFetch = () => {
    Object.defineProperty(globalThis, "fetch", { configurable: true, writable: true, value: original });
    restoreFetch = null;
  };
}

export function restoreWorldReleaseMock(): void {
  restoreFetch?.();
}

async function waitFor(predicate: () => boolean): Promise<void> {
  for (let attempt = 0; attempt < 100; attempt += 1) {
    if (predicate()) return;
    await new Promise((resolveWait) => setTimeout(resolveWait, 10));
  }
  throw new Error("world join test did not reach the expected release-verification state");
}

/** Model the user's explicit choice after the release proof verifies. */
export async function clickWorldJoin(root: HTMLElement): Promise<void> {
  installVerifiedWorldReleaseMock();
  root.querySelector<HTMLButtonElement>("[data-world-join]")?.click();
  const notice = root.querySelector<HTMLElement>("[data-world-connect-notice]");
  const connect = root.querySelector<HTMLButtonElement>("[data-world-connect-once]");
  const status = root.querySelector<HTMLElement>("[data-world-status]");
  if (notice && connect) {
    await waitFor(() => !notice.hidden && !connect.disabled);
    connect.click();
    await waitFor(() => status?.textContent === "Connecting…");
  }
}
