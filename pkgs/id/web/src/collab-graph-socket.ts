// #32507. Bind only an already authenticated socket from the private host.
// Separate ephemeral tags 4/6 before consuming any signed step evidence.
import { type GraphLink, type GraphUpdate } from "./collab-graph-live";
import { cursorBytes, graphCursor, type GraphCursor, requireGraph } from "./collab-graph-frame";

interface Replica {
  presence?: boolean;
  reserve(header: Uint8Array, signal: AbortSignal): Promise<void>;
  evidence(
    sequence: number,
    signal: AbortSignal,
  ): Promise<{
    batch: GraphUpdate["batch"];
    header: Uint8Array;
  }>;
}

export function graphSocket(
  socket: WebSocket,
  replica: Replica,
): Pick<GraphLink, "signal" | "close" | "send" | "next" | "presence"> {
  requireGraph(socket.readyState === WebSocket.OPEN, "socket is not open");
  socket.binaryType = "arraybuffer";
  const controller = new AbortController();
  const { signal } = controller;
  const queue: Uint8Array[] = [];
  const limit = 1 << 20;
  let receive: ((cursor: GraphCursor) => void) | undefined;
  let bytes = 0,
    wake: (() => void) | undefined;
  function close() {
    if (signal.aborted) return;
    socket.removeEventListener("close", close);
    socket.removeEventListener("error", close);
    socket.removeEventListener("message", message);
    receive = undefined;
    queue.length = bytes = 0;
    controller.abort();
    wake?.();
    socket.close();
  }
  function message({ data }: MessageEvent<unknown>) {
    if (data === "" && socket.readyState === WebSocket.OPEN) {
      socket.send(""); // Existing idle heartbeat.
      return;
    }
    // Backpressure by disconnecting. The replica still has the last
    // acknowledged cursor; replay starts at precisely the missed sequence.
    if (!(data instanceof ArrayBuffer) || !data.byteLength || data.byteLength > limit) return close();
    const frame = new Uint8Array(data);
    if (replica.presence) {
      try {
        const cursor = graphCursor(frame);
        if (cursor) {
          // Discard early/late presence. Never retain it for a future lease.
          receive?.(cursor);
          return;
        }
      } catch {
        return close();
      }
    }
    if (queue.length >= 32 || bytes + frame.length > 4 * limit) return close();
    bytes += frame.length;
    queue.push(frame);
    wake?.();
  }
  socket.addEventListener("close", close);
  socket.addEventListener("error", close);
  socket.addEventListener("message", message);
  return {
    signal,
    close,
    presence: replica.presence
      ? {
          listen(fn) {
            if (!signal.aborted) receive = fn;
          },
          send(client, head, anchor) {
            // A busy or offline replica drops presence instead of delaying edits.
            if (!receive || signal.aborted || socket.readyState !== WebSocket.OPEN || socket.bufferedAmount > 64 * 1024)
              return;
            socket.send(cursorBytes(client, head, anchor));
          },
        }
      : undefined,
    async next(sequence) {
      requireGraph(!wake, "concurrent socket reader");
      if (!signal.aborted && !queue.length) {
        await new Promise<void>((resolve) => {
          wake = resolve;
        });
        wake = undefined;
      }
      if (signal.aborted) return null;
      const frame = queue.shift()!;
      bytes -= frame.length;
      const { batch, header } = await replica.evidence(sequence, signal);
      requireGraph(!signal.aborted, "closed socket");
      return { batch, signed: { header, frame } };
    },
    async send({ header, frame }) {
      requireGraph(
        !signal.aborted && header.length > 0 && header.length <= limit && frame.length > 0 && frame.length <= limit,
        "socket frame",
      );
      await replica.reserve(header.slice(), signal);
      requireGraph(
        !signal.aborted && socket.readyState === WebSocket.OPEN && socket.bufferedAmount + frame.length <= 4 * limit,
        "stale socket",
      );
      socket.send(frame.slice());
    },
  };
}
