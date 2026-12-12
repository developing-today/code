// Connections stays local until a user chooses a public action on Launchpad.
// Only explicit publishes send the current pack. A public link identifies
// canonical references, so fetching content later preserves the same root.
import { digest, pack, unpack } from "./pack.mjs";

const endpoint = "/try/graph/api";
const publicLimit = 8 << 20;
const request = { redirect: "error", referrerPolicy: "no-referrer", mode: "same-origin" };

export function publicHost(url) {
  return url.origin === "https://id-launchpad.developing-today.workers.dev" ||
    (["http:", "https:"].includes(url.protocol) && ["localhost", "127.0.0.1"].includes(url.hostname));
}

async function check(response) {
  if (response.ok) return;
  const issue = await response.json().catch(() => null);
  throw new Error(issue?.error || "Public graph request failed (" + response.status + ").");
}

export async function publishPack(state, full = false, send = fetch) {
  if (!state.objects.size || state.objects.size > 250) throw new Error("Choose 1 to 250 objects to publish.");
  const refs = pack(state);
  const body = full ? pack(state, true) : refs;
  if (body.length > publicLimit) throw new Error("Public packs are limited to 8 MiB.");
  const root = digest(refs);
  const response = await send(endpoint + "?room=connections", {
    ...request, method: "POST", credentials: "same-origin",
    headers: { "content-type": "application/octet-stream" }, body,
  });
  await check(response);
  if ((await response.json()).id !== root) throw new Error("Could not verify the published collection ID.");
  return root;
}

export async function loadPack(root, full = false, send = fetch) {
  if (!/^content\/raw-blake3-256\.[a-f0-9]{64}$/.test(root)) throw new Error("Enter a complete BLAKE3 pack ID.");
  const query = new URLSearchParams({ pack: root, full: full ? "1" : "0" });
  const response = await send(endpoint + "?" + query, { ...request, credentials: "omit" });
  await check(response);
  if (Number(response.headers.get("content-length")) > publicLimit) throw new Error("Pack exceeds 8 MiB.");
  const chunks = [];
  let size = 0;
  const reader = response.body.getReader();
  while (true) {
    const { done, value: chunk } = await reader.read();
    if (done) break;
    size += chunk.byteLength;
    if (size > publicLimit) {
      await reader.cancel();
      throw new Error("Pack exceeds 8 MiB.");
    }
    chunks.push(chunk);
  }
  const bytes = new Uint8Array(await new Blob(chunks).arrayBuffer());
  const result = unpack(bytes);
  if (!result.objects.size || digest(pack(result)) !== root) throw new Error("Unexpected collection ID.");
  if (Boolean(result.blobs.size) !== full) throw new Error("Unexpected pack content mode.");
  return result;
}
