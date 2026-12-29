// The operator binds an existing service build to a private backend.
// Refresh the admission through the ordinary authorization path. Never
// accept a submitted module, start a compiler or reuse an expired signature.
import { admitRocBuild } from "../roc-build.mjs";

export function rocBackendArchive(service, binding) {
  const { backend, publisher, source, artifact, build } = structuredClone(binding);
  const { app, publisher: author, compiler } = service;
  if (author !== "u-" + publisher) throw Error("backend-admission-refused");
  const matches = (actor, hash) => actor === publisher && hash === artifact;
  const owns = (actor, id, signer, application) =>
    actor === publisher && id === backend && signer === author && application === app;
  return Object.freeze({
    owns,
    source(actor, entry, hash, origin) {
      return entry === source && matches(actor, hash) && owns(actor, backend, origin.publisher, origin.app) &&
        origin.route === "service-roc" && "content/raw-blake3-256." + origin.build === build &&
        origin.compiler === compiler;
    },
    async artifact(id, actor, hash) {
      if (id !== backend || !matches(actor, hash)) throw Error("backend-admission-refused");
      const packet = await admitRocBuild(source, service);
      const claim = JSON.parse(packet.record);
      if (packet.build !== build || claim.buildSha256 !== artifact || claim.compiler !== compiler ||
          !owns(actor, id, claim.publisher, claim.app)) throw Error("backend-admission-refused");
      return packet;
    },
  });
}
