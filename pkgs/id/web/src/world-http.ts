/**
 * Versioned, signed current-release declaration used by the world connect
 * gate. This constant must track `CAP_CLASS_TABLE_VERSION` in Rust; a mismatch
 * is an unknown state and stops the connection.
 */
export const WORLD_CAPABILITY_TABLE_VERSION = 3;
const RELEASE_DOMAIN = new TextEncoder().encode("developing-today/id-program-release-declaration/v1\0");
const KNOWN_CAPABILITY_CLASSES = new Set([
  "cap.none", "world.presence", "chat.read", "chat.write", "world.records",
  "world.schedule", "device.screen", "device.keyboard", "device.location",
  "world.storage", "world.notify", "device.form", "device.microphone",
  "device.microphone.capture", "device.speaker", "fs.read.selected",
  "device.notify", "layout.page", "layout.pages", "layout.background",
  "layout.integrate", "exec.python", "app.ipc", "world.portal", "stream.write",
  "device.clipboard.read", "device.clipboard.write", "fs.sandbox",
  "fs.read.arbitrary", "net.out", "unknown",
]);

export type VerifiedCurrentRelease = {
  releaseIdentity: string;
  tableVersion: number;
  messageSet: string[];
};

const hexBytes = (value: string): Uint8Array | null => {
  if (!/^(?:[0-9a-f]{2})+$/.test(value)) return null;
  const bytes = new Uint8Array(value.length / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = Number.parseInt(value.slice(i * 2, i * 2 + 2), 16);
  return bytes;
};

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

export type ReleaseSignatureVerifier = (
  authorHex: string,
  signatureHex: string,
  manifest: string,
  contentHash: string,
) => Promise<boolean>;

async function verifyReleaseSignature(
  authorHex: string, signatureHex: string, manifest: string, contentHash: string,
): Promise<boolean> {
  const author = hexBytes(authorHex);
  const signature = hexBytes(signatureHex);
  const digest = hexBytes(contentHash);
  if (!author || author.length !== 32 || !signature || signature.length !== 64 || !digest || digest.length !== 32) return false;
  const message = new Uint8Array(RELEASE_DOMAIN.length + new TextEncoder().encode(manifest).length + digest.length);
  const manifestBytes = new TextEncoder().encode(manifest);
  message.set(RELEASE_DOMAIN);
  message.set(manifestBytes, RELEASE_DOMAIN.length);
  message.set(digest, RELEASE_DOMAIN.length + manifestBytes.length);
  try {
    const key = await crypto.subtle.importKey("raw", author, "Ed25519", false, ["verify"]);
    return await crypto.subtle.verify("Ed25519", key, signature, message);
  } catch {
    return false;
  }
}

/** Verify the installed module pointer against its author's signed manifest. */
export async function verifyCurrentReleasePayload(
  payload: unknown, verifySignature: ReleaseSignatureVerifier = verifyReleaseSignature,
): Promise<VerifiedCurrentRelease> {
  const fail = (reason: string): never => { throw new Error(`Release unavailable: ${reason}`); };
  if (!isRecord(payload) || typeof payload.active_module_hash !== "string") return fail("no active release");
  const provenance = payload.active_module_provenance;
  if (!isRecord(provenance) || provenance.origin !== "bundle" || !isRecord(provenance.build)) return fail("release provenance is not a signed bundle");
  const build = provenance.build;
  const program = build.program;
  if (!isRecord(program) || typeof build.release_manifest !== "string" || typeof build.release_signature !== "string") return fail("signed declaration is missing");
  let manifest: unknown;
  try { manifest = JSON.parse(build.release_manifest) as unknown; } catch { return fail("signed manifest is malformed"); }
  if (!isRecord(manifest) || !isRecord(manifest.capability_message_set)) return fail("capability declaration is missing");
  const declaration = manifest.capability_message_set;
  if (manifest.content_hash !== payload.active_module_hash || program.content_hash !== payload.active_module_hash) return fail("release identity does not match the installed module");
  if (manifest.author !== program.author || typeof manifest.author !== "string") return fail("release author does not match install provenance");
  if (declaration.table_version !== WORLD_CAPABILITY_TABLE_VERSION) return fail("capability table version is unsupported");
  if (!Array.isArray(declaration.classes) || !declaration.classes.every((item) => typeof item === "string" && KNOWN_CAPABILITY_CLASSES.has(item))) return fail("capability declaration contains an unknown class");
  const classes = declaration.classes as string[];
  if (classes.some((value, index) => index > 0 && classes[index - 1] >= value)) return fail("capability declaration is not sorted and unique");
  if (!(await verifySignature(manifest.author, build.release_signature, build.release_manifest, payload.active_module_hash))) return fail("release signature did not verify");
  return { releaseIdentity: payload.active_module_hash, tableVersion: declaration.table_version, messageSet: classes.slice() };
}

export async function resolveCurrentWorldRelease(
  world: string,
  fetcher: typeof fetch = fetch,
  verifySignature: ReleaseSignatureVerifier = verifyReleaseSignature,
): Promise<VerifiedCurrentRelease> {
  const query = new URLSearchParams({ world });
  const response = await fetcher(`/api/world/current-release?${query}`, { cache: "no-store" });
  if (!response.ok) throw new Error(`Release unavailable: current release returned ${response.status}`);
  return verifyCurrentReleasePayload(await response.json(), verifySignature);
}

/** Socket creation is deliberately sequenced after successful verification. */
export async function openAfterVerifiedCurrentRelease<T>(
  world: string, open: () => T, resolver: (world: string) => Promise<VerifiedCurrentRelease> = resolveCurrentWorldRelease,
): Promise<T> {
  await resolver(world);
  return open();
}

/**
 * Fetch-boundary validation for the world page's HTTP responses (#7833).
 *
 * The server contracts are `HostViewResponse` in
 * `pkgs/id/src/web/world_ws.rs` (snapshot/view/surface nullable,
 * records_sequence a number, records a string-keyed map, next_after a
 * string or null) and the invite handler's `{ capability, display_name }`
 * (capability a non-empty string, per the server test asserting exactly
 * that). A wrong-shape 200 (deploy skew, an error envelope returned with
 * 200, a future contract change) must fail closed through the caller's
 * existing error path — the same discipline the WebSocket paths in
 * world.ts already apply to every frame, and the sibling pages adopted
 * for /api/upload in #7823 (`parseUploadResponse`).
 */

import type { ScreenSurface } from "./world-surface";

export type WorldSnapshotShape = {
  world_id: string;
  current_sequence: number;
  active_module_hash?: string | null;
  participants: Array<{ id: number; display_name: string }>;
};

export type WorldHostViewPage = {
  snapshot: WorldSnapshotShape | null;
  view: string | null;
  surface: ScreenSurface | null;
  records_sequence: number;
  records: Record<string, unknown>;
  next_after: string | null;
};

export type WorldInviteResponse = {
  capability: string;
  display_name: string | null;
};

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isFiniteNumber = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);

const isWorldSnapshotShape = (value: unknown): value is WorldSnapshotShape =>
  isRecord(value) &&
  typeof value.world_id === "string" &&
  isFiniteNumber(value.current_sequence) &&
  Array.isArray(value.participants) &&
  value.participants.every(
    (participant) =>
      isRecord(participant) && isFiniteNumber(participant.id) && typeof participant.display_name === "string",
  );

/**
 * Validate one `/api/world/host-view` page before any state is touched.
 * Throws with the page's designed "Host view unavailable" vocabulary so
 * the caller's catch renders that — never a raw engine TypeError, and
 * never partially-rendered bogus records.
 */
export function parseWorldHostViewPage(payload: unknown): WorldHostViewPage {
  if (!isRecord(payload)) {
    throw new Error("Host view unavailable: malformed host-view response (expected an object)");
  }
  const { snapshot, view, surface, records_sequence, records, next_after } = payload;
  if (!isRecord(records)) {
    throw new Error("Host view unavailable: malformed host-view response (records must be an object)");
  }
  if (!isFiniteNumber(records_sequence)) {
    throw new Error("Host view unavailable: malformed host-view response (records_sequence must be a number)");
  }
  if (next_after !== undefined && next_after !== null && typeof next_after !== "string") {
    throw new Error("Host view unavailable: malformed host-view response (next_after must be a string or null)");
  }
  if (snapshot !== undefined && snapshot !== null && !isWorldSnapshotShape(snapshot)) {
    throw new Error("Host view unavailable: malformed host-view response (snapshot failed validation)");
  }
  if (view !== undefined && view !== null && typeof view !== "string") {
    throw new Error("Host view unavailable: malformed host-view response (view must be a string or null)");
  }
  if (surface !== undefined && surface !== null && !isRecord(surface)) {
    throw new Error("Host view unavailable: malformed host-view response (surface must be an object or null)");
  }
  return {
    snapshot: (snapshot ?? null) as WorldSnapshotShape | null,
    view: (view ?? null) as string | null,
    surface: (surface ?? null) as ScreenSurface | null,
    records_sequence,
    records,
    next_after: (next_after ?? null) as string | null,
  };
}

/**
 * The host-view page loop's pagination guard (#6622 contract, #9043).
 *
 * The loop follows `next_after` until null. The cursor's type is
 * already validated by `parseWorldHostViewPage` and the server pins
 * its emission to string-or-null, but the loop itself must still
 * terminate against a buggy or compromised host: a cursor that does
 * not advance past the one just requested would re-request the same
 * page forever, and a cursor stream that never ends would fetch
 * forever. Both end here with the page's designed error vocabulary.
 * Each server page is a full budget-bounded records page, so
 * HOST_VIEW_MAX_PAGES is far beyond any view the page can render.
 */
export const HOST_VIEW_MAX_PAGES = 256;

export function advanceHostViewCursor(input: {
  readonly previous: string | null;
  readonly next: string | null;
  readonly page: number;
}): string | null {
  if (input.next === null) return null;
  if (input.next === input.previous) {
    throw new Error("Host view unavailable: records cursor did not advance; refresh the host view");
  }
  if (input.page >= HOST_VIEW_MAX_PAGES) {
    throw new Error(
      `Host view unavailable: records paging exceeded ${HOST_VIEW_MAX_PAGES} pages; refresh the host view`,
    );
  }
  return input.next;
}

/**
 * Validate an `/api/world/invite` response at the fetch boundary. The
 * capability is a credential: a missing, non-string, or empty one must
 * never reach `showCapability` (which persists it to sessionStorage).
 * `display_name` is cosmetic and falls back gracefully (null) when
 * absent or wrong-typed.
 */
export function parseWorldInviteResponse(payload: unknown): WorldInviteResponse {
  if (!isRecord(payload)) {
    throw new Error("Invite failed: malformed /api/world/invite response (expected an object)");
  }
  const { capability, display_name } = payload;
  if (typeof capability !== "string" || capability.length === 0) {
    throw new Error("Invite failed: malformed /api/world/invite response (capability must be a non-empty string)");
  }
  return {
    capability,
    display_name: typeof display_name === "string" ? display_name : null,
  };
}
