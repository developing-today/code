// Official score authority is the host's immutable, precompiled release registry.
// Untrusted evidence and the legacy replay verifier never supply executable code.
import { canonicalRunJson, sha256HexSync, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp, parseTickIntervals } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { prepareCompetition, finishCompetition } from "./score-boards.mjs";
export { terminalPoints } from "../player/club/app-services.mjs";
import { bricksCombo, bricksPolicy, hasSoloBoard, scoreSimulation } from "../player/club/app-services.mjs";
import { publicScoreRun } from "../player/club/score-proof.mjs";
import { isVmRunHeader, verifyVmRun } from "./vm-score-verifier.mjs";
import {
  extractVerifiedRocScore,
  getRocValidatorManifestEntry,
  isManifestScoringRocApp,
  listManifestScoringRocApps,
  loadRocValidatorsManifest,
} from "./roc-score-extractor.mjs";
export {
  isVmRunHeader,
  verifyVmRun,
  extractVerifiedRocScore,
  getRocValidatorManifestEntry,
  isManifestScoringRocApp,
  listManifestScoringRocApps,
  loadRocValidatorsManifest,
};

const digest = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const validIdToken = (value, max = 128) =>
  typeof value === "string" && /^[a-zA-Z0-9][a-zA-Z0-9_.:/-]{0,127}$/.test(value) && value.length <= max;
const isPlainObj = value =>
  value !== null && typeof value === "object" && !Array.isArray(value) &&
  [Object.prototype, null].includes(Object.getPrototypeOf(value));
const onlyKeys = (obj, allowed) =>
  isPlainObj(obj) && Object.keys(obj).every(key => allowed.includes(key));
const hash = data => sha256HexSync(canonicalRunJson(data));
export const scoreGame = id => id === "pacifism" || hasSoloBoard(id);
export const isVerifiedRocApp = id => scoreGame(id) || isManifestScoringRocApp(id);

const EFFECT_FRAME_KEYS = ["seq", "kind", "dtMs", "nowMs", "seat", "offline", "payload", "stateHash"];
const ISSUE_EFFECT_KEYS = ["op", "stream", "id", "tick", "order", "request"];
const DONE_EFFECT_KEYS = ["op", "stream", "id", "tick", "order"];
const RESULT_EVENT_KEYS = ["cap", "id", "ok", "value"];
const DONE_OPS = new Set(["resolve", "reject", "cancel"]);

// Validate paired pure-mocked external effect frames matching live-session.mjs's
// effectMark / resultEvent schema. Any unpaired, undeclared, non-result, or
// out-of-order effect frame fails closed so the caller rejects as ineligible_practice.
export function inspectMockedEffects(frames) {
  const fail = reason => ({ ok: false, reason, count: 0, streams: [], allSameTick: false, coreFrames: [] });
  if (!Array.isArray(frames) || !frames.length) return fail("empty");
  try {
    const pending = new Map();
    const streams = new Set();
    const coreFrames = [];
    let ticks = 0;
    let order = 0;
    let count = 0;
    let allSameTick = true;

    for (let i = 0; i < frames.length; i++) {
      const f = frames[i];
      if (!isPlainObj(f) || f.seq !== i + 1) return fail("invalid_seq");
      if (f.payload?.bootstrap?.some(b => b?.hostEvent)) return fail("bootstrap_host_event");
      if (f.payload?.preInputs?.length > 8) return fail("pre_inputs_limit");

      if (f.kind === "checkpoint") {
        if (!onlyKeys(f, EFFECT_FRAME_KEYS) || ![0, 1].includes(f.seat) ||
            !Number.isSafeInteger(f.dtMs) || f.dtMs < 0 ||
            !Number.isSafeInteger(f.nowMs) || f.nowMs < 0 ||
            typeof f.offline !== "boolean" ||
            (f.stateHash !== undefined && !digest(f.stateHash)) ||
            !onlyKeys(f.payload, ["effect"])) {
          return fail("undeclared_checkpoint");
        }
        const eff = f.payload.effect;
        if (!onlyKeys(eff, ISSUE_EFFECT_KEYS) || eff.op !== "issue" ||
            !validIdToken(eff.stream) || !validIdToken(eff.id) ||
            !Number.isSafeInteger(eff.tick) || eff.tick !== ticks ||
            !Number.isSafeInteger(eff.order) || eff.order !== order ||
            !isPlainObj(eff.request) || eff.request.id !== eff.id || eff.request.cap !== eff.stream ||
            pending.has(eff.id)) {
          return fail("invalid_effect_issue");
        }
        canonicalRunJson(eff.request);
        pending.set(eff.id, { stream: eff.stream, tick: eff.tick });
        streams.add(eff.stream);
        order++;
        continue;
      }

      if (f.kind === "host_event") {
        if (!onlyKeys(f, EFFECT_FRAME_KEYS) || ![0, 1].includes(f.seat) ||
            !Number.isSafeInteger(f.dtMs) || f.dtMs < 0 ||
            !Number.isSafeInteger(f.nowMs) || f.nowMs < 0 ||
            typeof f.offline !== "boolean" ||
            (f.stateHash !== undefined && !digest(f.stateHash)) ||
            !onlyKeys(f.payload, ["effect", "event"])) {
          return fail("live_only_host_event");
        }
        const eff = f.payload.effect;
        const ev = f.payload.event;
        if (!onlyKeys(eff, DONE_EFFECT_KEYS) || !DONE_OPS.has(eff.op) ||
            !validIdToken(eff.stream) || !validIdToken(eff.id) ||
            !Number.isSafeInteger(eff.tick) || eff.tick !== ticks ||
            !Number.isSafeInteger(eff.order) || eff.order !== order) {
          return fail("invalid_effect_completion");
        }
        const entry = pending.get(eff.id);
        if (!entry || entry.stream !== eff.stream) return fail("unpaired_effect_completion");
        if (!onlyKeys(ev, RESULT_EVENT_KEYS) || ev.cap !== "result" || ev.id !== eff.id ||
            ev.ok !== (eff.op === "resolve") || !Object.hasOwn(ev, "value")) {
          return fail("invalid_result_event");
        }
        if (eff.op === "cancel" && canonicalRunJson(ev.value) !== canonicalRunJson({ cancelled: true })) {
          return fail("invalid_cancel_value");
        }
        canonicalRunJson(ev.value);
        pending.delete(eff.id);
        if (entry.tick !== eff.tick) allSameTick = false;
        count++;
        order++;
        continue;
      }

      if (f.payload?.effect !== undefined) return fail("misplaced_effect");
      if (f.kind === "tick") {
        ticks++;
        order = 0;
      }
      coreFrames.push({ ...f, seq: coreFrames.length + 1 });
    }

    if (pending.size > 0) return fail("unpaired_effect_issue");
    return { ok: true, count, streams: [...streams].sort(), allSameTick, coreFrames };
  } catch {
    return fail("malformed_effect");
  }
}

// Rotate the challenge inside the same SQLite transaction as each contiguous
// batch. A missed window or missing challenge permanently ends live candidacy.
// This attests to timing of authenticated delivery, never to human input.
export function advanceWitness(previous, token, frames, now, start) {
  if (!previous?.tickDue || token !== previous.token || now <= previous.last || now - previous.last > 2000 ||
      frames.some(f => f.offline || !Number.isSafeInteger(f.nowMs) ||
        Math.abs((f.nowMs - start) - (now - previous.start)) > 1500)) return null;
  // The player batches at 550 ms. Allow the same 1.5 s of slack as the
  // delivery clock, once per timer, never once per batch. Each timer can
  // already be partway through a period when the previous batch arrives.
  const due = { ...previous.tickDue };
  for (const interval of Object.keys(due)) {
    if (due[interval] <= previous.last - Math.max(16, Number(interval))) delete due[interval];
  }
  for (const frame of frames) {
    if (frame.kind !== "tick") continue;
    const interval = frame.payload?.interval;
    if (!Number.isSafeInteger(interval) || interval < 1 || interval > 3600000) return null;
    const period = Math.max(16, interval);
    due[interval] = Math.max(due[interval] ?? previous.start, previous.last - period) + period;
    if (due[interval] > now + 1500 || Object.keys(due).length > 8) return null;
  }
  const count = previous.count + 1;
  return {
    start: previous.start, last: now, count, tickDue: due, token: crypto.randomUUID(),
    chain: hash([previous.chain, now, frames[0].seq, frames.at(-1).seq, hash(frames)]),
  };
}

export function beginWitness(now) {
  return { start: now, last: now, count: 0, tickDue: {}, token: crypto.randomUUID(), chain: hash([now]) };
}

const reject = (status, statusCode = 200, extra = {}) => ({
  statusCode,
  result: { ok: statusCode === 200, status, verified: false, replayed: false,
    score: null, trust: "self_reported", ...extra },
});

function supported(release) {
  return release?.module instanceof WebAssembly.Module && digest(release.buildSha256) &&
    digest(release.validatorSha256) && release.abi === "id.roc-web-wasm/v1" &&
    typeof release.revision === "string" && /^[0-9a-f]{40}$/.test(release.revision) &&
    WebAssembly.Module.imports(release.module).length === 0;
}

// The v1 transcript pins a game, version and guest digest. It carries no
// revision. Never resolve ambiguous tuples by date, order or an uploaded ID.
function selectValidator(header, env) {
  const current = env?.RUN_VALIDATORS?.[header.appId];
  if (!supported(current)) return reject("unsupported");
  const installed = current.buildSha256 === header.buildSha256 &&
    (current.appVersion === undefined || current.appVersion === header.appVersion);
  const history = env.RUN_VALIDATOR_HISTORY;
  if (history === undefined) return installed ? { release: current } : reject("build_mismatch", 422);
  if (!Array.isArray(history) || !Object.isFrozen(history) || history.length > 32)
    return reject("unsupported");
  const matches = history.filter(entry => entry?.evidence?.appId === header.appId &&
    entry.evidence.appVersion === header.appVersion && entry.evidence.buildSha256 === header.buildSha256);
  if (!matches.length) return installed ? { release: current } : reject("build_mismatch", 422);
  if (installed || matches.length !== 1) return reject("ambiguous_release", 422);
  const [entry] = matches, { module, evidence } = entry;
  const release = { ...evidence, module };
  if (!Object.isFrozen(entry) || !Object.isFrozen(evidence) || !supported(release) ||
      evidence.schema !== "id.score.history/v1" || evidence.buildSha256 !== evidence.validatorSha256 ||
      ![evidence.releaseSha256, evidence.runtimeSha256, evidence.engineSha256,
        evidence.servicesSha256, evidence.grammarSha256, evidence.verifierSha256].every(digest))
    return reject("unsupported");
  return { release, evidence };
}

function permitted(env, evidence) {
  if (!evidence) return true;
  try { return env.allowHistoricalScore?.(evidence) === true; } catch { return false; }
}

// Check continued availability of the operator-pinned descriptor. The
// archive cannot select a module or supply JavaScript, Wasm or a grant.
async function available(env, evidence) {
  try {
    const item = await env.PACKAGES.get("validators-v1-release-" + evidence.revision + ".json");
    if (!Number.isSafeInteger(item?.size) || item.size <= 0 || item.size > 1 << 20) return false;
    const bytes = await item.arrayBuffer();
    return bytes.byteLength === item.size && sha256HexSync(bytes) === evidence.releaseSha256;
  } catch { return false; }
}

// Called on the stored owner's bundle. Never accept issuer, witness state,
// owner, timestamps or a validator from the upload or a queue message.
export async function verifyScore(bundle, env, context = null) {
  const { header, frames } = bundle;
  const id = header.appId;
  if (!scoreGame(id) && isVmRunHeader(header, bundle.row)) {
    const vmRes = await verifyVmRun({
      env,
      header,
      frames,
      romBytes: context?.romBytes ?? null,
      untrustedRomSource: Boolean(context?.untrustedRomSource),
      watchDescriptor: context?.watchDescriptor ?? null,
      boardId: context?.boardId ?? bundle.row?.board_id ?? null,
      maxFrames: context?.maxFrames,
      verifyCheckpoints: context?.verifyCheckpoints,
      hostBackend: context?.hostBackend,
      allowDynamicWasm: context?.allowDynamicWasm,
      ...(typeof context?.enableTelemetry === "boolean" ? { enableTelemetry: context.enableTelemetry } : {}),
      vmCoreModules: context?.vmCoreModules ?? env?.VM_CORE_MODULES ?? null,
      owner: context?.owner ?? null,
      receivedAt: context?.receivedAt ?? bundle.row?.received_at ?? null,
    });
    const statusCode = vmRes.ok
      ? 200
      : vmRes.status === "issuer_unavailable" || vmRes.status === "signature_failed"
        ? 503
        : ["missing_rom_bytes", "requires_container_verifier", "pool_excluded", "core_module_unavailable"].includes(vmRes.status)
          ? 200
          : 422;
    return { statusCode, result: vmRes };
  }
  const selection = selectValidator(header, env);
  if (!selection.release) return selection;
  const { release, evidence: historical } = selection;
  if (!frames?.length || frames.at(-1)?.kind !== "end" || !digest(frames.at(-1).stateHash) ||
      !digest(frames[0].stateHash)) return reject("missing_evidence", 422);
  if (frames.length > 4096 || bundle.row?.total_bytes > 2 * 1024 * 1024)
    return reject("partial_budget");

  const mocked = inspectMockedEffects(frames);
  if (!mocked.ok) return reject("ineligible_practice");

  // Validate non-effect frames against the public input grammar (private runs
  // too; real consent controls publication and replication). When a run only
  // contains start + paired mocked effects + end, check start/end via a
  // synthetic inert pause frame so publicScoreRun's >=3 frame rule still applies.
  const grammarFrames = mocked.coreFrames.length === 2 && mocked.count > 0
    ? [
        mocked.coreFrames[0],
        { seq: 2, kind: "pause", dtMs: 0, nowMs: mocked.coreFrames[0].nowMs, seat: 0, offline: false, payload: {} },
        { ...mocked.coreFrames[1], seq: 3 },
      ]
    : mocked.coreFrames;
  if (!publicScoreRun({ header: { ...header, consent: { ...header.consent, publicGraph: true } }, frames: grammarFrames }))
    return reject("ineligible_practice");

  if (historical) {
    if (!permitted(env, historical)) return reject("ineligible_practice");
    if (mocked.count) {
      // Only an operator-enrolled competition may request historical
      // graph simulation. Its independent evidence gate must still issue
      // the competition receipt. The legacy receipt path refuses below.
      try {
        if (mocked.streams.length !== 1 || mocked.streams[0] !== "graph.get" ||
            header.consent.privateArchive !== true || header.consent.publicGraph !== true ||
            header.consent.replicate === true ||
            context?.competition?.acceptsArchive?.(historical, context.inputSetup, context.owner, header.runId) !== true)
          return reject("ineligible_practice");
      } catch { return reject("ineligible_practice"); }
    }
    if (!await available(env, historical)) return reject("missing_evidence", 422);
    if (!permitted(env, historical)) return reject("ineligible_practice");
  }
  const validatorId = release.validatorId ?? release.validatorObjectId ?? release.validatorSha256;
  const effectProvenance = mocked.count > 0 ? {
    mockedEffects: true,
    mockedEffectCount: mocked.count,
    mockedEffectStreams: mocked.streams,
    sameTickMockResponses: true,
    allSameLogicalTick: mocked.allSameTick,
  } : {};

  // A paired graph reply by itself proves only what a client recorded.
  // Board registration and the input setup come from the trusted host.
  const competition = context?.competition && await prepareCompetition(context.competition,
    context.inputSetup, header, frames, release, context.owner, env);
  if ((context?.competition !== undefined || mocked.streams.includes("graph.get")) && !competition)
    return reject("ineligible_practice");

  // v1 engines only understand the original two consent flags. Bind the full
  // immutable header (including the replication permission) in evidence below.
  const { privateArchive, publicGraph } = header.consent;
  const input = { header: { ...header, consent: { privateArchive, publicGraph } }, frames, format: header.format };
  let scoringPolicy;
  const replay = await verifyRunTranscript(input, {
    expectedBuildSha256: release.buildSha256, requireEffects: true, parseTickIntervals,
    createGuest: async seed => {
      const guest = await WebWasmApp.fromModule(release.module, seed, { buildSha256: release.buildSha256 });
      // Pin the contract before the first input. Never let a terminal
      // record downgrade the selected build from campaign to classic.
      if (id === "bricks") scoringPolicy = bricksPolicy(guest.records());
      return guest;
    },
    // Steps only, never wall-clock time, so a score never depends on host load.
    maxSteps: 4096, yieldAsync: false,
  });
  if (!replay.ok) return reject("divergent", 422, { reason: replay.status });
  if (!replay.verified || !replay.ended || replay.status !== "verified") return reject(replay.status);
  if (!permitted(env, historical)) return reject("ineligible_practice");
  const score = scoreSimulation(header, replay);
  if (score === null || id === "bricks" && scoringPolicy !== bricksPolicy(replay.records) ||
      scoringPolicy === bricksCombo && replay.ticks !== replay.records.ticks) {
    return reject("ineligible_practice", 200, {
      replayed: true, validatorId, revision: release.revision, ...effectProvenance,
    });
  }
  if (!context || !env.RUN_ISSUER || !env.signRunReceipt) return reject("issuer_unavailable", 200, {
    replayed: true, validatorId, revision: release.revision, ...effectProvenance,
  });

  const { owner, witness, receivedAt } = context;
  const live = !replay.offline && !header.offline && witness?.tickDue && witness.count >= 3 &&
    witness.last === receivedAt && witness.last - witness.start >= 2000;
  const evidence = { header, frames };
  const replicate = header.consent.publicGraph && header.consent.replicate === true;
  const details = {
    format: "id.run.receipt/v1", issuer: env.RUN_ISSUER, mode: live ? "live" : "replay",
    runId: header.runId, appId: id, playerId: owner, receivedAt, startedAt: header.startedAt,
    buildSha256: release.buildSha256, validatorSha256: release.validatorSha256,
    validatorId, revision: release.revision, abi: release.abi,
    ...(historical && { validatorRelease: historical }),
    settings: header.settings, settingsHash: header.settingsHash,
    gameMode: id === "pacifism" ? replay.records.mode : "solo",
    ...(scoringPolicy ? { scoringPolicy } : {}),
    elapsedMs: frames.at(-1).nowMs - header.startedAt, score, metric: "points",
    seed: header.seed, initialStateHash: frames[0].stateHash, finalStateHash: replay.finalStateHash,
    evidenceSha256: hash(evidence), replayUrl: "/try/runs/" + header.runId + "?format=html",
    ...effectProvenance,
    ...(live ? { observation: { from: witness.start, to: witness.last, batches: witness.count, chain: witness.chain } } : {}),
  };
  if (competition) return finishCompetition(competition,
    { ...details, recordedOffline: Boolean(replay.offline || header.offline) }, env);
  try {
    // No archived effect can produce a legacy signature or publication.
    if (historical && mocked.count) return reject("ineligible_practice");
    if (replicate) {
      const object = await env.publishRunEvidence({ kind: "run", data: evidence, previous: null });
      if (!digest(object?.id)) throw new Error("Missing evidence ID");
      details.objectId = object.id;
    }
    if (!permitted(env, historical)) return reject("ineligible_practice");
    const signed = { ...details, resultId: hash(details) };
    const signature = await env.signRunReceipt(canonicalRunJson(signed));
    if (signature?.algorithm !== "Ed25519" || !digest(signature.keyId) || !/^[0-9a-f]{128}$/.test(signature.signature))
      throw new Error("Missing signature");
    if (!permitted(env, historical)) return reject("ineligible_practice");
    const receipt = { ...signed, signature };
    const proof = { receipt };
    if (replicate) {
      const object = await env.publishRunEvidence({ kind: "receipt", data: receipt, previous: receipt.objectId });
      if (!digest(object?.id)) throw new Error("Missing receipt ID");
      if (!permitted(env, historical)) return reject("ineligible_practice");
      proof.receiptObjectId = object.id;
    }
    return { statusCode: 200, result: {
      ok: true, verified: true, replayed: true, status: "verified", trust: live ? "audited" : "verified",
      score, metric: "points", finalStateHash: replay.finalStateHash, offline: replay.offline,
      validatorId, revision: release.revision, ...effectProvenance, ...proof,
    } };
  } catch {
    return reject("issuer_unavailable", 503);
  }
}

