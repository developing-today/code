// Test-only bridge. No catalog identities or credentials enter the browser.
import { readFileSync } from "node:fs";
import { graphDocumentRevision, replayDocumentMerge } from "../collab-graph-fork";
import { graphProjection } from "./document-fork";

try {
  const { projection, catalog, evidence } = JSON.parse(readFileSync(0, "utf8"));
  const { record, authority } = JSON.parse(evidence);
  const path = graphProjection(projection);
  const objects = [path.base, path.left, path.right].map((tip) => graphDocumentRevision(path.doc, tip).id);
  const replay = (change: object) => replayDocumentMerge(path, catalog, record, { ...authority, objects, ...change });
  for (const mismatch of [
    { signer: "0".repeat(64) },
    { home: "0".repeat(64) },
    { actor: "different" },
    { objects: [...objects].reverse() },
  ]) {
    let rejected = false;
    try {
      await replay(mismatch);
    } catch {
      rejected = true;
    }
    if (!rejected) throw Error("Untrusted projection");
  }
  const verified = await replay({});
  process.stdout.write(JSON.stringify(verified) + "\n");
} catch {
  process.stderr.write("Editor refused graph decision evidence.\n");
  process.exitCode = 1;
}
