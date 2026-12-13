/**
 * #21852: pure planning contract for an app-requested offline working set.
 * The caller supplies only the authorization and local-storage facts it
 * already knows; the result contains requested IDs and statuses, never
 * object values or metadata from denied entries.
 */

export type OfflineWorkingSetRequest = {
  /** Stable request order also decides which eligible objects fit first. */
  ids: readonly string[];
  maxObjects: number;
  maxBytes: number;
};

export type OfflineWorkingSetObject = {
  id: string;
  authorization: "granted" | "denied" | "missing" | "unverified" | "over_budget";
  locallyAvailable: boolean;
  /** Trusted encoded byte size; ignored unless authorization is granted. */
  bytes: number;
};

export type OfflineWorkingSetItem = {
  id: string;
  status: "ready" | "missing" | "denied" | "over_budget" | "offline_unverified";
};

export type OfflineWorkingSetMode = "live" | "offline";

export type OfflineWorkingSetOutcome = {
  id: string;
  status: "granted" | "missing" | "denied" | "over_budget";
};

/** Validate a selected response before using it as authorization evidence.
 * Local readiness requires readback of the SAME authorized value, not merely
 * an old cached value with the same ID. Unknown or malformed outcomes fail closed.
 */
export function observationsFromSelectedResponse(
  request: OfflineWorkingSetRequest,
  selection: unknown,
  records: unknown,
  locallySaved: Record<string, unknown>,
): OfflineWorkingSetObject[] {
  if (
    request.ids.length === 0 ||
    request.ids.length > 64 ||
    new Set(request.ids).size !== request.ids.length ||
    request.ids.some(
      (id) => typeof id !== "string" || id.length === 0 || new TextEncoder().encode(id).byteLength > 256,
    ) ||
    !isSafeNonNegativeInteger(request.maxObjects) ||
    request.maxObjects > 64 ||
    !isSafeNonNegativeInteger(request.maxBytes) ||
    request.maxBytes > 786432 ||
    !Array.isArray(selection) ||
    !records ||
    typeof records !== "object" ||
    Array.isArray(records) ||
    selection.length !== request.ids.length ||
    selection.some((item: unknown, index) => {
      if (!item || typeof item !== "object" || Array.isArray(item)) return true;
      const outcome = item as Partial<OfflineWorkingSetOutcome>;
      return (
        outcome.id !== request.ids[index] ||
        !["granted", "missing", "denied", "over_budget"].includes(outcome.status ?? "")
      );
    })
  )
    throw new RangeError("selected response must exactly cover requested IDs");
  const outcomes = selection as OfflineWorkingSetOutcome[];
  const values = records as Record<string, unknown>;
  const granted = new Set(outcomes.filter((item) => item.status === "granted").map((item) => item.id));
  if (
    Object.keys(values).some((id) => !granted.has(id)) ||
    [...granted].some((id) => !Object.prototype.hasOwnProperty.call(values, id))
  ) {
    throw new RangeError("selected response values must match granted IDs");
  }
  return outcomes.map((item) => ({
    id: item.id,
    authorization: item.status,
    locallyAvailable:
      item.status === "granted" &&
      Object.prototype.hasOwnProperty.call(locallySaved, item.id) &&
      JSON.stringify(locallySaved[item.id]) === JSON.stringify(values[item.id]),
    bytes: item.status === "granted" ? new TextEncoder().encode(JSON.stringify(values[item.id])).byteLength : 0,
  }));
}

export type OfflineWorkingSetPlan = {
  items: OfflineWorkingSetItem[];
  requestedObjects: number;
  readyObjects: number;
  readyBytes: number;
  maxObjects: number;
  maxBytes: number;
};

/** The user's bounded, per-host/world selection and its separately saved values. */
export type StoredOfflineWorkingSet = {
  version: 1;
  ids: string[];
  maxObjects: number;
  maxBytes: number;
  savedRecords: Record<string, unknown>;
};

export function offlineWorkingSetStoreKey(host: string, world: string | null): string {
  return `id-world-working-set:${host}:${world ?? ""}`;
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const isSafeNonNegativeInteger = (value: unknown): value is number =>
  typeof value === "number" && Number.isSafeInteger(value) && value >= 0;

function encodedBytes(value: unknown): number | null {
  try {
    const encoded = JSON.stringify(value);
    return encoded === undefined ? null : new TextEncoder().encode(encoded).byteLength;
  } catch {
    return null;
  }
}

export function parseStoredOfflineWorkingSet(raw: string | null): StoredOfflineWorkingSet | null {
  if (raw === null) return null;
  let value: unknown;
  try {
    value = JSON.parse(raw) as unknown;
  } catch {
    return null;
  }
  if (
    !isRecord(value) ||
    value.version !== 1 ||
    !Array.isArray(value.ids) ||
    !value.ids.every((id) => typeof id === "string" && id.length > 0) ||
    new Set(value.ids).size !== value.ids.length ||
    !isSafeNonNegativeInteger(value.maxObjects) ||
    !isSafeNonNegativeInteger(value.maxBytes) ||
    !isRecord(value.savedRecords)
  ) {
    return null;
  }
  const ids = value.ids as string[];
  const savedRecords = value.savedRecords;
  const maxObjects = value.maxObjects as number;
  const maxBytes = value.maxBytes as number;
  const keys = Object.keys(savedRecords);
  // Local storage can contain large selections, so index IDs once instead of
  // rescanning the whole ID list for every saved-record key.
  const knownIds = new Set(ids);
  if (keys.some((id) => !knownIds.has(id)) || keys.length > maxObjects) {
    return null;
  }
  let totalBytes = 0;
  for (const id of keys) {
    const bytes = encodedBytes(savedRecords[id]);
    if (bytes === null || bytes > maxBytes - totalBytes) return null;
    totalBytes += bytes;
  }
  return value as StoredOfflineWorkingSet;
}

export function loadOfflineWorkingSet(
  storage: Storage,
  host: string,
  world: string | null,
): StoredOfflineWorkingSet | null {
  try {
    return parseStoredOfflineWorkingSet(storage.getItem(offlineWorkingSetStoreKey(host, world)));
  } catch {
    return null;
  }
}

/**
 * Remove exactly this world's saved selection and verify the storage readback.
 * A failed removal cannot produce a successful UI claim.
 */
export function forgetOfflineWorkingSet(
  storage: Storage,
  host: string,
  world: string | null,
): boolean {
  const key = offlineWorkingSetStoreKey(host, world);
  try {
    storage.removeItem(key);
    return storage.getItem(key) === null;
  } catch {
    return false;
  }
}

/**
 * Save only locally present, authorized values that fit the plan. Returns
 * false on quota/storage failure so callers cannot claim saved readiness.
 */
export function saveOfflineWorkingSet(
  storage: Storage,
  host: string,
  world: string | null,
  request: OfflineWorkingSetRequest,
  plan: OfflineWorkingSetPlan,
  authorizedRecords: Record<string, unknown>,
): boolean {
  const savedRecords: Record<string, unknown> = {};
  for (const item of plan.items) {
    if (item.status !== "ready" || !Object.prototype.hasOwnProperty.call(authorizedRecords, item.id)) continue;
    Object.defineProperty(savedRecords, item.id, {
      value: authorizedRecords[item.id],
      enumerable: true,
      writable: true,
      configurable: true,
    });
  }
  const entry: StoredOfflineWorkingSet = {
    version: 1,
    ids: [...request.ids],
    maxObjects: request.maxObjects,
    maxBytes: request.maxBytes,
    savedRecords,
  };
  try {
    const serialized = JSON.stringify(entry);
    if (!parseStoredOfflineWorkingSet(serialized)) return false;
    storage.setItem(offlineWorkingSetStoreKey(host, world), serialized);
    const readback = loadOfflineWorkingSet(storage, host, world);
    return readback !== null && JSON.stringify(readback) === serialized;
  } catch {
    return false;
  }
}

/**
 * Plan readiness in request order. Missing and denied entries consume no
 * budget. A fitting local object consumes one slot and its encoded bytes;
 * later candidates that cannot fit are reported as over_budget.
 */
export function planOfflineWorkingSet(
  request: OfflineWorkingSetRequest,
  inventory: readonly OfflineWorkingSetObject[],
  mode: OfflineWorkingSetMode = "live",
): OfflineWorkingSetPlan {
  if (!isSafeNonNegativeInteger(request.maxObjects) || !isSafeNonNegativeInteger(request.maxBytes)) {
    throw new RangeError("working set limits must be safe non-negative integers");
  }
  if (
    request.ids.some((id) => typeof id !== "string" || id.length === 0) ||
    new Set(request.ids).size !== request.ids.length
  ) {
    throw new RangeError("working set IDs must be non-empty and unique");
  }

  const byId = new Map<string, OfflineWorkingSetObject>();
  for (const object of inventory) {
    if (
      object.id.length === 0 ||
      byId.has(object.id) ||
      !isSafeNonNegativeInteger(object.bytes) ||
      !["granted", "denied", "missing", "unverified", "over_budget"].includes(object.authorization)
    ) {
      throw new RangeError("working set inventory must have unique IDs and valid byte sizes");
    }
    byId.set(object.id, object);
  }

  let readyObjects = 0;
  let readyBytes = 0;
  const items = request.ids.map((id): OfflineWorkingSetItem => {
    const object = byId.get(id);
    if (!object) return { id, status: "missing" };
    if (mode === "offline") {
      return object.locallyAvailable ? { id, status: "offline_unverified" } : { id, status: "missing" };
    }
    if (object.authorization === "denied") return { id, status: "denied" };
    if (object.authorization === "missing") return { id, status: "missing" };
    if (object.authorization === "over_budget") return { id, status: "over_budget" };
    if (object.authorization === "unverified") return { id, status: "offline_unverified" };
    // Match native readiness: lost local readback is not a budget refusal.
    if (!object.locallyAvailable) return { id, status: "missing" };
    if (readyObjects >= request.maxObjects || object.bytes > request.maxBytes - readyBytes) {
      return { id, status: "over_budget" };
    }
    readyObjects += 1;
    readyBytes += object.bytes;
    return { id, status: "ready" };
  });

  return {
    items,
    requestedObjects: request.ids.length,
    readyObjects,
    readyBytes,
    maxObjects: request.maxObjects,
    maxBytes: request.maxBytes,
  };
}
