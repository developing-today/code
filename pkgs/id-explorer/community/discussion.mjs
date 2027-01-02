// Portable discussion addresses. Keep references distinct from instructions
// to fetch, import, join a group, or connect to another peer.
export const graphId = /^content\/raw-blake3-256\.[0-9a-f]{64}$/;
const utf8 = new TextEncoder();

export function normalizeTarget(input) {
  const invalid = () => { throw new Error("Use a public HTTP(S) link, an id: reference or a graph object ID (up to 1,024 bytes)."); };
  if (typeof input !== "string" || /[\u0000-\u001f\u007f\\\ud800-\udfff]/u.test(input)) invalid();
  const raw = input.trim();
  if (/\s|\p{Bidi_Control}/u.test(raw)) invalid();
  if (!raw || utf8.encode(raw).length > 1024) invalid();
  if (graphId.test(raw)) return raw;
  if (/^id:[a-zA-Z0-9][^\s]*$/u.test(raw)) {
    const name = new URL(raw).href;
    if (utf8.encode(name).length > 1024) invalid();
    return name;
  }
  if (!/^https?:\/\/[^/?#]/i.test(raw)) invalid();
  let url;
  try { url = new URL(raw); } catch { invalid(); }
  if (url.username || url.password || utf8.encode(url.href).length > 1024) invalid();
  return url.href;
}

export function normalizeCategory(input) {
  if (typeof input !== "string" || !/^[a-z0-9][a-z0-9_-]{0,31}$/.test(input))
    throw new Error("Use 1–32 lowercase letters, numbers, dashes or underscores. Start with a letter or number.");
  return input;
}

// Chat and Forum are views of the same object conversation. Build clean
// links from explicit inputs, never from the full URL of the current app.
export function discussionURL(target, forum = false) {
  return "/try/player/?" + new URLSearchParams({
    app: forum ? "forums" : "irc", room: "links", target: normalizeTarget(target),
  });
}

export function quoteURL(id) {
  if (typeof id !== "string" || !graphId.test(id)) throw new Error("Invalid public source.");
  return "/try/player/?" + new URLSearchParams({app:"forums",quote:id});
}

export function readContext(params, room) {
  for (const name of ["target","quote","thread","room","app"])
    if (params.getAll(name).length > 1) throw new Error("Ambiguous discussion link.");
  const target = params.has("target") ? normalizeTarget(params.get("target")) : null;
  const quote = params.get("quote");
  if (target && room !== "links") throw new Error("Open object discussions in the links room.");
  if (quote !== null && (room !== "forum" || !graphId.test(quote) || params.has("thread")))
    throw new Error("Invalid forum quote.");
  return {target, quote};
}

export function conversationURL(room, id, forum = room === "forum", target) {
  if (!/^[a-z0-9][a-z0-9_-]{0,47}$/.test(room) || !graphId.test(id)) throw new Error("Invalid conversation.");
  const params = new URLSearchParams({app:forum ? "forums" : "irc",room,thread:id});
  if (room === "links" && target) params.set("target",normalizeTarget(target));
  return "/try/player/?" + params;
}
