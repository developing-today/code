// Miniflare only. The public Worker sees only the service's two upgrade
// paths. Only the isolated harness owns a stub to this document's actor.
import { tenantGraphReceiver } from "../src/graph-session-tenant.ts";

const deny = () => new Response(null, { status: 403 });
const controller = "https://fixture.invalid/grants";

export default {
  fetch(request, env) {
    if (!["data", "control"].some(channel => request.url === "https://graph-session.internal/ws/graph/" + channel))
      return deny();
    return env.AUTHORITY.get(env.AUTHORITY.idFromName("private-session")).fetch(request);
  },
};

function nativeEndpoint(value) {
  const url = new URL(value);
  if (url.protocol !== "ws:" || url.hostname !== "127.0.0.1" || !url.port || url.username ||
      url.password || url.search || url.hash || !/^\/[a-f0-9]{64}$/.test(url.pathname))
    throw Error("Invalid loopback grant");
  url.protocol = "http:";
  return url.href;
}

export class PrivateSession {
  constructor(_state, env) {
    this.service = tenantGraphReceiver({
      issuer: env.ISSUER, audience: env.AUDIENCE, secret: new TextEncoder().encode(env.SERVICE_KEY),
    }, env.TENANCY_DB);
    this.session = new AbortController();
    this.authority = this.service.authority({
      signal: this.session.signal, current: () => !this.session.signal.aborted,
    });
    this.roster = JSON.parse(env.MEMBERS).map(member => ({
      ...member, generation: 0, live: new AbortController(), opened: 0, streams: new Set(),
    }));
    this.origin = env.ORIGIN;
    this.received = 0;
  }

  async open(member, endpoint, signal, retirePair) {
    // Native endpoints come from the trusted Rust process. The standalone
    // test echoes at this boundary so it can check both directions by byte.
    let peer;
    if (endpoint) {
      const response = await fetch(endpoint, {
        redirect: "manual", headers: { upgrade: "websocket", origin: this.origin },
      });
      if (response.status !== 101 || !response.webSocket) return deny();
      peer = response.webSocket;
      peer.accept();
    }
    const [client, server] = Object.values(new WebSocketPair());
    server.accept();
    const close = () => {
      if (!member.streams.delete(close)) return;
      signal.removeEventListener("abort", close);
      retirePair();
      for (const socket of [server, peer]) {
        try { socket?.close(1000, "Session ended"); } catch { /* Already closed. */ }
      }
    };
    member.streams.add(close);
    signal.addEventListener("abort", close, { once: true });
    if (signal.aborted) {
      close();
      return deny();
    }
    for (const [from, to] of peer ? [[server, peer], [peer, server]] : [[server, server]]) {
      from.addEventListener("close", close);
      from.addEventListener("error", close);
      from.addEventListener("message", event => {
        if (signal.aborted || !member.streams.has(close)) return close();
        try { to.send(event.data); } catch { close(); }
      });
    }
    member.opened++;
    return new Response(null, { status: 101, webSocket: client });
  }

  async fetch(request) {
    if (request.url !== controller) {
      this.received++;
      return this.service.fetch(request);
    }
    if (request.method !== "POST") return deny();
    const { action, index, endpoints } = await request.json();
    if (action === "counts") return Response.json({
      received: this.received, pending: this.service.pending,
      opened: this.roster.map(member => member.opened),
      active: this.roster.map(member => member.streams.size),
    });
    if (action === "end") {
      this.session.abort();
      return Response.json(true);
    }
    if (this.session.signal.aborted) return deny();
    const member = this.roster[index];
    if (!member || member.live.signal.aborted) return deny();
    if (action === "revalidate") return Response.json(await this.service.revalidate(member.bindingId));
    if (action === "advance") {
      member.generation++;
      return Response.json(true);
    }
    if (action === "withdraw") {
      member.live.abort();
      return Response.json(true);
    }
    if (action !== "issue") return deny();
    const generation = member.generation;
    const target = endpoints && {
      data: nativeEndpoint(endpoints.data), control: nativeEndpoint(endpoints.control),
    };
    const pair = this.authority.issue({
      bindingId: member.bindingId, jurisdiction: member.jurisdiction, irohId: member.irohId, signal: member.live.signal,
      current: () => !member.live.signal.aborted && member.generation === generation,
      open: (channel, signal, retirePair) => this.open(member, target?.[channel], signal, retirePair),
    });
    return Response.json({ pair });
  }
}
