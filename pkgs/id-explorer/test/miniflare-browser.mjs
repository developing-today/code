// Playwright's per-context certificate override takes effect after the
// first handshake. Pin this disposable worker's public key at Chromium
// startup so even speculative connections use the same trust decision.
import { createHash } from "node:crypto";
import { once } from "node:events";
import { connect } from "node:tls";

export async function miniflareBrowserArgs(endpoint) {
  const { protocol, hostname, port } = new URL(endpoint);
  if (protocol !== "https:" || hostname !== "127.0.0.1" || !port) {
    throw new Error("Expected the HTTPS loopback listener from Miniflare.ready");
  }

  // No application data on this connection. Only inspect the certificate
  // served by the loopback fixture we just started. It is self-signed.
  const socket = connect({
    host: "127.0.0.1",
    port: Number(port),
    servername: "id.test",
    rejectUnauthorized: false,
  });
  socket.setTimeout(5000, () => socket.destroy(new Error("Miniflare TLS handshake timed out")));
  try {
    await once(socket, "secureConnect");
    const key = socket.getPeerX509Certificate().publicKey.export({ type: "spki", format: "der" });
    const pin = createHash("sha256").update(key).digest("base64");
    return [
      "--no-proxy-server",
      "--host-resolver-rules=MAP id.test 127.0.0.1:" + port + ", MAP * ~NOTFOUND",
      "--ignore-certificate-errors-spki-list=" + pin,
    ];
  } finally {
    socket.destroy();
  }
}
