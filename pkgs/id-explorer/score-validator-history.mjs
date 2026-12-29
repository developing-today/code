// Offline first-party build helper. The release operator pins the complete
// descriptor and guest independently. Never run this on a user submission.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const digest = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const host = path => sha(readFileSync(new URL(path, import.meta.url)));
const abi = "id.roc-web-wasm/v1";

function check(ok) {
  if (!ok) throw Error("Invalid first-party score archive");
}

// Return static module imports for the Worker bundler and the matching
// files to stage beside them. Nothing is written to live release storage.
export function prepareScoreHistory(pins, read) {
  check(Array.isArray(pins) && pins.length > 0 && pins.length <= 32);
  const runtimeSha256 = host("../id/examples/roc-web-wasm/web/runtime.mjs");
  const engineSha256 = host("../id/examples/roc-web-wasm/web/live-session.mjs");
  const servicesSha256 = host("player/club/app-services.mjs");
  const policy = { schema: "id.score.history/v1", runtimeSha256, engineSha256, servicesSha256,
    grammarSha256: host("player/club/score-proof.mjs"), verifierSha256: host("src/score-verifier.mjs") };
  const modules = new Map(), compiled = new Map(), seen = new Set(), imports = [], entries = [], validators = [];
  let total = 0;
  for (const { revision, releaseSha256, appId, appVersion, buildSha256 } of pins) {
    check(typeof revision === "string" && /^[0-9a-f]{40}$/.test(revision) &&
      digest(releaseSha256) && digest(buildSha256) &&
      typeof appId === "string" && /^[a-z0-9][a-z0-9_-]{0,63}$/.test(appId) &&
      typeof appVersion === "string" && /^\d{1,10}(?:\.\d{1,10}){0,2}$/.test(appVersion));
    const key = JSON.stringify([appId, appVersion, buildSha256]);
    check(!seen.has(key));
    seen.add(key);
    const bytes = read("release/" + revision + ".json");
    check(bytes instanceof Uint8Array && bytes.length <= 1 << 20 && sha(bytes) === releaseSha256);
    const doc = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
    check(doc.schema === "id.validator.release/v1" && doc.revision === revision && doc.abi === abi &&
      doc.runtimeSha256 === runtimeSha256 && doc.engineSha256 === engineSha256 &&
      doc.servicesSha256 === servicesSha256 && Array.isArray(doc.apps));
    const matching = doc.apps.filter(app => app.appId === appId);
    check(matching.length === 1 && String(matching[0].version ?? "1") === appVersion &&
      matching[0].buildSha256 === buildSha256 && matching[0].validatorSha256 === buildSha256);
    const file = buildSha256 + ".wasm";
    if (!modules.has(file)) {
      const input = read("sha256/" + file);
      check(input instanceof Uint8Array && input.length > 0 && input.length <= 24 << 20);
      total += input.length;
      check(total <= 64 << 20);
      const body = new Uint8Array(input);
      check(sha(body) === buildSha256);
      // Compile only pinned first-party bytes. No instantiation or guest
      // execution here, and no dynamic Wasm compilation on the Worker.
      const module = new WebAssembly.Module(body);
      check(WebAssembly.Module.imports(module).length === 0);
      compiled.set(file, module);
      imports.push('import m' + buildSha256 + ' from "./' + file + '";');
      modules.set(file, body);
    }
    const evidence = { ...policy, revision, releaseSha256, appId, appVersion,
      buildSha256, validatorSha256: buildSha256, abi };
    validators.push(Object.freeze({ module: compiled.get(file), evidence: Object.freeze(evidence) }));
    entries.push("Object.freeze({ module: m" + buildSha256 + ", evidence: Object.freeze(" +
      JSON.stringify(evidence) + ") })");
  }
  const source = imports.join("\n") + "\nexport default Object.freeze([\n" + entries.join(",\n") + "\n]);\n";
  return { source, modules, validators: Object.freeze(validators) };
}
