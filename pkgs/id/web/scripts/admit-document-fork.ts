// Bundle for the private id graph document-merge adapter. Only the local
// host supplies authority and native paths. The signed decision is data.
import { historyRevision, replayDocumentMerge } from "../src/collab-graph-fork";
import { graphProjection } from "../src/collab-graph-native";

try {
  const chunks: Buffer[] = [];
  let size = 0;
  for await (const chunk of process.stdin) {
    size += chunk.length;
    if (size > 48 * 1024 * 1024) throw Error("Projection too large");
    chunks.push(chunk);
  }
  const { projection, revisions, catalog, authority, decision } = JSON.parse(Buffer.concat(chunks).toString("utf8"));
  const record = JSON.parse(decision);
  if (record.evidence.authorization !== authority.authorization || record.receipt.event.underDispute)
    throw Error("Catalog grant unavailable");
  const path = graphProjection(projection);
  // The signed event can select only an identity independently verified
  // for this native head. The private host supplies all three history rows.
  const { base, parents } = record.signed.event.data;
  const selected = [base, ...parents];
  if (selected.length !== 3 || !Array.isArray(revisions) || revisions.length !== 3)
    throw Error("Missing catalog pins");
  const objects = [path.base, path.left, path.right].map(
    (tip, i) => historyRevision(path.doc, tip, revisions[i], selected[i]).id,
  );
  const reviewed = await replayDocumentMerge(path, catalog, record, { ...authority, objects });
  process.stdout.write(JSON.stringify(reviewed));
} catch {
  process.stderr.write("Editor refused private graph merge.\n");
  process.exitCode = 1;
}
