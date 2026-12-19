// Dedicated module worker. Its only executable dependency outside this trusted
// host is the hash-checked import-free Wasm. Never evaluate a graph's JS.
import { WebWasmApp, computeWasmSha256, parseView } from "./runtime.mjs";
import { verifyRunTranscript } from "./live-session.mjs";
import { soloPoints, validPoints } from "./club/app-services.mjs";

function terminalPoints(id, record, settings) {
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

// Media, links and forms can trigger external effects even without guest imports.
// Preserve terminal screens and text only. Other surfaces are inert JSON text.
export function passiveView(raw) {
  const parsed = parseView(raw);
  if (parsed.kind === "screen" && Number.isInteger(parsed.width) && Number.isInteger(parsed.height) &&
      parsed.width > 0 && parsed.height > 0 && parsed.width * parsed.height <= 65536) return raw;
  if (parsed.kind === "text" && parsed.version === 1 && parsed.width <= 4096) return raw;
  return " " + raw;
}

export async function checkArchivedRun({ bundle, bytes, digest }) {
  if (!(bytes instanceof Uint8Array) || !bytes.length || bytes.length > 16 << 20 ||
      typeof digest !== "string" || await computeWasmSha256(bytes) !== digest) {
    throw Error("Validator digest mismatch.");
  }
  const module = await WebAssembly.compile(bytes);
  if (WebAssembly.Module.imports(module).length) throw Error("Unsupported validator with host imports.");
  const original = digest === bundle.header.buildSha256;
  const views = [];
  let viewBudget = 32 << 20;
  const result = await verifyRunTranscript(bundle, {
    expectedBuildSha256: original ? digest : undefined,
    createGuest: seed => WebWasmApp.fromModule(module, seed, { buildSha256: digest }),
    requireEffects: true,
    yieldAsync: false,
    maxCpuMs: 10000,
    onFrameVerified({ guest }) {
      const raw = guest.view();
      if (raw.length > 256 * 1024 || (viewBudget -= raw.length) < 0) {
        throw Error("Replay exceeds the visual playback budget.");
      }
      views.push(passiveView(raw));
    },
  });
  const score = result.verified ? terminalPoints(bundle.header.appId, result.records, bundle.header.settings) : null;
  const recorded = bundle.summary?.receipt?.score ?? bundle.summary?.score;
  const disagrees = result.verified && recorded != null && recorded !== score;
  // No guest-controlled record or snapshot is forwarded to a live player.
  const { records, finalSnapshot, ...verification } = result;
  if (disagrees) {
    Object.assign(verification, { ok: false, status: "diverged", verified: false,
      error: "Score diverged. Recorded " + recorded + ", computed " + (score ?? "no eligible score") + "." });
  } else if (!original && verification.verified) {
    Object.assign(verification, { status: "comparison", verified: false });
  }
  return { views, verification: { ...verification, digest, original, score } };
}

if (typeof WorkerGlobalScope !== "undefined" && self instanceof WorkerGlobalScope) {
  self.onmessage = async ({ data }) => {
    try {
      self.postMessage(await checkArchivedRun(data));
    } catch (error) {
      self.postMessage({ error: String(error.message || error).slice(0, 512) });
    }
  };
}
