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

// A peer file can only resolve its links from this selection. Never use a URL
// embedded in the envelope, including when the second object is missing.
export async function openPeerFiles(files, publicKey, inspect) {
  if (!hex64.test(publicKey)) throw Error("Enter a 64-character public key you trust.");
  if (files.length < 1 || files.length > 2) throw Error("Choose a run and optionally its receipt.");
  const selected = new Map();
  let receipt, run;
  for (const file of files) {
    if (!file.size || file.size > 4194304) throw Error("Each object must be between 1 byte and 4 MiB.");
    const bytes = new Uint8Array(await file.arrayBuffer());
    const id = await digest(bytes);
    const item = { id, bytes };
    const object = await verifiedEnvelope(item, { publicKey }, inspect);
    if (object.kind === "receipt") {
      if (receipt) throw Error("Select only one receipt.");
      receipt = item;
    } else {
      if (run) throw Error("Select only one run.");
      run = item;
    }
    selected.set(id, bytes);
  }
  if (!run) throw Error("Choose the run object alongside its receipt.");
  return openEvidence(receipt || run, { publicKey }, inspect, id => {
    if (!selected.has(id)) throw Error("This receipt references a different run.");
    return selected.get(id);
  });
}
