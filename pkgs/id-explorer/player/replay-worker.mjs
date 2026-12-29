// Dedicated module worker. Its only executable dependency outside this trusted
// host is the hash-checked import-free Wasm. Never evaluate a graph's JS.
import { WebWasmApp, computeWasmSha256, parseTickIntervals, parseView } from "./runtime.mjs";
import { verifyRunTranscript } from "./live-session.mjs";
import { scoreSimulation } from "./club/app-services.mjs";

// Media, links and forms can trigger external effects even without guest imports.
// Preserve terminal screens and text only. Other surfaces are inert JSON text.
export function passiveView(raw) {
  const parsed = parseView(raw);
  if (parsed.kind === "screen" && Number.isInteger(parsed.width) && Number.isInteger(parsed.height) &&
      parsed.width > 0 && parsed.height > 0 && parsed.width * parsed.height <= 65536) return raw;
  if (parsed.kind === "text" && parsed.version === 1 && parsed.width <= 4096) return raw;
  return " " + raw;
}

const HEX64 = /^[0-9a-f]{64}$/;
const HEX40 = /^[0-9a-f]{40}$/;

// Summarize declared mocked effect frames (paired checkpoint issue + host_event result).
// Replay feeds completions synchronously from the transcript with zero external I/O.
export function summarizeMockedEffects(frames) {
  if (!Array.isArray(frames)) {
    return { present: false, issues: 0, completions: 0, paired: 0, unpaired: 0, streams: [], sameTick: true, syncDelivery: true, liveOnly: 0 };
  }
  const pending = new Map();
  const streams = new Set();
  let issues = 0, completions = 0, paired = 0, liveOnly = 0, ticks = 0, sameTick = true;
  for (const f of frames) {
    if (!f || typeof f !== "object") continue;
    if (f.kind === "tick") {
      ticks++;
      continue;
    }
    const eff = f.payload?.effect;
    const ev = f.kind === "host_event" ? (f.payload?.event ?? f.payload) : null;
    if (f.kind === "checkpoint" && eff?.op === "issue" && typeof eff.id === "string" && typeof eff.stream === "string") {
      issues++;
      streams.add(eff.stream);
      pending.set(eff.id, { stream: eff.stream, tick: typeof eff.tick === "number" ? eff.tick : ticks });
    } else if (f.kind === "host_event") {
      if (eff && ["resolve", "reject", "cancel"].includes(eff.op) && ev?.cap === "result" && ev.id === eff.id && pending.has(eff.id)) {
        const entry = pending.get(eff.id);
        pending.delete(eff.id);
        completions++;
        paired++;
        if (entry.stream !== eff.stream) liveOnly++;
        if ((typeof eff.tick === "number" ? eff.tick : ticks) !== entry.tick) sameTick = false;
      } else if (ev?.cap === "result") {
        completions++;
        liveOnly++;
      } else {
        liveOnly++;
      }
    }
  }
  return {
    present: issues > 0 || completions > 0 || liveOnly > 0,
    issues,
    completions,
    paired,
    unpaired: pending.size + liveOnly,
    streams: [...streams].sort(),
    sameTick: paired > 0 ? sameTick : true,
    syncDelivery: true,
    liveOnly,
  };
}

export async function checkArchivedRun({ bundle, bytes, digest, validatorRevision = null, validatorObjectId = null }) {
  if (!(bytes instanceof Uint8Array) || !bytes.length || bytes.length > 16 << 20 ||
      typeof digest !== "string" || await computeWasmSha256(bytes) !== digest) {
    throw Error("Validator digest mismatch.");
  }
  const module = await WebAssembly.compile(bytes);
  if (WebAssembly.Module.imports(module).length) throw Error("Unsupported validator with host imports.");
  const original = digest === bundle.header.buildSha256;
  const mockedEffects = summarizeMockedEffects(bundle?.frames);
  const views = [];
  let viewBudget = 32 << 20;
  const result = await verifyRunTranscript(bundle, {
    expectedBuildSha256: original ? digest : undefined,
    createGuest: seed => WebWasmApp.fromModule(module, seed, { buildSha256: digest }),
    requireEffects: true, parseTickIntervals,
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
  const score = scoreSimulation(bundle.header, result);
  const recorded = bundle.summary?.receipt?.score ?? bundle.summary?.score;
  const disagrees = result.verified && recorded != null && recorded !== score;
  // No guest-controlled record or snapshot is forwarded to a live player.
  const { records, finalSnapshot, ...verification } = result;
  const receipt = bundle.summary?.receipt;
  const resolvedRevision = typeof validatorRevision === "string" && HEX40.test(validatorRevision)
    ? validatorRevision
    : (original && typeof receipt?.revision === "string" && HEX40.test(receipt.revision)
      ? receipt.revision
      : null);
  const resolvedObjectId = typeof validatorObjectId === "string" && HEX64.test(validatorObjectId)
    ? validatorObjectId
    : (original && typeof receipt?.validatorId === "string" && HEX64.test(receipt.validatorId)
      ? receipt.validatorId
      : digest);
  if (disagrees) {
    Object.assign(verification, { ok: false, status: "diverged", verified: false,
      error: "Score diverged. Recorded " + recorded + ", computed " + (score ?? "no eligible score") + "." });
  } else if (!original && verification.verified) {
    Object.assign(verification, { status: "comparison", verified: false });
  }
  return {
    views,
    verification: {
      ...verification,
      digest,
      original,
      score,
      validatorRevision: resolvedRevision,
      validatorObjectId: resolvedObjectId,
      mockedEffects,
    },
  };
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
