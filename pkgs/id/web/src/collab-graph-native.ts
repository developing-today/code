// Owner-local previews only. Read from the trusted id process. A saved
// projection cannot establish permission or authorize a publication.
import { mergeGraphDocument, type GraphDivergence, type GraphResolution } from "./collab-graph-merge";

export function graphProjection(input: GraphDivergence) {
  const path = structuredClone(input);
  for (const side of [path.left, path.right]) {
    if (!Array.isArray(side.batches) || side.batches.length > 128) throw Error("Bad native path");
    let remaining = 4 * 1024 * 1024;
    for (const batch of side.batches) {
      if (
        !Array.isArray(batch.frame) ||
        batch.frame.length > Math.min(remaining, 1024 * 1024) ||
        !batch.frame.every((n) => Number.isInteger(n) && n >= 0 && n <= 255)
      )
        throw Error("Bad native frame");
      remaining -= batch.frame.length;
      batch.frame = new Uint8Array(batch.frame);
    }
  }
  return path;
}

export function previewDocumentFork(input: GraphDivergence, args: string[]) {
  const decisions: GraphResolution[] = [];
  for (let i = 0; i < args.length; i += 2) {
    const side = args[i];
    if ((side !== "--left" && side !== "--right") || !args[i + 1]) throw Error("Expected --left ID or --right ID");
    decisions.push({ conflict: args[i + 1], side: side === "--left" ? "left" : "right" });
  }
  const path = graphProjection(input);
  const result = mergeGraphDocument(path, decisions);
  return {
    ...result,
    previewOnly: true,
    original: path.base.pm,
    left: path.left.pm,
    right: path.right.pm,
    decisions,
  };
}
