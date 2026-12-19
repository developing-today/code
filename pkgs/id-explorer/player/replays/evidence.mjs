// A copied receipt carries the immutable ID of its replay. Do not follow
// any URLs inside its payload, including the original host's replay URL.
const hex64 = /^[a-f0-9]{64}$/;
const digest = async bytes => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", bytes)),
  x => x.toString(16).padStart(2, "0")).join("");
const decode = bytes => JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));

export async function verifiedEnvelope({ id, bytes }, key, inspect) {
  if (!hex64.test(id) || bytes.byteLength > 4194304 || await digest(bytes) !== id ||
      await inspect(bytes, key) !== "official") throw Error("Object ID or signature mismatch.");
  const object = decode(bytes);
  if (object.kind !== "receipt" && object.kind !== "run") throw Error("This object has no replay.");
  const payload = decode(Uint8Array.from(atob(object.payload), c => c.charCodeAt(0)));
  return { kind: object.kind, payload };
}

export async function openEvidence(selected, key, inspect, fetchById) {
  const object = await verifiedEnvelope(selected, key, inspect);
  let run = object.payload;
  let receipt;
  if (object.kind === "receipt") {
    receipt = run;
    if (receipt?.format !== "id.run.receipt/v1" || !hex64.test(receipt.objectId))
      throw Error("No attached public replay.");
    const id = receipt.objectId;
    const linked = await verifiedEnvelope({ id, bytes: await fetchById(id) }, key, inspect);
    if (linked.kind !== "run" || receipt.runId !== linked.payload?.header?.runId)
      throw Error("Linked object is not the recorded run.");
    run = linked.payload;
  }
  if (run?.header?.format !== "id.run/v1" || !Array.isArray(run.frames))
    throw Error("This player cannot read the recorded format.");
  return { format: run.header.format, header: run.header, frames: run.frames,
    summary: receipt ? { receipt } : {} };
}
