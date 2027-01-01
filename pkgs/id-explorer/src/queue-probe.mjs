// Operator-only queue measurements. This is a disjoint protocol, never a
// customer job kind. One private operations object holds the latest sample.
// Neither the sender nor a request body can provide a timestamp or object key.
export const PROBE = "id.queue-probe/v1";
export const PROBE_KEY = "operations/id-queue-probe-v1.json";

export function isProbe(body) {
  return body?.version === PROBE && Object.keys(body).length === 3 &&
    typeof body.nonce === "string" && /^[a-f0-9]{32}$/.test(body.nonce) &&
    typeof body.release === "string" && /^[a-f0-9]{40}$/.test(body.release);
}

export function isReceipt(value) {
  if (!value || Object.keys(value).length !== 4) return false;
  const { queueMs, ...body } = value;
  return isProbe(body) && Number.isSafeInteger(queueMs) && queueMs >= 0;
}

// Keep the normal job dispatcher completely separate. A failed probe must
// fail the operator's bounded check, never trigger a real job or a retry storm.
export async function recordProbe(message, env, queueMs) {
  try {
    const { body } = message;
    const receipt = { ...body, queueMs };
    if (body.release !== env.VERSION || !isReceipt(receipt)) return;
    const prior = await env.PACKAGES.get(PROBE_KEY);
    if (prior && !isReceipt(await prior.json())) throw new Error("Unexpected receipt format");
    const written = await env.PACKAGES.put(PROBE_KEY, JSON.stringify(receipt), {
      onlyIf: new Headers(prior ? { "if-match": prior.httpEtag } : { "if-none-match": "*" }),
      httpMetadata: { contentType: "application/json", cacheControl: "no-store" },
    });
    if (!written) throw new Error("Receipt collision");
  } catch {
    console.error("id.queue-probe/v1 receipt failed");
  } finally {
    message.ack();
  }
}
