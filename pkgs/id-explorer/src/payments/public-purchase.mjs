import { verifyPublicPayment } from "./public-verification.mjs";

// Capture the same exact bytes the public verifier checked. Never read
// the object a second time to decide which leg or amount it represents.
export async function readPurchasePayment(unit, tx_id, { lookup, resolveName, readBlob }, policy) {
  let id, bytes, reversalAt;
  const report = await verifyPublicPayment({
    operator: policy.owner, unit, tx_id,
    async lookup(name, tx) {
      const proof = structuredClone(await lookup(name, tx));
      if (tx === tx_id && unit === name) {
        id = proof?.recording;
        reversalAt = proof?.record?.reversal_at;
      }
      return proof;
    },
    async resolveName(name) {
      const row = structuredClone(await resolveName(name));
      return row?.namespaceId === policy.namespace ? row : null;
    },
    async readBlob(ref) {
      const raw = await readBlob(ref);
      if (raw instanceof Uint8Array && raw.length <= 512 << 10 && ref === id) {
        bytes = new Uint8Array(raw);
        return bytes;
      }
      return raw;
    },
  });
  if (!report.verified || report.elements.amounts !== "verified") return { report };
  const { record } = JSON.parse(new TextDecoder().decode(bytes));
  return { id, report, record, reversalAt };
}
