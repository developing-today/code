// Defense in depth for the owner-local HTTP translator only. Not authentication.
export function localBridgeRequest(req, port) {
  if (req.socket?.remoteAddress !== "127.0.0.1") return false;
  const headers = req.headers || {};
  const host = headers.host;
  if (!["127.0.0.1", "localhost", "127.0.0.1:" + port, "localhost:" + port].includes(host)) return false;
  const raw = req.rawHeaders || [];
  if (raw.filter((part, i) => i % 2 === 0 && part.toLowerCase() === "host").length !== 1) return false;
  if (Object.keys(headers).some((name) => {
    name = name.toLowerCase();
    return name === "origin" || name === "forwarded" || name === "via" || name.startsWith("x-forwarded-") || name.startsWith("sec-fetch-");
  })) return false;
  return true;
}

export function isJsonPost(req) {
  const value = req.headers?.["content-type"];
  return typeof value === "string" && value.split(";", 1)[0].trim().toLowerCase() === "application/json";
}
