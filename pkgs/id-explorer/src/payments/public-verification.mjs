// Start with a trusted operator identity and public reads. In particular
// the alleged authority key in a recording cannot authenticate itself.
import { descriptor, digest } from "../../graph/pack.mjs";
import { graphId } from "./evidence.mjs";
import { verifyRecording } from "./recording.mjs";
import { commitment } from "./signing.mjs";
import { identifier, publicKey } from "./stage.mjs";

function recordFile(bytes, label, sources) {
  return { kind: "file", format: "record", label, hash: digest(bytes), size: bytes.length, sources };
}

export async function verifyPublicPayment({ operator, unit, tx_id, lookup, resolveName, readBlob }) {
  const absent = await verifyRecording(null);
  let field = "lookup";
  try {
    if (!publicKey(operator) || !identifier(unit) || !graphId(tx_id)) return absent;
    const proof = structuredClone(await lookup(unit, tx_id));
    if (!proof?.recording) return absent;
    const id = proof.recording;
    if (!graphId(id)) throw Error();
    field = "content";
    const bytes = await readBlob(id);
    if (!bytes) return absent;
    if (!(bytes instanceof Uint8Array) || bytes.length > 512 << 10) throw Error();
    const parse = data => JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(data));
    const { count, target } = parse(bytes).record.checkpoint;
    if (!Number.isSafeInteger(count) || count < 1 || !graphId(target)) throw Error();
    const file = recordFile(bytes, "id.ledger/transfer-recording/v1", [target]);
    if (descriptor(file) !== id) throw Error();
    field = "checkpoint";
    const name = "u-" + operator + "/ledger/" + commitment("unit", unit).split(".").at(-1) + "/" + count;
    const binding = await resolveName(name);
    if (!binding) return absent;
    if (binding.name !== name || binding.ledgerCheckpoint !== true || binding.target !== target ||
      !graphId(binding.namespaceId) || !graphId(binding.claimId)) throw Error();
    const anchor = await readBlob(target);
    if (!anchor) return absent;
    if (!(anchor instanceof Uint8Array) || anchor.length > 64 << 10 ||
      descriptor(recordFile(anchor, "id.ledger/checkpoint/v1", [])) !== target) throw Error();
    const { record, signature } = parse(anchor);
    if (record.operator !== operator || record.unit !== unit || record.count !== count ||
      !publicKey(record.authority)) throw Error();
    // Reuse the current response only for its own ID. After verifying
    // the signed output set, the recording verifier may also request
    // the previous Class B confirmation for each distinct hold.
    const responses = new Map([[tx_id, proof]]);
    return verifyRecording({ id, file, bytes }, { operator, unit, tx_id, authority: record.authority,
      resolve: path => path === name ? { record, signature, binding } : null,
      async lookup(expected, tx) {
        if (expected !== unit || !graphId(tx)) return null;
        if (!responses.has(tx)) responses.set(tx, structuredClone(await lookup(unit, tx)));
        return responses.get(tx);
      } });
  } catch {
    absent.elements[field] = "broken";
    return absent;
  }
}
