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
  authorization: "granted" | "denied";
  locallyAvailable: boolean;
  /** Trusted encoded byte size; ignored unless authorization is granted. */
  bytes: number;
};

export type OfflineWorkingSetItem = {
  id: string;
  status: "ready" | "missing" | "denied" | "over_budget";
};

export type OfflineWorkingSetPlan = {
  items: OfflineWorkingSetItem[];
  requestedObjects: number;
  readyObjects: number;
  readyBytes: number;
  maxObjects: number;
  maxBytes: number;
};

const isSafeNonNegativeInteger = (value: number): boolean => Number.isSafeInteger(value) && value >= 0;

/**
 * Plan readiness in request order. Missing and denied entries consume no
 * budget. A fitting local object consumes one slot and its encoded bytes;
 * later candidates that cannot fit are reported as over_budget.
 */
export function planOfflineWorkingSet(
  request: OfflineWorkingSetRequest,
  inventory: readonly OfflineWorkingSetObject[],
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
      (object.authorization !== "granted" && object.authorization !== "denied")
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
    if (object.authorization === "denied") return { id, status: "denied" };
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
