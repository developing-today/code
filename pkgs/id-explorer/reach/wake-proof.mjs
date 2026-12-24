// Only fetch on an explicit hosted replay selection. Nothing here posts a result.
// Keep these imports out of the portable, account-free edition.
const codecUrl = "/try/player/live-session.mjs";
const proofUrl = "/try/player/club/score-proof.mjs";
const hash = value => typeof value === "string" && /^[0-9a-f]{64}$/.test(value);
const archive = "/try/validators/v1/";

function requireMatch(ok) {
  if (!ok) throw Error("Wake Rush result does not match the signed replay.");
}

export async function checkWakeProof(row, board, { file, receipt }, registry, codec, verifyScoreReceipt) {
  const { canonicalRunJson, sha256HexSync } = codec;
  const digest = data => sha256HexSync(canonicalRunJson(data));
  requireMatch(receipt && file && registry?.issuer === location.origin &&
    hash(row.artifactId) && receipt.resultId === row.artifactId &&
    receipt.appId === "wake-rush" && receipt.mode === "replay" && receipt.metric === "points" &&
    typeof receipt.revision === "string" && /^[a-f0-9]{40}$/.test(receipt.revision) &&
    receipt.abi === file.rules && hash(file.build) && file.build === receipt.buildSha256 &&
    file.build === receipt.validatorSha256 && receipt.evidenceSha256 === digest(file) &&
    receipt.runId === receipt.evidenceSha256 && receipt.finalStateHash === sha256HexSync(file.end) &&
    Number.isSafeInteger(receipt.receivedAt) && receipt.receivedAt > 0 && receipt.receivedAt === row.posted &&
    receipt.seed === file.seed && receipt.playerId === row.id && receipt.score === row.score &&
    receipt.frames === row.frames && receipt.elapsedMs === Math.round(row.frames * 1000 / 60) &&
    receipt.settingsHash === digest(receipt.settings) && receipt.settings.difficulty === board.level &&
    receipt.settings.stage === board.stage && receipt.settings.lap === board.lap &&
    receipt.settings.control === row.control && (board.control === "all" || board.control === row.control));
  requireMatch(await verifyScoreReceipt(receipt, registry, canonicalRunJson));
}

export function checkWakeOutcome(result, receipt) {
  const {stage, lap, difficulty} = receipt.settings;
  requireMatch(result && result.lap === lap && result.level === difficulty &&
    (stage ? result.stage === stage && ["won","upgrade"].includes(result.status) : result.status === "won") &&
    receipt.score === (stage ? result.stageScore : result.score) &&
    receipt.frames === (stage ? result.stageFrames : result.frames));
}

async function read(path, signal, limit) {
  const response = await fetch(path, { signal, mode: "same-origin", credentials: "same-origin",
    cache: "no-store", redirect: "error", referrerPolicy: "no-referrer" });
  if (!response.ok || !response.body) throw Error("Wake Rush evidence or original build unavailable.");
  const reader = response.body.getReader();
  const bytes = new Uint8Array(limit);
  let offset = 0;
  try {
    while (true) {
      const {done, value} = await reader.read();
      if (done) return bytes.subarray(0, offset);
      if (offset + value.length > limit) throw Error("Evidence exceeds the replay budget.");
      bytes.set(value, offset);
      offset += value.length;
    }
  } finally { await reader.cancel().catch(() => {}); }
}

function simulate(receipt, file, bytes, signal) {
  signal.throwIfAborted();
  return new Promise((resolve, reject) => {
    const worker = new Worker(archive + "release/" + receipt.revision + "/reach/wake-worker.mjs", {type:"module"});
    function finish(error, result) {
      signal.removeEventListener("abort", abort);
      worker.terminate();
      if (error) reject(error);
      else resolve(result);
    }
    const abort = () => finish(signal.reason);
    signal.addEventListener("abort", abort, { once: true });
    worker.onerror = worker.onmessageerror = () => finish(Error("Original Wake Rush runtime unavailable."));
    worker.onmessage = ({ data }) => finish(data.error ? Error(data.error) : null, data.result);
    try { worker.postMessage({file, bytes}, [bytes.buffer]); } catch (error) { finish(error); }
  });
}

export async function fetchWakeProof(row, { signal, board }) {
  requireMatch(hash(row.artifactId));
  const timeout = AbortSignal.timeout(20000);
  const stop = signal ? AbortSignal.any([timeout, signal]) : timeout;
  const json = async (path, limit) => JSON.parse(new TextDecoder("utf-8", {fatal:true}).decode(await read(path, stop, limit)));
  const [bundle, codec, proof] = await Promise.all([
    json("/try/league/api?game=wake-rush&trust=verified&receipt=" + row.artifactId, 160 * 1024),
    import(codecUrl), import(proofUrl),
  ]);
  const keys = await proof.readRunKeys(path => json(path, 16384));
  await checkWakeProof(row, board, bundle, keys, codec, proof.verifyScoreReceipt);
  const { file, receipt } = bundle;
  const bytes = await read(archive + "sha256/" + file.build + ".wasm", stop, 16 << 20);
  checkWakeOutcome(await simulate(receipt, file, bytes, stop), receipt);
  return { file, receipt };
}
