import { describe, expect, it } from "vitest";
import {
  documentOfflineReadiness,
  offlineReadinessLabel,
  parseStoredOfflineWorkingSet,
  planOfflineWorkingSet,
  type OfflineWorkingSetObject,
} from "./offline-working-set";

describe("bounded offline working sets", () => {
  it("reports each readiness state in request order without returning object metadata", () => {
    const objects: OfflineWorkingSetObject[] = [
      { id: "public", authorization: "granted", locallyAvailable: true, bytes: 3 },
      { id: "small", authorization: "granted", locallyAvailable: true, bytes: 1 },
      { id: "private", authorization: "denied", locallyAvailable: true, bytes: 9000 },
      { id: "evicted", authorization: "granted", locallyAvailable: false, bytes: 2 },
      { id: "large", authorization: "granted", locallyAvailable: true, bytes: 8 },
      { id: "count-limited", authorization: "granted", locallyAvailable: true, bytes: 1 },
    ];

    const result = planOfflineWorkingSet(
      {
        ids: ["public", "large", "small", "unknown", "private", "evicted", "count-limited"],
        maxObjects: 2,
        maxBytes: 5,
      },
      objects,
    );

    expect(result.items).toEqual([
      { id: "public", status: "ready" },
      { id: "large", status: "over_budget" },
      { id: "small", status: "ready" },
      { id: "unknown", status: "missing" },
      { id: "private", status: "denied" },
      { id: "evicted", status: "missing" },
      { id: "count-limited", status: "over_budget" },
    ]);
    expect(result).toMatchObject({ requestedObjects: 7, readyObjects: 2, readyBytes: 4, maxObjects: 2, maxBytes: 5 });
    expect(JSON.stringify(result)).not.toContain("9000");
    expect(JSON.stringify(result)).not.toContain("locallyAvailable");
  });

  it("is deterministic and never exceeds either request budget across generated inventories", () => {
    // Oracle: for every seeded generated input, the returned ready set is
    // a request-order subsequence of IDs whose trusted byte sizes sum
    // within maxBytes and whose cardinality stays within maxObjects.
    let seed = 0x369;
    const random = (max: number): number => {
      seed = (seed * 1664525 + 1013904223) >>> 0;
      return seed % max;
    };

    for (let sample = 0; sample < 1000; sample += 1) {
      const count = random(12) + 1;
      const ids = Array.from({ length: count }, (_, index) => `object-${index}`);
      const maxObjects = random(count + 1);
      const maxBytes = random(128);
      const objects = ids.map(
        (id): OfflineWorkingSetObject => ({
          id,
          authorization: random(5) === 0 ? "denied" : "granted",
          locallyAvailable: random(4) !== 0,
          bytes: random(40),
        }),
      );
      const request = { ids, maxObjects, maxBytes };
      const first = planOfflineWorkingSet(request, objects);
      const second = planOfflineWorkingSet(request, objects);
      expect(second).toEqual(first);

      const ready = first.items.filter((item) => item.status === "ready");
      const readyBytes = ready.reduce((sum, item) => {
        const object = objects.find((candidate) => candidate.id === item.id);
        return sum + (object?.bytes ?? 0);
      }, 0);
      expect(ready.length).toBeLessThanOrEqual(maxObjects);
      expect(readyBytes).toBeLessThanOrEqual(maxBytes);
      for (const item of ready) {
        const object = objects.find((candidate) => candidate.id === item.id);
        expect(object?.authorization).toBe("granted");
        expect(object?.locallyAvailable).toBe(true);
      }
    }
  });

  it("rejects malformed limits and ambiguous object inventories", () => {
    expect(() => planOfflineWorkingSet({ ids: ["a"], maxObjects: -1, maxBytes: 1 }, [])).toThrow(RangeError);
    expect(() =>
      planOfflineWorkingSet({ ids: ["a"], maxObjects: 1, maxBytes: 1 }, [
        { id: "a", authorization: "granted", locallyAvailable: true, bytes: 1 },
        { id: "a", authorization: "denied", locallyAvailable: false, bytes: 0 },
      ]),
    ).toThrow(RangeError);
    expect(() => planOfflineWorkingSet({ ids: ["a", "a"], maxObjects: 1, maxBytes: 1 }, [])).toThrow(RangeError);
  });
});

describe("per-document offline readiness (#26251)", () => {
  const planFor = (objects: OfflineWorkingSetObject[], ids: string[]) =>
    planOfflineWorkingSet({ ids, maxObjects: 64, maxBytes: 786432 }, objects);
  const granted = (id: string, locallyAvailable = true): OfflineWorkingSetObject => ({
    id,
    authorization: "granted",
    locallyAvailable,
    bytes: 1,
  });

  it("derives ready, partial, and not-cached from the plan", () => {
    const plan = planFor([granted("a"), granted("b", false)], ["a", "b"]);
    expect(documentOfflineReadiness(plan, ["a"])).toBe("ready");
    expect(documentOfflineReadiness(plan, ["a", "b"])).toBe("partial");
    expect(documentOfflineReadiness(plan, ["b"])).toBe("not-cached");
    expect(documentOfflineReadiness(plan, ["never-requested"])).toBe("not-cached");
    expect(documentOfflineReadiness(plan, [])).toBe("not-cached");
  });

  it("never counts denied or unverified objects toward readiness", () => {
    const plan = planFor(
      [
        { id: "secret", authorization: "denied", locallyAvailable: true, bytes: 1 },
        { id: "stale", authorization: "unverified", locallyAvailable: true, bytes: 1 },
      ],
      ["secret", "stale"],
    );
    expect(documentOfflineReadiness(plan, ["secret", "stale"])).toBe("not-cached");
  });

  it("labels each readiness state without overstating it", () => {
    expect(offlineReadinessLabel("ready")).toBe("Available offline");
    expect(offlineReadinessLabel("partial")).toBe("Partially available offline");
    expect(offlineReadinessLabel("not-cached")).toBe("Not available offline");
  });
});

describe("saved working-set request bounds", () => {
  const caps = { version: 1, maxObjects: 64, maxBytes: 786432, savedRecords: {} };

  it("restores a v1 selection at the exact request limits", () => {
    const ids = ["é".repeat(128), ...Array.from({ length: 63 }, (_, index) => `object-${index}`)];
    const saved = { ...caps, ids };
    expect(parseStoredOfflineWorkingSet(JSON.stringify(saved))).toEqual(saved);
  });

  it("rejects saved selections the live request cannot replay even when no records are stored", () => {
    for (const request of [
      { ids: [] },
      { ids: ["", "other"] },
      { ids: ["repeated", "repeated"] },
      { ids: Array.from({ length: 65 }, (_, index) => `object-${index}`) },
      { ids: ["é".repeat(129)] },
      { ids: ["within-limit"], maxObjects: 65 },
      { ids: ["within-limit"], maxBytes: 786433 },
    ]) {
      expect(parseStoredOfflineWorkingSet(JSON.stringify({ ...caps, ...request }))).toBeNull();
    }
  });
});
