// Official score authority is the host's immutable, precompiled release registry.
// Untrusted evidence and the legacy replay verifier never supply executable code.
import { canonicalRunJson, sha256HexSync, verifyRunTranscript } from "../../id/examples/roc-web-wasm/web/live-session.mjs";
import { WebWasmApp } from "../../id/examples/roc-web-wasm/web/runtime.mjs";
import { hasSoloBoard, soloPoints, validPoints } from "../player/club/app-services.mjs";
import { publicScoreRun } from "../player/club/score-proof.mjs";

const digest = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const hash = data => sha256HexSync(canonicalRunJson(data));
export const scoreGame = id => id === "pacifism" || hasSoloBoard(id);

export function terminalPoints(id, record, settings) {
  if (id !== "pacifism") return soloPoints(id, record);
  const result = record?.app_result;
  return result?.app_id === id && result.outcome === "game_over" && record.phase === "lost" &&
    result.result_kind === "score" && result.players?.length === 1 && result.players[0] === "pilot" &&
    record.score === result.score &&
    ["pacifism", "shepard"].includes(record.mode) && ["classic", "safe"].includes(record.initial?.walls) &&
    record.initial.walls === settings.walls && record.initial.curve === settings.curve &&
    (settings.curve === undefined || settings.curve === "ramp-v1") && validPoints(id, result.score)
    ? result.score : null;
}

// Rotate the challenge inside the same SQLite transaction as each contiguous
// batch. A missed window or missing challenge permanently ends live candidacy.
// This attests to timing of authenticated delivery, never to human input.
export function advanceWitness(previous, token, frames, now, start) {
  if (!previous || token !== previous.token || now <= previous.last || now - previous.last > 2000 ||
      frames.some(f => f.offline || !Number.isSafeInteger(f.nowMs) ||
        Math.abs((f.nowMs - start) - (now - previous.start)) > 1500)) return null;
  const count = previous.count + 1;
  return {
    start: previous.start, last: now, count, token: crypto.randomUUID(),
    chain: hash([previous.chain, now, frames[0].seq, frames.at(-1).seq, hash(frames)]),
  };
}

export function beginWitness(now) {
  return { start: now, last: now, count: 0, token: crypto.randomUUID(), chain: hash([now]) };
}

const reject = (status, statusCode = 200, extra = {}) => ({
  statusCode,
  result: { ok: statusCode === 200, status, verified: false, replayed: false,
    score: null, trust: "self_reported", ...extra },
});

// Called on the stored owner's bundle. Never accept issuer, witness state,
// owner, timestamps or a validator from the upload or a queue message.
export async function verifyScore(bundle, env, context = null) {
  const { header, frames } = bundle;
  const id = header.appId;
  const release = env?.RUN_VALIDATORS?.[id];
  if (!release?.module || !digest(release.buildSha256) || !digest(release.validatorSha256) ||
      release.abi !== "id.roc-web-wasm/v1" || !/^[0-9a-f]{40}$/.test(release.revision))
    return reject("unsupported");
  if (release.buildSha256 !== header.buildSha256) return reject("build_mismatch", 422);
  if (!frames?.length || frames.at(-1)?.kind !== "end" || !digest(frames.at(-1).stateHash) ||
      !digest(frames[0].stateHash)) return reject("missing_evidence", 422);
  if (frames.length > 4096 || bundle.row?.total_bytes > 2 * 1024 * 1024)
    return reject("partial_budget");
  // Apply the public input grammar to private runs too. The real consent
  // below, never this shape check, controls publication and replication.
  if (!publicScoreRun({ header: { ...header, consent: { ...header.consent, publicGraph: true } }, frames }) ||
      frames.some(f => f.payload?.effect || f.kind === "host_event" ||
        f.payload?.bootstrap?.some(b => b.hostEvent) || f.payload?.preInputs?.length > 8))
    return reject("ineligible_practice");

  // v1 engines only understand the original two consent flags. Bind the full
  // immutable header (including the replication permission) in evidence below.
  const { privateArchive, publicGraph } = header.consent;
  const input = { header: { ...header, consent: { privateArchive, publicGraph } }, frames, format: header.format };
  const replay = await verifyRunTranscript(input, {
    expectedBuildSha256: release.buildSha256, requireEffects: true,
    createGuest: seed => WebWasmApp.fromModule(release.module, seed, { buildSha256: release.buildSha256 }),
    maxSteps: 4096, maxCpuMs: 100, yieldAsync: false,
  });
  if (!replay.ok) return reject("divergent", 422, { reason: replay.status });
  if (!replay.verified || !replay.ended || replay.status !== "verified") return reject(replay.status);
  const score = terminalPoints(id, replay.records, header.settings);
  if (score === null || !replay.updates || replay.nextTickAssisted || replay.settingsChanged ||
      replay.restarted || replay.rounds !== 1 || !digest(replay.finalStateHash))
    return reject("ineligible_practice", 200, { replayed: true });
  if (!context || !env.RUN_ISSUER || !env.signRunReceipt) return reject("issuer_unavailable", 200, { replayed: true });

  const { owner, witness, receivedAt } = context;
  const live = !replay.offline && !header.offline && witness?.count >= 3 &&
    witness.last === receivedAt && witness.last - witness.start >= 2000;
  const evidence = { header, frames };
  const replicate = header.consent.publicGraph && header.consent.replicate === true;
  const details = {
    format: "id.run.receipt/v1", issuer: env.RUN_ISSUER, mode: live ? "live" : "replay",
    runId: header.runId, appId: id, playerId: owner, receivedAt, startedAt: header.startedAt,
    buildSha256: release.buildSha256, validatorSha256: release.validatorSha256,
    revision: release.revision, abi: release.abi, settings: header.settings, settingsHash: header.settingsHash,
    gameMode: id === "pacifism" ? replay.records.mode : "solo",
    elapsedMs: frames.at(-1).nowMs - header.startedAt, score, metric: "points",
    seed: header.seed, initialStateHash: frames[0].stateHash, finalStateHash: replay.finalStateHash,
    evidenceSha256: hash(evidence), replayUrl: "/try/runs/" + header.runId + "?format=html",
    ...(live ? { observation: { from: witness.start, to: witness.last, batches: witness.count, chain: witness.chain } } : {}),
  };
  try {
    if (replicate) {
      const object = await env.publishRunEvidence({ kind: "run", data: evidence, previous: null });
      if (!digest(object?.id)) throw new Error("Missing evidence ID");
      details.objectId = object.id;
    }
    const signed = { ...details, resultId: hash(details) };
    const signature = await env.signRunReceipt(canonicalRunJson(signed));
    if (signature?.algorithm !== "Ed25519" || !digest(signature.keyId) || !/^[0-9a-f]{128}$/.test(signature.signature))
      throw new Error("Missing signature");
    const receipt = { ...signed, signature };
    const proof = { receipt };
    if (replicate) {
      const object = await env.publishRunEvidence({ kind: "receipt", data: receipt, previous: receipt.objectId });
      if (!digest(object?.id)) throw new Error("Missing receipt ID");
      proof.receiptObjectId = object.id;
    }
    return { statusCode: 200, result: {
      ok: true, verified: true, replayed: true, status: "verified", trust: live ? "audited" : "verified",
      score, metric: "points", finalStateHash: replay.finalStateHash, offline: replay.offline, ...proof,
    } };
  } catch {
    return reject("issuer_unavailable", 503);
  }
}

