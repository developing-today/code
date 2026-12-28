// #32507. Only the independently authenticated local replica may supply
// the single-use sockets. It owns the hosted WS or iroh connection.
import { index, requireGraph } from "./collab-graph-frame";
import type { GraphPage, GraphStart, GraphTarget, GraphTransport, GraphUpdate } from "./collab-graph-live";
import { graphSocket } from "./collab-graph-socket";

export type Pair = { data: string; control: string; target: GraphTarget; presence?: boolean };
export type Connect = (signal: AbortSignal) => Promise<Pair>;
type Evidence = { batch: GraphUpdate["batch"]; header: Uint8Array };
type Reply =
  | { type: "start"; target: GraphTarget; start: GraphStart }
  | { type: "page"; page: GraphPage | null }
  | { type: "reserved" };

const MiB = 1 << 20;
const deadline = 30_000;
function bytes(input: unknown) {
  requireGraph(
    Array.isArray(input) && input.length > 0 && input.length <= MiB && input.every((n) => index(n) && n <= 255),
    "invalid evidence bytes",
  );
  return Uint8Array.from(input);
}

function endpoint(value: string) {
  const url = new URL(value);
  requireGraph(
    url.protocol === "ws:" &&
      ["127.0.0.1", "[::1]"].includes(url.hostname) &&
      !url.username &&
      !url.password &&
      !url.hash,
    "invalid replica address",
  );
  return url.href;
}

export function replicaTransport(connect: Connect): GraphTransport {
  return {
    async join(_opening, resume, signal) {
      signal.throwIfAborted();
      const pair = await connect(signal);
      signal.throwIfAborted();
      const expected = structuredClone(pair.target);
      const data = endpoint(pair.data),
        control = endpoint(pair.control);
      requireGraph(data !== control, "duplicate endpoint");
      const sockets: WebSocket[] = [];
      const queue: (Evidence & { size: number })[] = [];
      let waiting: { type: Reply["type"]; resolve(value: Reply): void; reject(reason: Error): void } | undefined;
      let closed = false,
        live = false,
        queued = 0;
      let wake: (() => void) | undefined;
      let timer: ReturnType<typeof setTimeout> | undefined;
      let openFailed: (() => void) | undefined;
      function close() {
        if (closed) return;
        closed = true;
        clearTimeout(timer);
        signal.removeEventListener("abort", close);
        for (const ws of sockets) {
          ws.removeEventListener("message", onMessage);
          ws.removeEventListener("close", close);
          ws.removeEventListener("error", close);
          ws.close();
        }
        stream?.close();
        queue.length = 0;
        openFailed?.();
        waiting?.reject(Error("Graph replica disconnected"));
        waiting = undefined;
        wake?.();
      }
      let stream: ReturnType<typeof graphSocket> | undefined;
      function open(url: string) {
        const ws = new WebSocket(url);
        sockets.push(ws);
        ws.addEventListener("close", close);
        ws.addEventListener("error", close);
        return ws;
      }
      function onMessage({ data }: MessageEvent<unknown>) {
        try {
          requireGraph(typeof data === "string" && data.length <= 17 * MiB, "control size");
          const msg = JSON.parse(data);
          if (msg.type === "evidence") {
            requireGraph(live && index(msg.batch.sequence) && queue.length < 32, "unexpected proof");
            const header = bytes(msg.header);
            queued += data.length;
            requireGraph(queued <= 17 * MiB, "proof overflow");
            queue.push({ batch: msg.batch, header, size: data.length });
            wake?.();
            return;
          }
          requireGraph(waiting && msg.type === waiting.type, "unexpected control reply");
          if (msg.type === "page" && msg.page === null) live = true;
          clearTimeout(timer);
          waiting.resolve(msg);
          waiting = undefined;
        } catch {
          close();
        }
      }
      signal.addEventListener("abort", close, { once: true });
      try {
        const wire = open(data),
          metadata = open(control);
        metadata.addEventListener("message", onMessage);
        await new Promise<void>((resolve, reject) => {
          openFailed = () => reject(Error("Graph connection failed"));
          timer = setTimeout(close, deadline);
          const ready = () => {
            if (sockets.every((ws) => ws.readyState === WebSocket.OPEN)) resolve();
          };
          for (const ws of sockets) ws.addEventListener("open", ready, { once: true });
        });
        openFailed = undefined;
        clearTimeout(timer);
        function request<K extends Reply["type"]>(type: K, payload: object) {
          requireGraph(!closed && !waiting && metadata.readyState === WebSocket.OPEN, "control unavailable");
          return new Promise<Extract<Reply, { type: K }>>((resolve, reject) => {
            waiting = { type, resolve: (reply) => resolve(reply as Extract<Reply, { type: K }>), reject };
            timer = setTimeout(close, deadline);
            try {
              metadata.send(JSON.stringify(payload));
            } catch {
              close();
            }
          });
        }
        stream = graphSocket(wire, {
          presence: pair.presence === true,
          async reserve(header) {
            requireGraph(live, "catch-up pending");
            await request("reserved", { type: "reserve", header: [...header] });
          },
          async evidence(sequence) {
            if (!closed && !queue.length) {
              const timeout = setTimeout(close, deadline);
              await new Promise<void>((resolve) => {
                wake = resolve;
              });
              clearTimeout(timeout);
              wake = undefined;
            }
            const proof = queue.shift();
            requireGraph(!closed && proof && proof.batch.sequence === sequence, "proof gap");
            queued -= proof.size;
            return { batch: proof.batch, header: proof.header };
          },
        });
        stream.signal.addEventListener("abort", close, { once: true });
        const { target, start } = await request("start", { type: "join", resume });
        requireGraph(
          !closed &&
            target.doc === expected.doc &&
            target.session === expected.session &&
            target.host === expected.host &&
            target.head === expected.head,
          "replica target changed",
        );
        return {
          ...stream,
          target: expected,
          start,
          close,
          async page() {
            try {
              requireGraph(!live, "repeated handoff");
              const { page } = await request("page", { type: "page" });
              if (page === null) return null;
              requireGraph(
                Array.isArray(page.batches) && page.batches.length > 0 && page.batches.length <= 32,
                "page length",
              );
              return {
                start: page.start,
                end: page.end,
                batches: page.batches.map(({ batch, signed }) => ({
                  batch,
                  signed: { header: bytes(signed.header), frame: bytes(signed.frame) },
                })),
              };
            } catch (error) {
              close();
              throw error;
            }
          },
        };
      } catch {
        close();
        throw Error("Graph replica join failed");
      }
    },
  };
}
