// Bundle for the private id graph document-merge adapter. Only the local
// host supplies authority and native paths. The signed decision is data.
import { graphDocumentRevision, replayDocumentMerge } from "../src/collab-graph-fork";
import { graphProjection } from "../src/collab-graph-native";

try {
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of process.stdin) {
    size += chunk.length;
    if (size > 48 * 1024 * 1024) throw Error("Projection too large");
    chunks.push(chunk);
  }
  const { projection, catalog, authority, decision } = JSON.parse(Buffer.concat(chunks).toString("utf8"));
  const record = JSON.parse(decision);
  if (record.evidence.authorization !== authority.authorization || record.receipt.event.underDispute)
    throw Error("Catalog grant unavailable");
  const path = graphProjection(projection);
  const objects = [path.base, path.left, path.right].map((tip) => graphDocumentRevision(path.doc, tip).id);
  const reviewed = await replayDocumentMerge(path, catalog, record, { ...authority, objects });
  process.stdout.write(JSON.stringify(reviewed));
} catch {
  process.stderr.write("Editor refused private graph merge.\n");
  process.exitCode = 1;
}
