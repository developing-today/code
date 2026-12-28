import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { descriptor, digest } from "../graph/pack.mjs";
import { buildStatement, prepareRocBuild } from "../src/roc-build.mjs";
import { buildSyntheticRocWasmBytes } from "./roc-wasm-fixture.mjs";

const encode = text => new TextEncoder().encode(text);
const hex = buffer => Buffer.from(buffer).toString("hex");
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
const pair = () => crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]);

// Protocol vectors only. The ephemeral test signer authenticates a fixed
// ABI fixture. This test does not claim the source was compiled.
export async function fixture() {
  const builder = await pair(), admission = await pair();
  const files = new Map(), cache = new Map(), visits = [], lookups = [];
  function file(label, data, dependencies = [], library = null) {
    const bytes = typeof data === "string" ? encode(data) : data;
    const value = { kind: "file", format: label.endsWith(".roc") ? "text" : "bytes",
      label, size: bytes.length, hash: digest(bytes), sources: [] };
    const id = descriptor(value);
    files.set(id, { file: value, bytes, dependencies, library, allowed: true,
      evidence: digest(encode("authorization " + id)), expires: Date.now() + 60_000 });
    return id;
  }
  const platform = file("examples/roc-web-wasm/platform.roc",
    await readFile(new URL("../../id/examples/roc-web-wasm/platform.roc", import.meta.url)));
  const host = file("examples/roc-web-wasm/targets/wasm32/host.wasm", Uint8Array.of(0,97,115,109,1,0,0,0));
  const privileged = file("packages/clock/main.roc", "package [Clock] {}", [], "clock");
  const dep = file("apps/checklist/core/main.roc", "package [App] {}", [privileged]);
  const source = file("apps/checklist/web/main.roc",
    await readFile(new URL("../../id/apps/checklist/web/main.roc", import.meta.url)), [dep, platform]);
  const pins = new Map([["clock", sha(files.get(privileged).bytes)]]);
  const service = {
    app: "checklist", publisher: "author", scope: digest(encode("private-1")),
    compiler: sha("pinned-compiler"), platform, host, isolate: sha("sealed-image"),
    builder: hex(await crypto.subtle.exportKey("raw", builder.publicKey)), admissionKey: admission.privateKey,
    pins, budget: { timeMs: 1000, work: 5000, memoryBytes: 8 << 20, outputBytes: 256 << 10 },
    authorizedFile({ id }) { visits.push(id); return files.get(id); },
    status: () => "active",
    archive: {
      get(key) {
        lookups.push(key);
        const stored = cache.get(key);
        return stored && { size: stored.length, arrayBuffer: () => stored.slice().buffer };
      },
      put(key, data, options) {
        assert.deepEqual(options, { onlyIf: { etagDoesNotMatch: "*" } });
        if (!cache.has(key)) cache.set(key, data.slice());
      },
    },
  };
  const wasm = buildSyntheticRocWasmBytes({}, { wants: "{}" });
  async function attest(bytes = wasm, key = builder.privateKey, counters = {}) {
    const { recipe } = await prepareRocBuild(source, service);
    const used = { timeMs: 85, work: 350, memoryBytes: 32768, outputBytes: bytes.length };
    const statement = JSON.parse(await buildStatement(recipe, bytes, Date.now(), used));
    // Exercise the verifier even if an authentic signer reports overuse.
    Object.assign(statement.used, counters);
    const record = JSON.stringify(statement);
    const signature = hex(await crypto.subtle.sign("Ed25519", key, encode(record)));
    return { bytes, record, signature };
  }
  return { source, service, files, file, cache, visits, lookups, privileged, dep, attest, wasm, admission };
}
