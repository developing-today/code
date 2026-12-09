import { createHash } from "node:crypto";

/** Fixed, signed release used only by browser tests; production never imports this file. */
const TEST_MODULE_HASH = "ab".repeat(32);
const TEST_MODULE_BASE64 = "Zml4dHVyZSB3b3JsZCBtb2R1bGUgYnl0ZXM=";
const TEST_AUTHOR = "3598a68ff4c536cfd8cdc2bd4953141df682065786cf73fded930b498b2e7a2f";
const TEST_PLATFORM_BOUND = [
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
  "embed.slot",
  "exec.python",
  "form.cancel",
  "form.present",
  "form.result",
  "fs.sandbox.read",
  "fs.sandbox.write",
  "http.fetch",
  "http.request",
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
  "net.connect",
  "notify",
  "players",
  "players.list",
  "portal.send",
  "random.u64",
  "records.read",
  "schedule.at",
  "schedule.cancel",
  "speech.capture",
  "speech.synthesize",
  "speech.transcribe",
  "stream.post",
  "time.now",
  "time.tick",
  "world.info",
  "ws.connect",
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
const TEST_RELEASE_SIGNATURE =
  "a593c753b73b02762fd1c84dc54e2f98bd36cda468cf678211e509e30c3f08f081943cb5368d917fee96b00304872c188fc5321c2892b35dbd438d699ef96c07";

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
