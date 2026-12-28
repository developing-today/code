// Project a verified service build for serveRelease. The builder retains
// its signing keys, input resolver and bucket. The publication adapter
// separately authorizes the reader, manifest, demos, source and receipt.
import { reopenRocBuild } from "./roc-build.mjs";

export async function rocReleaseArchive(source, service, publication) {
  return project(await reopenRocBuild(source, service), publication);
}

function project({ packet, wasm, evidence, entry }, publication) {
  const { record, signature } = packet;
  const { app, publisher, buildSha256, expires } = JSON.parse(record);
  const identity = Object.freeze({ app, publisher, buildSha256, artifact: wasm.id,
    source: entry.id, build: evidence.id });
  const current = (reader, signal) => !signal.aborted && Date.now() < expires &&
    publication.allowed(reader, identity) === true;
  const copy = row => ({ file: structuredClone(row.file), bytes: new Uint8Array(row.bytes) });
  return Object.freeze({
    async read(reader, id, signal) {
      if (!current(reader, signal)) return null;
      if (id === wasm.id) return copy(wasm);
      if (id === entry.id)
        return publication.sourceAllowed(reader, id) === true ? copy(entry) : { status: "denied" };
      if (id === evidence.id) return null;
      const item = await publication.read(reader, id, signal);
      if (!current(reader, signal) || item?.file?.format !== "record" ||
          !["id.roc.release/v1", "id.roc.demo/v1"].includes(item.file.label) ||
          !(item.bytes instanceof Uint8Array) || item.bytes.length > 256 << 10) return null;
      return copy(item);
    },
    buildEvidence(reader, id, signal) {
      if (id !== evidence.id || !current(reader, signal) ||
          publication.evidenceAllowed(reader, id) !== true) return null;
      return copy(evidence);
    },
    admission(reader, id, signal) {
      if (id !== wasm.id || !current(reader, signal)) return null;
      return { record, signature: new Uint8Array(signature) };
    },
    async status(reader, id, sha, signal, approval) {
      if (id !== app || sha !== buildSha256 || approval !== record ||
          !current(reader, signal)) return "revoked";
      const decision = await publication.status(reader, identity, signal);
      return current(reader, signal) ? decision : "revoked";
    },
  });
}
