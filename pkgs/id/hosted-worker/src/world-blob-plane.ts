import { FailClosed, type R2BucketLike } from "./routing.ts";

export interface WorldBlobEnv {
  WORLD_BLOBS_US?: R2BucketLike;
  WORLD_BLOBS_EU?: R2BucketLike;
  WORLD_BLOBS_FEDRAMP?: R2BucketLike;
}

export interface WorldBlobOwner {
  jurisdiction: string | null;
}

/** Selects the world-blob bucket from the immutable stored world jurisdiction. */
export function worldBlobsBindingFor(env: WorldBlobEnv, world: WorldBlobOwner): R2BucketLike {
  if (world.jurisdiction === null || world.jurisdiction === "") {
    throw new FailClosed(403, "missing_jurisdiction", "world jurisdiction is missing; failing closed");
  }
  const bucket = env.WORLD_BLOBS_US;
  if (!bucket) {
    throw new FailClosed(503, "world_blobs_unavailable", "world blob bucket is not configured; failing closed");
  }
  return bucket;
}
