// Private, first-party player. Only the host's offline registry supplies
// precompiled guests. A run, its receipt and graph replies are data only.
import {
  RUN_EXPORT_FORMAT, RUN_MAX_BYTES, RunSession, canonicalRunJson, exportRunJson,
  reimportRunBundle, verifyRunTranscript,
} from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp, parseTickIntervals } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { descriptor, digest } from "../graph/pack.mjs";
import { MAX_ANSWER, validGraphRequest } from "../player/graph-read.mjs";
import { pageArgs } from "../player/graph-pages.mjs";
import { replayPageAnswers } from "../player/graph-page-session.mjs";

const encode = text => new TextEncoder().encode(text);
const clone = data => JSON.parse(canonicalRunJson(data));
const hash = value => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
const token = value => typeof value === "string" && /^[a-z0-9._-]{1,64}\/v[1-9]\d{0,5}$/.test(value);
const check = (ok, reason) => {
  if (!ok) throw Object.assign(new Error(reason), { reason });
};
const fields = (obj, keys) => obj && Object.keys(obj).length === keys.length &&
  keys.every(key => Object.hasOwn(obj, key));

function graphRequest(request, pages = false) {
  check(fields(request, ["cap", "args", "id"]) && request.cap === "graph.get" &&
    (validGraphRequest(request.args) || (pages && pageArgs(request.args))), "unsupported-effect");
}

// A scalar graph.get returns a byte hash, even when asked for the graph
// ID of a file. Prove that extra edge against held descriptors only.
function graphAnswer(args, value, files) {
  const keys = ["ref", "encoding", "data", "size"];
  if (args.name) keys.push("name", "version", "via");
  check(fields(value, keys) && typeof value.data === "string" && value.data.length <= 65536 &&
    ["base64", "utf8"].includes(value.encoding) && encode(canonicalRunJson(value)).length <= 64000,
    "invalid-answer");
  const bytes = value.encoding === "utf8" ? encode(value.data) :
    Uint8Array.from(atob(value.data), char => char.charCodeAt(0));
  check(bytes.length <= MAX_ANSWER && bytes.length === value.size && digest(bytes) === value.ref,
    "invalid-answer");
  if (args.ref) {
    const file = files.get(args.ref);
    check(file ? file.hash === value.ref && file.size === value.size : args.ref === value.ref, "changed-content");
    return;
  }
  check(value.name === args.name && (value.version === null ||
    (typeof value.version === "string" && validGraphRequest({ name: args.name, version: value.version }))) &&
    (args.version === undefined || value.version === args.version) &&
    [args.version === undefined ? "newest" : "version", "kept"].includes(value.via), "changed-name");
}

function select(archive, header) {
  const matches = archive.filter(({ evidence: e }) => e.appId === header.appId &&
    e.appVersion === header.appVersion && e.buildSha256 === header.buildSha256);
  check(matches.length === 1, "missing-release");
  const { evidence: release, module } = matches[0];
  check(release.abi === "id.roc-web-wasm/v1" && hash(release.buildSha256) &&
    release.validatorSha256 === release.buildSha256 && hash(release.releaseSha256) &&
    typeof release.revision === "string" && /^[0-9a-f]{40}$/.test(release.revision) &&
    module instanceof WebAssembly.Module && WebAssembly.Module.imports(module).length === 0,
    "invalid-release");
  return { release, module };
}

// Index by issue order, not completion order or request ID. A guest may
// reuse IDs or issue the same read twice and receive different answers.
function indexReads(frames, files, pages) {
  const reads = [], pending = new Map();
  for (const { kind, payload, seq } of frames) {
    const mark = payload.effect;
    if (kind === "checkpoint" && mark?.op === "issue") {
      graphRequest(mark.request, pages);
      check(!pending.has(mark.id) && reads.length < 128, "effect-budget");
      const row = { request: mark.request, issue: seq };
      pending.set(mark.id, row);
      reads.push(row);
    } else if (kind === "host_event") {
      const row = pending.get(mark?.id);
      check(row && payload.event?.cap === "result", "missing-issue");
      pending.delete(mark.id);
      row.completion = seq;
      if (pageArgs(row.request.args)) {
        check(mark.op === "resolve", "missing-answer");
        row.answer = payload.event.value;
      } else if (mark.op === "resolve") {
        graphAnswer(row.request.args, payload.event.value, files);
        row.answer = payload.event.value;
      } else {
        check(mark.op === "reject" && ["not_found", "unavailable"].includes(payload.event.value?.error),
          "withheld-answer");
        row.miss = payload.event.value.error;
      }
    }
  }
  check(!pending.size, "missing-answer");
  return reads;
}

// Never trust a supplied list of IDs or a cursor as evidence. The host
// selects the private journal by the original release and export digest.
// Check even when every page effect has disappeared from the transcript.
async function verifyPages(retainedPages, context, reads) {
  const rows = reads.filter(row => pageArgs(row.request.args)).sort((a, b) => a.completion - b.completion);
  const held = retainedPages(clone(context));
  if (!held && rows.length === 0) return;
  check(Array.isArray(held?.replay) && held.replayRef, "missing-page-journal");
  check(held.admission?.app === context.release.appId &&
    held.admission.buildSha256 === context.release.buildSha256, "changed-release");
  const answers = await replayPageAnswers(held, rows.map(row => row.request))
    .catch(() => check(false, "invalid-page-journal"));
  for (const [i, row] of rows.entries())
    check(canonicalRunJson(row.answer) === canonicalRunJson(answers[i]), "changed-page");
}

function bindingFor(args, binding) {
  return args.name ? typeof binding === "string" && validGraphRequest({ ref: binding }) : binding === args.ref;
}

function provenance(bundle, release, reads) {
  if (bundle.header.modeRoot !== "historical") return false;
  const origin = bundle.frames[0].payload.historical;
  check(origin?.schema === "id.historical-play/v1" && typeof origin.retracted === "boolean" &&
    hash(origin.source?.sha256) &&
    typeof origin.source.runId === "string" && origin.source.runId !== bundle.header.runId &&
    canonicalRunJson(origin.release) === canonicalRunJson(release), "missing-origin");
  for (const row of reads) {
    const frame = bundle.frames[row.completion - 1];
    const decision = frame.payload.provenance;
    check(decision?.seq === row.completion && decision.id === row.request.id && decision.at === frame.nowMs &&
      row.answer && decision.ref === row.answer.ref, "missing-provenance");
    const common = ["seq", "id", "at", "ref", "source", "reason"];
    if (decision.source === "recorded") {
      check(fields(decision, [...common, "completion"]) &&
        Number.isSafeInteger(decision.completion) && decision.completion > 1 &&
        decision.reason === null, "missing-provenance");
    } else {
      const current = decision.source === "current";
      check(fields(decision, [...common, "reader", "binding", ...(current ? ["compatible"] : [])]) &&
        (current ? ["unavailable", "not-configured"].includes(decision.compatible) &&
          row.answer.via !== "kept" : decision.source === "compatible") && token(decision.reader) &&
        ["unavailable", "not_found", "new-request"].includes(decision.reason) &&
        bindingFor(row.request.args, decision.binding), "missing-provenance");
    }
    row.decision = decision;
  }
  return origin.retracted;
}

function guard(local, context, reads) {
  let retracted = false;
  for (const read of [null, ...reads]) {
    const evidence = read?.answer ? { ...read, answer: { ...read.answer } } : read;
    if (evidence?.answer) delete evidence.answer.data;
    const verdict = local(clone({ ...context, read: evidence }));
    check(verdict !== "quarantined", "quarantined");
    check(verdict !== "retracted", "retracted");
    check(verdict === "active" || verdict === "local-retracted", "withheld");
    retracted ||= verdict === "local-retracted";
  }
  return retracted;
}

const replay = (bundle, module) => verifyRunTranscript(bundle, {
  createGuest: seed => WebWasmApp.fromModule(module, seed, bundle.header),
  expectedBuildSha256: bundle.header.buildSha256, requireEffects: true,
  parseTickIntervals, yieldAsync: false, maxCpuMs: 5000,
});

// local is a synchronous, fail-closed check of held evidence, including
// eligibility, local safety and the original name-to-content association.
// Only the new session can reach an adapter or a current graph reader.
export function historicalPlayer({ archive, local, allow, adapter, current, descriptors = [],
  beforeRead, maxBytes, retainedPages }) {
  const files = new Map();
  for (const file of descriptors) {
    check(file.kind === "file", "invalid-descriptor");
    files.set(descriptor(file), { hash: file.hash, size: file.size });
  }
  const inventory = archive.map(({ evidence, module }) => ({ evidence: clone(evidence), module }));
  async function inspect(text, pages) {
    check(typeof text === "string" && text.length <= RUN_MAX_BYTES &&
      encode(text).length <= RUN_MAX_BYTES, "size-limit");
    const { bundle, sha256, format } = reimportRunBundle(text);
    check(format === RUN_EXPORT_FORMAT && bundle.frames.at(-1)?.kind === "end", "incomplete-run");
    const { release, module } = select(inventory, bundle.header);
    const context = { release, source: { runId: bundle.header.runId, sha256 } };
    const reads = indexReads(bundle.frames, files, !!pages && bundle.header.modeRoot !== "historical");
    const priorRetraction = provenance(bundle, release, reads);
    const safety = () => guard(local, context, reads);
    let retracted = safety() || priorRetraction;
    if (pages) {
      await verifyPages(pages, context, reads);
      retracted = safety() || retracted;
    }
    const proof = await replay(bundle, module);
    check(proof.verified && proof.ended, proof.status);
    return { header: bundle.header, context, reads, safety, module,
      status: { status: "exact", finalStateHash: proof.finalStateHash, retracted: safety() || retracted, publishable: false } };
  }

  async function exact(text) {
    try {
      return (await inspect(text, retainedPages)).status;
    } catch (error) {
      const reason = error?.reason ?? "invalid-transcript";
      if (reason === "retracted") return { status: "inspection-only", reason, retracted: true, publishable: false };
      return { status: reason === "quarantined" ? "inspection-only" : "incomplete", reason, publishable: false };
    }
  }

  async function play(text, seed = 0n) {
    const { header, context, reads, safety, module, status } = await inspect(text);
    safety();
    const { appId, appVersion, buildSha256, settings } = header;
    check(typeof seed === "bigint" && seed === BigInt.asUintN(64, seed), "invalid-seed");
    const guest = await WebWasmApp.fromModule(module, seed, header);
    const run = new RunSession({ appId, appVersion, buildSha256, settings, seed, guest, maxBytes,
      modeRoot: "historical", consent: { privateArchive: false, publicGraph: false, replicate: false } });
    check(run.runId !== header.runId, "duplicate-run");
    const remaining = reads.slice(), used = [], decisions = [];
    let retracted = status.retracted, busy = false, closed = false;
    function permitted(request, source, reader = null) {
      check((!retracted || source === "recorded") &&
        allow?.(clone({ ...context, runId: run.runId, request, tier: source, reader })) === true, "read-denied");
    }
    function eligible() {
      const held = safety(), selected = guard(local, context, used);
      retracted = held || selected || retracted;
      for (const { request, decision } of used) permitted(request, decision.source, decision.reader);
      check(!run.truncated, "run-budget");
    }
    function authorize(request, source, reader) {
      eligible();
      permitted(request, source, reader);
    }

    async function answer(request) {
      const key = canonicalRunJson(request.args);
      const i = remaining.findIndex(row => canonicalRunJson(row.request.args) === key);
      const [row] = i < 0 ? [] : remaining.splice(i, 1);
      if (row?.answer) {
        authorize(request, "recorded");
        return { answer: row.answer, decision: { source: "recorded", completion: row.completion, reason: null } };
      }
      const reason = row?.miss ?? "new-request";
      for (const [source, reader] of [["compatible", adapter], ["current", current]]) {
        if (!reader) continue;
        const id = reader.id;
        check(token(id), "unversioned-reader");
        if (beforeRead) await beforeRead();
        authorize(request, source, id);
        const result = await reader.read(clone(request.args), clone(context.release));
        authorize(request, source, id);
        if (result === null && source === "compatible") continue;
        check(result, "missing-answer");
        check(fields(result, ["answer", "binding"]), "invalid-answer");
        const { answer, binding } = clone(result);
        graphAnswer(request.args, answer, files);
        check(bindingFor(request.args, binding), "missing-binding");
        check(source !== "current" || answer.via !== "kept", "stale-answer");
        return { answer, decision: { source, reader: id, binding, reason,
          ...(source === "current" ? { compatible: adapter ? "unavailable" : "not-configured" } : {}) } };
      }
      throw Object.assign(Error("missing-answer"), { reason: "missing-answer" });
    }

    async function settle() {
      for (;;) {
        const calls = run.issueEffects(request => { graphRequest(request); return true; });
        if (!calls.length) return;
        check(used.length + calls.length <= 128, "effect-budget");
        for (const call of calls) {
          const { request } = call;
          const { answer: value, decision } = await answer(request);
          used.push({ request, answer: value, decision });
          eligible();
          const frame = call.resolve(value);
          check(frame, "run-budget");
          decisions.push({ seq: frame.seq, id: request.id, ref: value.ref, at: frame.nowMs, ...decision });
        }
      }
    }

    async function step(update) {
      check(!busy && !closed, "inactive");
      busy = true;
      try {
        eligible();
        update();
        await settle();
        eligible();
        const viewText = guest.view();
        check(viewText.length <= 262144, "view-budget");
        const intervals = parseTickIntervals(guest.wants()).slice(0, 8);
        return { viewText, intervals, decisions: clone(decisions), retracted, publishable: false };
      } catch (error) {
        closed = true;
        throw error;
      } finally {
        busy = false;
      }
    }

    const initial = await step(() => run.start({ payload: { historical: {
      schema: "id.historical-play/v1", ...context, retracted,
    } } }));
    return Object.freeze({
      initial, runId: run.runId, recheck: eligible,
      input: text => step(() => {
        check(typeof text === "string" && text.length <= 65536, "invalid-input");
        run.input(text);
      }),
      tick: interval => step(() => {
        check(parseTickIntervals(guest.wants()).slice(0, 8).includes(interval), "invalid-tick");
        run.tick({ interval });
      }),
      async end() {
        check(!busy && !closed, "inactive");
        closed = true;
        eligible();
        run.end();
        eligible();
        // Annotate the new export only. Native issue and result payloads
        // stay intact and verification consumes the original effect order.
        const bundle = run.exportBundle();
        for (const item of decisions) bundle.frames[item.seq - 1].payload.provenance = item;
        const origin = bundle.frames[0].payload.historical;
        let transcript;
        // The export has its own run ID and digest. Either its local
        // proof or the final source check may newly flag a retraction.
        // The label only moves to true, so at most one recheck is needed.
        do {
          origin.retracted = retracted;
          bundle.summary.totalBytes = [bundle.header, ...bundle.frames].reduce((size, row) =>
            size + encode(canonicalRunJson(row)).length, 0);
          transcript = exportRunJson(bundle);
          const proof = await exact(transcript);
          check(proof.status === "exact", proof.reason);
          retracted ||= proof.retracted;
          eligible();
        } while (origin.retracted !== retracted);
        return { transcript, decisions: clone(decisions), retracted, publishable: false };
      },
    });
  }
  return Object.freeze({ exact, play });
}
