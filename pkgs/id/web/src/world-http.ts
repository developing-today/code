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

export type GrantPageWorld = {
  world_id: string;
  current: Array<{
    class: string;
    message: string;
    deniable: boolean;
    load_bearing: boolean;
  }>;
  history: Array<{
    at: string;
    kind: "accept" | "narrow" | "pin" | "grant-page-edit" | "yolo-auto-accept";
    message_set: string[];
  }>;
};

export type GrantPageResponse = { worlds: GrantPageWorld[] };

export type VerifiedWorldRelease = {
  moduleHash: string;
  releaseIdentity: string;
  publisher: string;
  messageSet: string[];
  tableVersion: number;
};

export const WORLD_CAPABILITY_TABLE_VERSION = 3;
const RELEASE_PROOF_DOMAIN = new TextEncoder().encode("developing-today/id-program-release-proof/v1\0");
const CAPABILITY_CLASS_BY_NAME: Readonly<Record<string, string>> = {
  "time.now": "cap.none",
  "time.tick": "cap.none",
  "random.u64": "cap.none",
  players: "world.presence",
  "players.list": "world.presence",
  "chat.say": "chat.write",
  "chat.history": "chat.read",
  "records.read": "world.records",
  "kv.get": "world.records",
  "kv.set": "world.storage",
  "kv.delete": "world.storage",
  "blob.put": "world.storage",
  "blob.get": "world.records",
  "blob.delete": "world.storage",
  "http.fetch": "net.out",
  notify: "world.notify",
  "schedule.at": "world.schedule",
  "schedule.cancel": "world.schedule",
  "world.info": "cap.none",
  "device.info": "cap.none",
  "form.present": "device.form",
  "form.result": "device.form",
  "form.cancel": "device.form",
  "loc.position": "device.location",
  "loc.watch": "device.location",
  "speech.transcribe": "device.microphone",
  "speech.capture": "device.microphone.capture",
  "speech.synthesize": "device.speaker",
  AudioOut: "device.speaker",
  Key: "device.keyboard",
  Screen: "device.screen",
  RocJson: "cap.none",
  RocGrid: "cap.none",
  RocCap: "cap.none",
  RocText: "cap.none",
  Term: "cap.none",
  Ui: "cap.none",
  Line: "cap.none",
  LayoutPure: "cap.none",
  Qr: "cap.none",
  Pdf: "cap.none",
  "layout.self": "cap.none",
  "embed.slot": "cap.none",
  "layout.inspect.page": "layout.page",
  "layout.inspect.pages": "layout.pages",
  "layout.inspect.background": "layout.background",
  "net.connect": "net.out",
  "net.send": "net.out",
  "net.close": "net.out",
  "http.request": "net.out",
  "ws.connect": "net.out",
  "ws.send": "net.out",
  "ws.close": "net.out",
  "exec.python": "exec.python",
  "ipc.call": "app.ipc",
  "ipc.subscribe": "app.ipc",
  "layout.integrate": "layout.integrate",
  "portal.send": "world.portal",
  "stream.post": "stream.write",
  "clipboard.read": "device.clipboard.read",
  "clipboard.write": "device.clipboard.write",
  "fs.sandbox.read": "fs.sandbox",
  "fs.sandbox.write": "fs.sandbox",
  "display.framebuffer": "device.screen",
  "input.gamepad": "device.keyboard",
  "input.keypad": "device.keyboard",
  "input.pointer": "device.keyboard",
  "input.keyboard": "device.keyboard",
  "audio.tone": "device.speaker",
  "audio.beep": "device.speaker",
  "audio.pcm": "device.speaker",
  "storage.disk": "world.storage",
  "program.cartridge": "cap.none",
  "timer.delay": "cap.none",
  "timer.sound": "cap.none",
  "netplay.rollback": "net.out",
  // Keep the exact signed bound aligned with id-caps world_caps/catalog.rs.
  "display.text-stream": "device.screen",
  "display.tile-text": "device.screen",
  "input.controller": "device.keyboard",
  "input.keyboard-text": "device.keyboard",
  "program.bundle": "cap.none",
  "program.gba": "cap.none",
  "program.com": "cap.none",
  "program.mz-exe": "cap.none",
  "program.snes": "cap.none",
  "program.genesis": "cap.none",
  "program.psx": "cap.none",
  "program.z64": "cap.none",
  "program.rom": "cap.none",
  "program.story": "cap.none",
  "program.world": "cap.none",
  "step.frame": "cap.none",
  "step.instruction": "cap.none",
  "step.turn": "cap.none",
  "storage.memory-card": "world.storage",
  "storage.snapshot": "world.storage",
  "storage.sram": "world.storage",
  "client.file.read": "fs.read.selected",
  "client.notify": "device.notify",
};
// The release binds the complete provider catalog, including entries excluded
// by default ceilings. Keep this independent of any list supplied by the guest.
const DEFAULT_PLATFORM_BOUND = Object.keys(CAPABILITY_CLASS_BY_NAME).sort();
const SENSOR_CAPS = new Set(["speech.transcribe", "speech.capture", "layout.inspect.background"]);
const KNOWN_CAPABILITY_CLASSES = new Set([...Object.values(CAPABILITY_CLASS_BY_NAME), "unknown"]);

const sortedUniqueStringArray = (value: unknown): value is string[] => {
  if (!Array.isArray(value)) return false;
  const items: unknown[] = value;
  for (let index = 0; index < items.length; index += 1) {
    const item = items[index];
    if (typeof item !== "string") return false;
    const previous = items[index - 1];
    if (index > 0 && typeof previous === "string" && previous >= item) return false;
  }
  return true;
};

function subsumes(covering: string, covered: string): boolean {
  if (covering === covered || covered === "cap.none") return true;
  if (
    (covering === "fs.read.arbitrary" && covered === "fs.sandbox") ||
    (covering === "device.microphone.capture" && covered === "device.microphone") ||
    (covering === "layout.pages" && covered === "layout.page") ||
    (covering === "layout.background" && (covered === "layout.page" || covered === "layout.pages"))
  ) {
    return true;
  }
  return covering === "net.out" && covered.startsWith("net.host.") && covered.length > "net.host.".length;
}

function deriveMessageSet(requested: string[], platformBound: string[], optional: string[]): string[] {
  const optionalNames = new Set(optional);
  const declared = new Set([...requested, ...platformBound]);
  if (declared.has("*")) {
    for (const name of Object.keys(CAPABILITY_CLASS_BY_NAME)) {
      if (!SENSOR_CAPS.has(name) && !optionalNames.has(name)) declared.add(name);
    }
  }
  const classes = new Set<string>();
  for (const name of declared) {
    if (name === "*" || optionalNames.has(name)) continue;
    const classId = CAPABILITY_CLASS_BY_NAME[name] ?? "unknown";
    if (classId !== "cap.none") classes.add(classId);
  }
  return [...classes]
    .filter((candidate) => ![...classes].some((other) => other !== candidate && subsumes(other, candidate)))
    .sort();
}

const hexBytes = (value: string): Uint8Array | null => {
  if (!/^(?:[0-9a-f]{2})+$/.test(value)) return null;
  const bytes = new Uint8Array(value.length / 2);
  for (let i = 0; i < bytes.length; i += 1) {
    bytes[i] = Number.parseInt(value.slice(i * 2, i * 2 + 2), 16);
  }
  return bytes;
};

const hexText = (bytes: Uint8Array): string => Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");

function copyArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  const buffer = new ArrayBuffer(bytes.byteLength);
  new Uint8Array(buffer).set(bytes);
  return buffer;
}

function releaseProofMessage(manifestBytes: Uint8Array, payloadDigest: Uint8Array): Uint8Array {
  const length = new Uint8Array(8);
  new DataView(length.buffer).setBigUint64(0, BigInt(manifestBytes.length), true);
  const message = new Uint8Array(
    RELEASE_PROOF_DOMAIN.length + length.length + manifestBytes.length + payloadDigest.length,
  );
  message.set(RELEASE_PROOF_DOMAIN, 0);
  message.set(length, RELEASE_PROOF_DOMAIN.length);
  message.set(manifestBytes, RELEASE_PROOF_DOMAIN.length + length.length);
  message.set(payloadDigest, RELEASE_PROOF_DOMAIN.length + length.length + manifestBytes.length);
  return message;
}

/**
 * Verify a bundle-backed current release against the bytes that will run.
 * The server's active hash is only a join expectation; it is never used as
 * the byte-integrity oracle. Missing or untrusted provenance is unknown.
 */
export async function verifyCurrentReleasePayload(
  payload: unknown,
  moduleBytes: Uint8Array,
): Promise<VerifiedWorldRelease> {
  const fail = (reason: string): never => {
    throw new Error(`Release unavailable: ${reason}`);
  };
  if (!isRecord(payload) || typeof payload.active_module_hash !== "string") return fail("no active module");
  const moduleHash = payload.active_module_hash;
  const moduleHashBytes = hexBytes(moduleHash);
  if (!moduleHashBytes || moduleHashBytes.length !== 32) return fail("module hash is malformed");
  const provenance = payload.active_module_provenance;
  if (!isRecord(provenance) || provenance.origin !== "bundle" || !isRecord(provenance.build)) {
    return fail("release provenance is not a signed bundle");
  }
  const build = provenance.build;
  const trust = build.publisher_trust;
  if (!isRecord(trust) || trust.basis !== "signature_verified" || typeof trust.publisher !== "string") {
    return fail("publisher is not accepted by the host trust list");
  }
  if (
    typeof build.release_manifest !== "string" ||
    typeof build.release_proof_signature !== "string" ||
    !isRecord(build.program)
  ) {
    return fail("signed release declaration is missing");
  }
  let manifest: unknown;
  try {
    manifest = JSON.parse(build.release_manifest) as unknown;
  } catch {
    return fail("signed release manifest is malformed");
  }
  if (!isRecord(manifest) || !isRecord(manifest.capability_release)) {
    return fail("capability release declaration is missing");
  }
  const author = manifest.author;
  const payloadSha256 = manifest.payload_sha256;
  const signature = hexBytes(build.release_proof_signature);
  const authorBytes = typeof author === "string" ? hexBytes(author) : null;
  const program = build.program;
  const declaration = manifest.capability_release;
  if (
    typeof author !== "string" ||
    !authorBytes ||
    authorBytes.length !== 32 ||
    !signature ||
    signature.length !== 64 ||
    program.author !== author ||
    trust.publisher !== author ||
    manifest.content_hash !== moduleHash ||
    program.content_hash !== moduleHash
  ) {
    return fail("publisher identity does not match the installed module");
  }
  if (
    declaration.module_hash !== moduleHash ||
    declaration.table_version !== WORLD_CAPABILITY_TABLE_VERSION ||
    declaration.platform_profile !== "id-world-default-v1" ||
    typeof payloadSha256 !== "string"
  ) {
    return fail("release identity or capability table is unsupported");
  }
  const payloadDigest = hexBytes(payloadSha256);
  if (!payloadDigest || payloadDigest.length !== 32) return fail("payload digest is malformed");
  const actualDigest = new Uint8Array(await crypto.subtle.digest("SHA-256", copyArrayBuffer(moduleBytes)));
  if (hexText(actualDigest) !== payloadSha256) return fail("module bytes do not match the signed release");
  const requested = declaration.requested;
  const platformBound = declaration.platform_bound;
  const optional = declaration.optional;
  const messageSet = declaration.message_set;
  if (
    !sortedUniqueStringArray(requested) ||
    !sortedUniqueStringArray(platformBound) ||
    !sortedUniqueStringArray(optional) ||
    !sortedUniqueStringArray(messageSet) ||
    platformBound.length !== DEFAULT_PLATFORM_BOUND.length ||
    platformBound.some((name, index) => name !== DEFAULT_PLATFORM_BOUND[index]) ||
    !messageSet.every((item) => KNOWN_CAPABILITY_CLASSES.has(item)) ||
    JSON.stringify(messageSet) !== JSON.stringify(deriveMessageSet(requested, platformBound, optional))
  ) {
    return fail("capability message set is malformed or unsupported");
  }
  const manifestBytes = new TextEncoder().encode(build.release_manifest);
  const releaseIdentity = hexText(
    new Uint8Array(await crypto.subtle.digest("SHA-256", copyArrayBuffer(manifestBytes))),
  );
  try {
    const publicKey = await crypto.subtle.importKey("raw", copyArrayBuffer(authorBytes), { name: "Ed25519" }, false, [
      "verify",
    ]);
    const verified = await crypto.subtle.verify(
      { name: "Ed25519" },
      publicKey,
      copyArrayBuffer(signature),
      copyArrayBuffer(releaseProofMessage(manifestBytes, payloadDigest)),
    );
    if (!verified) return fail("publisher release signature did not verify");
  } catch {
    return fail("publisher release signature could not be verified");
  }
  return {
    moduleHash,
    releaseIdentity,
    publisher: author,
    messageSet: messageSet.slice() as string[],
    tableVersion: declaration.table_version,
  };
}

/** Default per-request bound for the current-release GETs below. */
export const WORLD_REQUEST_TIMEOUT_MS = 10_000;

/**
 * Typed timeout for a world HTTP request that exceeded its bound, so the
 * UI can distinguish "the connection hung" from the "Release unavailable"
 * HTTP/shape failures. Before this, the current-release GETs had no
 * timeout at all: a never-answering connection wedged the pre-join
 * release resolution (and world loading behind it) indefinitely.
 */
export class WorldRequestTimeoutError extends Error {
  readonly url: string;
  readonly timeoutMs: number;
  constructor(url: string, timeoutMs: number) {
    super(`World request timed out after ${timeoutMs} ms: ${url}`);
    this.name = "WorldRequestTimeoutError";
    this.url = url;
    this.timeoutMs = timeoutMs;
  }
}

function normalizeTimeoutMs(timeoutMs: number | undefined): number {
  return typeof timeoutMs === "number" && Number.isFinite(timeoutMs) && timeoutMs > 0
    ? timeoutMs
    : WORLD_REQUEST_TIMEOUT_MS;
}

function abortReason(signal: AbortSignal): unknown {
  if (signal.reason !== undefined) return signal.reason;
  if (typeof DOMException === "function") {
    return new DOMException("The operation was aborted.", "AbortError");
  }
  const error = new Error("The operation was aborted.");
  error.name = "AbortError";
  return error;
}

/**
 * One bounded HTTP request with zero retries. Safe for non-idempotent
 * mutations (POST/DELETE) such as invites, grants, saves, and auth so a
 * slow response never triggers a duplicate side effect. Respects any
 * caller-provided `init.signal` without listener leaks and never masks a
 * caller-initiated abort as `WorldRequestTimeoutError`.
 */
export async function fetchWorldRequest(
  fetcher: typeof fetch,
  url: string,
  init: RequestInit = {},
  timeoutMs: number = WORLD_REQUEST_TIMEOUT_MS,
): Promise<Response> {
  const effectiveTimeoutMs = normalizeTimeoutMs(timeoutMs);
  const callerSignal = init.signal ?? undefined;
  if (callerSignal?.aborted) {
    throw abortReason(callerSignal);
  }
  const controller = new AbortController();
  let timedOut = false;
  let onCallerAbort: (() => void) | undefined;
  if (callerSignal) {
    onCallerAbort = () => {
      clearTimeout(timer);
      controller.abort(callerSignal.reason);
    };
    callerSignal.addEventListener("abort", onCallerAbort, { once: true });
  }
  const timer = setTimeout(() => {
    timedOut = true;
    controller.abort(new WorldRequestTimeoutError(url, effectiveTimeoutMs));
  }, effectiveTimeoutMs);
  try {
    return await fetcher(url, { ...init, signal: controller.signal });
  } catch (error) {
    if (timedOut) {
      throw new WorldRequestTimeoutError(url, effectiveTimeoutMs);
    }
    throw error;
  } finally {
    clearTimeout(timer);
    if (callerSignal && onCallerAbort) {
      callerSignal.removeEventListener("abort", onCallerAbort);
    }
  }
}

/**
 * One bounded idempotent GET with a single retry. A transport failure
 * (including a timeout abort) earns exactly one retry; an HTTP response —
 * success or error status — is returned as-is and never retried, and a
 * caller-initiated abort is propagated immediately with zero retries.
 */
export async function fetchWorldGet(
  fetcher: typeof fetch,
  url: string,
  init: RequestInit = {},
  timeoutMs: number = WORLD_REQUEST_TIMEOUT_MS,
): Promise<Response> {
  const callerSignal = init.signal ?? undefined;
  let lastError: unknown;
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      return await fetchWorldRequest(fetcher, url, init, timeoutMs);
    } catch (error) {
      if (callerSignal?.aborted) {
        throw error;
      }
      lastError = error;
    }
  }
  throw lastError;
}

/** Fetch the signed pointer and its exact payload bytes before creating a join socket. */
export async function resolveCurrentWorldRelease(
  world: string | null,
  capability: string,
  fetcher: typeof fetch = fetch,
  options: { timeoutMs?: number } = {},
): Promise<VerifiedWorldRelease> {
  if (!capability.trim()) throw new Error("Release unavailable: a join capability is required");
  const timeoutMs = normalizeTimeoutMs(options.timeoutMs);
  const query = new URLSearchParams();
  if (world) query.set("world", world);
  const headers = { authorization: `Bearer ${capability}` };
  const proofResponse = await fetchWorldGet(
    fetcher,
    `/api/world/current-release?${query}`,
    { headers, cache: "no-store" },
    timeoutMs,
  );
  if (!proofResponse.ok) throw new Error(`Release unavailable: proof request returned ${proofResponse.status}`);
  let proof: unknown;
  try {
    proof = (await proofResponse.json()) as unknown;
  } catch {
    throw new Error("Release unavailable: current release response is not valid JSON");
  }
  if (!isRecord(proof) || typeof proof.active_module_hash !== "string") {
    throw new Error("Release unavailable: current release response is malformed");
  }
  if (
    !isRecord(proof.active_module_provenance) ||
    proof.active_module_provenance.origin !== "bundle" ||
    !isRecord(proof.active_module_provenance.build) ||
    typeof proof.active_module_provenance.build.release_manifest !== "string" ||
    typeof proof.active_module_provenance.build.release_proof_signature !== "string"
  ) {
    throw new Error("Release unavailable: no verifiable bundle proof is installed");
  }
  const moduleQuery = new URLSearchParams({ module_hash: proof.active_module_hash });
  if (world) moduleQuery.set("world", world);
  const moduleResponse = await fetchWorldGet(
    fetcher,
    `/api/world/current-release/module?${moduleQuery}`,
    {
      headers,
      cache: "no-store",
    },
    timeoutMs,
  );
  if (!moduleResponse.ok) throw new Error(`Release unavailable: module request returned ${moduleResponse.status}`);
  return verifyCurrentReleasePayload(proof, new Uint8Array(await moduleResponse.arrayBuffer()));
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isFiniteNumber = (value: unknown): value is number => typeof value === "number" && Number.isFinite(value);
const isStringArray = (value: unknown): value is string[] =>
  Array.isArray(value) && value.every((item) => typeof item === "string");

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
  if (typeof capability !== "string" || capability.trim().length === 0) {
    throw new Error("Invite failed: malformed /api/world/invite response (capability must be a non-empty string)");
  }
  return {
    capability,
    display_name: typeof display_name === "string" ? display_name : null,
  };
}

const GRANT_HISTORY_KINDS = new Set(["accept", "narrow", "pin", "grant-page-edit", "yolo-auto-accept"]);

/** Validate the Rust grant-page projection before rendering any client state. */
export function parseGrantPageResponse(payload: unknown): GrantPageResponse {
  if (!isRecord(payload) || !Array.isArray(payload.worlds)) {
    throw new Error("Grant page unavailable: malformed listing response");
  }
  const worlds = payload.worlds.map((world, index): GrantPageWorld => {
    if (
      !isRecord(world) ||
      typeof world.world_id !== "string" ||
      !Array.isArray(world.current) ||
      !Array.isArray(world.history)
    ) {
      throw new Error(`Grant page unavailable: malformed world row ${index + 1}`);
    }
    const current = world.current.map((line, lineIndex) => {
      if (
        !isRecord(line) ||
        typeof line.class !== "string" ||
        typeof line.message !== "string" ||
        typeof line.deniable !== "boolean" ||
        typeof line.load_bearing !== "boolean"
      ) {
        throw new Error(`Grant page unavailable: malformed permission line ${lineIndex + 1}`);
      }
      return {
        class: line.class,
        message: line.message,
        deniable: line.deniable,
        load_bearing: line.load_bearing,
      };
    });
    const history = world.history.map((entry, entryIndex) => {
      if (
        !isRecord(entry) ||
        typeof entry.at !== "string" ||
        typeof entry.kind !== "string" ||
        !GRANT_HISTORY_KINDS.has(entry.kind) ||
        !isStringArray(entry.message_set)
      ) {
        throw new Error(`Grant page unavailable: malformed history entry ${entryIndex + 1}`);
      }
      return {
        at: entry.at,
        kind: entry.kind as GrantPageWorld["history"][number]["kind"],
        message_set: entry.message_set,
      };
    });
    return { world_id: world.world_id, current, history };
  });
  return { worlds };
}
