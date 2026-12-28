// Revocable, single-document entry point for a trusted local shell. Neither
// the document nor navigation parameters provide an identity or address.
import type { SavedDocument } from "./collab-graph";
import { requireGraph } from "./collab-graph-frame";
import { type LiveHost, openGraphLive } from "./collab-graph-live";
import { type Connect, replicaTransport } from "./collab-graph-transport";
import { getSendableSteps, initEditor, type EditorInstance } from "./editor";

export interface GraphLaunch {
  saved: SavedDocument;
  pm: unknown;
  opening: Parameters<typeof openGraphLive>[2];
  host: LiveHost;
  connect: Connect;
  signal: AbortSignal;
}

type Session = Awaited<ReturnType<typeof openGraphLive>>;
declare global {
  interface Window {
    openIdGraph?: (launch: GraphLaunch) => Promise<Pick<Session, "read" | "disconnect" | "close">>;
  }
}

export function installGraphEditor(root: HTMLElement) {
  let active = false;
  window.openIdGraph = async ({ saved, pm, opening, host, connect, signal }) => {
    signal.throwIfAborted();
    requireGraph(!active && root.isConnected && !root.childElementCount && host.enabled, "editor unavailable");
    const panel = document.createElement("section");
    const status = document.createElement("output");
    const button = document.createElement("button");
    const body = document.createElement("div");
    button.type = "button";
    button.textContent = "Rejoin";
    button.hidden = true;
    status.textContent = "Checking access…";
    status.setAttribute("aria-live", "polite");
    panel.setAttribute("aria-label", "Shared document");
    panel.append(status, button);
    root.append(panel);
    active = true;

    let live: Session | undefined, editor: EditorInstance | undefined;
    let closed = false,
      admitted = false;
    function close() {
      if (closed) return;
      closed = true;
      signal.removeEventListener("abort", close);
      window.removeEventListener("pagehide", close);
      window.removeEventListener("beforeunload", guard);
      body.removeEventListener("editor:change", update);
      button.removeEventListener("click", rejoin);
      live?.close();
      editor?.view.destroy();
      panel.remove();
      active = false;
    }
    function pending() {
      return !!editor && !closed && !!getSendableSteps(editor.view);
    }
    function guard(event: BeforeUnloadEvent) {
      if (pending()) {
        event.preventDefault();
        event.returnValue = true;
      }
    }
    function update() {
      if (closed || !admitted || !live) return;
      button.hidden = live.status !== "offline";
      status.textContent =
        live.status === "offline"
          ? pending()
            ? "Offline · Unsynced changes on this device"
            : "Offline"
          : live.status === "joining"
            ? "Rejoining…"
            : pending()
              ? "Syncing…"
              : "Live";
    }
    async function rejoin() {
      if (closed || live?.status !== "offline") return;
      try {
        await live.connect();
      } catch {
        /* Keep the same view and allow another explicit attempt. */
      }
      update();
    }
    signal.addEventListener("abort", close, { once: true });
    window.addEventListener("pagehide", close, { once: true });
    window.addEventListener("beforeunload", guard);
    try {
      const through = saved.snapshot.through;
      const version = through?.session === opening.session ? through.version : opening.initialVersion;
      editor = initEditor(
        body,
        pm,
        version,
        saved.descriptor.mode,
        (head, anchor) => live?.sendCursor(head, anchor),
        undefined,
        "graph",
      );
      live = await openGraphLive(editor, saved, opening, host, replicaTransport(connect), body, update);
      if (closed) {
        live.close();
        throw Error("Graph access withdrawn");
      }
      await live.connect();
      requireGraph(!closed && panel.isConnected && live.status === "live", "admission failed");
      admitted = true;
      button.addEventListener("click", rejoin);
      body.addEventListener("editor:change", update);
      panel.append(body);
      update();
      return {
        read() {
          requireGraph(!closed, "closed");
          return live!.read();
        },
        disconnect: live.disconnect,
        close,
      };
    } catch {
      close();
      throw Error("Unable to open this shared document");
    }
  };
}
