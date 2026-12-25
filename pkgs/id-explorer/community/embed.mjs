// Public Launchpad apps can embed one or more independent conversations.
//   const stop = mountDiscussion(container, {target: "id:app/chess", mode: "chat"});
//   stop();  // on route change or unmount
//   <id-discussion target="id:app/chess" mode="forum"></id-discussion>
// Only pass public references. Never copy a private URL or an invite here.
import { graphId, normalizeTarget } from "./discussion.mjs";
import { mountEmbeddedRoom } from "./panel.mjs";
import { hasOverride } from "./target.mjs";

const keys = ["target","mode","thread"];

// No inferred app, location, account, room, transport or cross-origin endpoint.
// Unknown options (especially a misspelled scope) must never fall back to public.
export function discussionScope(options) {
  if (!options || typeof options !== "object" || Array.isArray(options) ||
      !Object.hasOwn(options,"target") || !Object.keys(options).every(key=>keys.includes(key))) {
    throw new Error("Specify a public target, with optional mode and thread.");
  }
  const {target,mode = "chat",thread} = options;
  if (mode !== "chat" && mode !== "forum") throw new Error("Use chat or forum mode.");
  if (thread !== undefined && (typeof thread !== "string" || !graphId.test(thread))) {
    throw new Error("Invalid discussion thread.");
  }
  return {target:normalizeTarget(target),mode,thread:thread ?? null};
}

// A trusted app can itself be framed by Launchpad. Recheck every ancestor
// before requests, including overrides added by a client-side route change.
export function hostedDiscussion(frame, moduleURL = import.meta.url) {
  try {
    const origin = new URL(moduleURL).origin;
    const {body} = frame.document;
    if (!frame.navigator.onLine || !(body.hasAttribute("data-launchpad") || body.hasAttribute("data-graph-room")) ||
        new URL(frame.document.baseURI).origin !== origin) return false;
    for (;;) {
      const url = new URL(frame.location.href);
      if (!["http:", "https:"].includes(url.protocol) || url.origin !== origin ||
          !url.pathname.startsWith("/try/") || hasOverride(url.searchParams)) return false;
      if (frame === frame.parent) return true;
      frame = frame.parent;
    }
  } catch {
    // The browser denies access to a cross-origin ancestor.
    return false;
  }
}

// A fresh host gives the existing renderer a separate shadow root, composer,
// cursor and draft map. Leave all of the container's other children in place.
export function mountDiscussion(container, options) {
  const scope = discussionScope(options);
  if (!container?.isConnected || container.ownerDocument !== document || !hostedDiscussion(window)) {
    throw new Error("Open this discussion in a connected public Launchpad app.");
  }
  const host = document.createElement("aside");
  const controller = new AbortController();
  const {signal} = controller;
  const guard = () => !signal.aborted && host.isConnected && host.parentNode === container &&
    host.ownerDocument === document && hostedDiscussion(window);
  function unmount() {
    controller.abort();
    host.remove();
  }
  container.append(host);
  try {
    mountEmbeddedRoom(host,{...scope,signal,guard});
  } catch (error) {
    unmount();
    throw error;
  }
  return unmount;
}

// Treat routing attributes just like API options. Presentation-only changes
// should not reset a reader's active thread or unsent draft.
const presentation = name => /^(?:class|id|role|slot|style|title|dir|lang|hidden|part|tabindex|aria-.+|data-testid)$/.test(name);
if (typeof customElements !== "undefined" && !customElements.get("id-discussion")) {
  customElements.define("id-discussion", class extends HTMLElement {
    #unmount;
    #observer = new MutationObserver(changes=>{
      if (changes.some(change=>!presentation(change.attributeName))) this.#render();
    });
    connectedCallback() {
      this.#observer.observe(this,{attributes:true});
      this.#render();
    }
    disconnectedCallback() {
      this.#observer.disconnect();
      this.#unmount?.();
      this.#unmount = undefined;
    }
    #render() {
      this.#unmount?.();
      const options = Object.fromEntries(this.getAttributeNames().filter(name=>!presentation(name))
        .map(name=>[name,this.getAttribute(name)]));
      try {
        this.#unmount = mountDiscussion(this,options);
      } catch {
        const notice = document.createElement("p");
        notice.setAttribute("role","status");
        notice.textContent = "Discussion unavailable. Check the public target and Launchpad connection.";
        this.append(notice);
        this.#unmount = () => notice.remove();
      }
    }
  });
}
