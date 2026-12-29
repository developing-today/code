// #34301. Receiver for a GRAPH_SESSION_SERVICE binding. One instance per
// live session authority, never a shared edge cache. The host issues pairs
// locally *after* resolving a trusted target and checking document access.
// Restarting the host deliberately invalidates outstanding pairs.
import { parseBindingId, parseJurisdiction, type Jurisdiction } from "./routing.ts";
import {
  verifyWorldCallerContext,
  WORLD_CALLER_CONTEXT_HEADER,
  type WorldCallerContextConfig,
} from "./world-caller-context.ts";

export interface GraphSocketGrant {
  readonly bindingId: string;
  readonly jurisdiction: Jurisdiction;
  // The host owns the target, membership, roster generation and any open
  // connections. Abort the grant on withdrawal or session end. The normal
  // native session checks continue after the two sockets have paired.
  readonly signal: AbortSignal;
  current(): boolean;
  // A hosted receiver also re-reads the binding independently. This
  // decision is in addition to the synchronous host and roster checks.
  verifyTenant?(): Promise<boolean>;
  // Report loss of either stream even after both upgrades completed.
  open(channel: "data" | "control", signal: AbortSignal, retirePair: () => void): Promise<Response>;
}

const lifetime = 30_000;
const maxPending = 1024;

type Pair = {
  grant: GraphSocketGrant;
  binding: string;
  jurisdiction: Jurisdiction;
  expires: number;
  slots: Set<string>;
  accepted: number;
  expire(): void;
  detach(): void;
  signal: AbortSignal;
};

function refusal(status: number) {
  return new Response(null, { status, headers: { "cache-control": "no-store" } });
}

function identity(config: WorldCallerContextConfig): WorldCallerContextConfig {
  if (
    !config.issuer?.trim() ||
    !config.audience?.trim() ||
    !(config.secret instanceof Uint8Array) ||
    config.secret.length < 32 ||
    config.secret.every((byte) => byte === 0)
  )
    throw new Error("missing graph service identity");
  return { ...config, secret: config.secret.slice() };
}

// A host with multiple live authorities can index a pair while it is
// pending. The service owns the entire lifetime, including early refusal.
type Register = (pair: string, service: GraphSessionService) => () => void;

// The host can follow a grant without retaining or reusing its pair key.
// This signal outlives the pending route and ends with either channel.
type ObservePair = (signal: AbortSignal, retire: () => void) => void;

export class GraphSessionService {
  readonly #pending = new Map<string, Pair>();
  readonly #config: WorldCallerContextConfig;
  readonly #register?: Register;

  constructor(config: WorldCallerContextConfig, register?: Register) {
    this.#config = identity(config);
    this.#register = register;
  }

  get pending(): number {
    return this.#pending.size;
  }

  // Not an HTTP method. This must stay within the trusted native host.
  issue(grant: GraphSocketGrant, observe?: ObservePair): string {
    const binding = parseBindingId(grant.bindingId);
    const jurisdiction = parseJurisdiction(grant.jurisdiction);
    if (this.pending >= maxPending || grant.current() !== true || grant.signal.aborted) {
      throw new Error("cannot issue graph socket grant");
    }
    const key = Array.from(crypto.getRandomValues(new Uint8Array(32)), (byte) =>
      byte.toString(16).padStart(2, "0"),
    ).join("");
    if (this.#pending.has(key)) throw new Error("duplicate graph socket grant");
    const controller = new AbortController();
    const release = this.#register?.(key, this);
    const detach = () => {
      if (this.#pending.get(key) !== pair) return;
      this.#pending.delete(key);
      release?.();
      clearTimeout(timer);
      grant.signal.removeEventListener("abort", expire);
    };
    const expire = () => {
      detach();
      controller.abort();
    };
    const timer = setTimeout(expire, lifetime);
    const pair: Pair = {
      grant,
      binding,
      jurisdiction,
      signal: AbortSignal.any([controller.signal, grant.signal]),
      expire,
      detach,
      expires: Date.now() + lifetime,
      slots: new Set(["data", "control"]),
      accepted: 0,
    };
    this.#pending.set(key, pair);
    grant.signal.addEventListener("abort", expire, { once: true });
    try {
      observe?.(pair.signal, expire);
    } catch (error) {
      expire();
      throw error;
    }
    return key;
  }

  async fetch(request: Request): Promise<Response> {
    const channel =
      request.url === "https://graph-session.internal/ws/graph/data"
        ? "data"
        : request.url === "https://graph-session.internal/ws/graph/control"
          ? "control"
          : null;
    const key = request.headers.get("x-id-graph-pair") ?? "";
    const token = request.headers.get(WORLD_CALLER_CONTEXT_HEADER) ?? "";
    if (
      !channel ||
      request.method !== "GET" ||
      request.headers.get("upgrade")?.toLowerCase() !== "websocket" ||
      request.headers.has("cookie") ||
      request.headers.has("authorization") ||
      request.headers.has("proxy-authorization") ||
      !/^[0-9a-f]{64}$/.test(key) ||
      !token ||
      token.length > 4096 ||
      /\s|[\x00-\x1f\x7f]/.test(token)
    )
      return refusal(403);
    const proof = await verifyWorldCallerContext(token, this.#config, Math.floor(Date.now() / 1000)).catch(() => null);
    const pair = this.#pending.get(key);
    if (!proof || !pair || proof.bindingId !== pair.binding || proof.jurisdiction !== pair.jurisdiction) {
      return refusal(403);
    }
    const { grant, signal } = pair;
    const active = () =>
      this.#pending.get(key) === pair &&
      Date.now() < pair.expires &&
      Date.now() < proof.expiresAtSeconds * 1000 &&
      !grant.signal.aborted &&
      grant.current() === true;
    const denied = () => {
      pair.expire();
      return refusal(403);
    };
    try {
      if (!active()) return denied();
      // Reserve before any registry I/O. Concurrent retries cannot dial
      // twice, and neither an expired nor a withdrawn route can resume.
      if (!pair.slots.delete(channel)) return refusal(409);
      if (grant.verifyTenant && ((await grant.verifyTenant()) !== true || !active())) return denied();
      const response = await grant.open(channel, signal, pair.expire);
      if (response.status !== 101 || !(response as Response & { webSocket?: unknown }).webSocket) {
        pair.expire();
        return refusal(503);
      }
      if (!active()) return denied();
      if (grant.verifyTenant && ((await grant.verifyTenant()) !== true || !active())) return denied();
      if (++pair.accepted === 2) pair.detach();
      return response;
    } catch {
      pair.expire();
      return refusal(503);
    }
  }
}

// A single trusted host can run multiple independent sessions. Keep this
// index beside those authorities, never in a stateless front-door isolate.
// It maps opaque grants to services, with no document or caller lookup.
export class GraphSessionReceiver {
  readonly #config: WorldCallerContextConfig;
  readonly #routes = new Map<string, GraphSessionService>();

  constructor(config: WorldCallerContextConfig) {
    this.#config = identity(config);
  }

  get pending(): number {
    return this.#routes.size;
  }

  // Called locally after host selection and session authorization. The
  // issuer stays private to this session. Its signal also retires sockets
  // after the one-use route has been removed.
  authority(session: { signal: AbortSignal; current(): boolean }) {
    const sessionSignal = session.signal;
    if (sessionSignal.aborted || session.current() !== true) throw new Error("graph session unavailable");
    const service = new GraphSessionService(this.#config, (pair, owner) => {
      if (this.pending >= maxPending || this.#routes.has(pair)) throw new Error("cannot route graph socket grant");
      this.#routes.set(pair, owner);
      return () => this.#routes.delete(pair);
    });
    return Object.freeze({
      issue: (grant: GraphSocketGrant, observe?: ObservePair): string =>
        service.issue(
          {
            bindingId: grant.bindingId,
            jurisdiction: grant.jurisdiction,
            signal: AbortSignal.any([sessionSignal, grant.signal]),
            current: () => session.current() === true && grant.current() === true,
            verifyTenant: grant.verifyTenant?.bind(grant),
            open: (channel, signal, retirePair) => grant.open(channel, signal, retirePair),
          },
          observe,
        ),
    });
  }

  async fetch(request: Request): Promise<Response> {
    const pair = request.headers.get("x-id-graph-pair") ?? "";
    if (!/^[0-9a-f]{64}$/.test(pair)) return refusal(403);
    const owner = this.#routes.get(pair);
    // The service independently verifies both upgrades. Unknown, expired
    // and already consumed grants have no fallback to another authority.
    return owner ? owner.fetch(request) : refusal(403);
  }
}
