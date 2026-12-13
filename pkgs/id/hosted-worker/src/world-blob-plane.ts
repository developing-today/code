import { FailClosed, parseJurisdiction, type R2BucketLike, type Jurisdiction } from "./routing.ts";

/** World-owned bytes use their own R2 bindings, separate from user blobs. */
export const WORLD_BLOBS_BINDING_FOR_JURISDICTION = {
  us: "WORLD_BLOBS_US",
  eu: "WORLD_BLOBS_EU",
  fedramp: "WORLD_BLOBS_FEDRAMP",
} as const satisfies Record<Jurisdiction, string>;

export interface WorldBlobsEnv {
  WORLD_BLOBS_US?: R2BucketLike;
  WORLD_BLOBS_EU?: R2BucketLike;
  WORLD_BLOBS_FEDRAMP?: R2BucketLike;
}

/** The immutable stored world identity; never pass a requester's jurisdiction. */
export interface WorldBlobOwner {
  jurisdiction: string | null;
}

/** Select the R2 bucket for the jurisdiction recorded on the world. */
export function worldBlobsBindingFor(env: WorldBlobsEnv, world: WorldBlobOwner): R2BucketLike {
  const jurisdiction = parseJurisdiction(world.jurisdiction);
  const binding = WORLD_BLOBS_BINDING_FOR_JURISDICTION[jurisdiction];
  const bucket = env[binding];
  if (!bucket) {
    throw new FailClosed(
      503,
      "world_blobs_unavailable",
      `no world blob bucket binding ${binding} is configured for jurisdiction ${jurisdiction}; failing closed`,
    );
  }
  return bucket;
}
