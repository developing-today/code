import { runPipeline } from "./http.js";

const VOICE_LINE_DATABASE = "voice-line-ledger";

/** Run a pipeline only against the exact voice-line ledger D1 binding. */
export async function runVoiceLinePipeline(env, db, body) {
  // Deliberately do not use bindingName(): its normalization would accept
  // aliases, casing and whitespace that are outside this capability.
  if (typeof db !== "string" || db !== VOICE_LINE_DATABASE) {
    throw new Error(`VoiceLineGateway supports ${VOICE_LINE_DATABASE} only`);
  }
  return runPipeline(env, VOICE_LINE_DATABASE, body);
}
