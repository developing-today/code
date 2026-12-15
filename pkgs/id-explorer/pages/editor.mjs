import {collab, getVersion, sendableSteps} from "prosemirror-collab";
import {EditorState, Selection} from "prosemirror-state";
import {Decoration, DecorationSet, EditorView} from "prosemirror-view";
import {colorCSS, colorPolicy, cursorHues, displayName} from "../player/club/identity.mjs";
import {lookupPeople} from "../community/people.mjs";
import {schema, validateDoc} from "./schema.mjs";
import {mapSelection, MAX_STEP_BYTES, outbound, receive, sizeOf} from "./collaboration.mjs";
import {formattingPlugins, toolbar} from "./formatting.mjs";
import {imageSource} from "./image.mjs";

function remoteCursors(state, peers, people, confirmed) {
  if (!peers.length) return DecorationSet.empty;
  const decorations = [];
  const {strict, palette} = colorPolicy();
  const hues = cursorHues(peers.filter(p=>p.id).map(({id})=>({
    id,hue:people.find(row=>row.id===id)?.hue,
  })),strict);
  const local = sendableSteps(state)?.steps || [];
  for (const peer of peers) {
    if (!peer.id) continue;
    const selection = mapSelection(peer, state, confirmed, local);
    if (!selection) continue;
    const {anchor, head} = selection;
    const person = people.find(row => row.id === peer.id);
    const name = displayName(peer.id, person?.alias, person?.pet);
    const tint = colorCSS(hues.get(peer.id), palette);
    if (anchor !== head) decorations.push(Decoration.inline(Math.min(head, anchor), Math.max(head, anchor),
      {class:"page-peer-range"}));
    decorations.push(Decoration.widget(head, () => {
      const cursor = document.createElement("span");
      cursor.className = "page-peer-caret";
      cursor.setAttribute("aria-hidden", "true");
      cursor.style.setProperty("--peer-color", tint);
      const flag = document.createElement("bdi");
      flag.textContent = name;
      cursor.append(flag);
      return cursor;
    }, {key:JSON.stringify([peer.id, peer.client, name, tint]), side:-1, ignoreSelection:true, stopEvent:() => true}));
  }
  return DecorationSet.create(state.doc, decorations);
}

function insertedText(state) {
  // On access loss, expose only direct text insertions by this tab to the
  // same authenticated writer. Never keep a snapshot of the old page.
  return (sendableSteps(state)?.steps || []).map(step => {
    if (step.from !== step.to || !step.slice) return "";
    const {content} = step.slice;
    return content.textBetween(0, content.size, "\n");
  }).join("");
}

function recovery(text) {
  const section = document.createElement("details");
  section.className = "page-recovery";
  const summary = document.createElement("summary");
  summary.textContent = "Recover inserted text";
  const field = document.createElement("textarea");
  field.setAttribute("aria-label", "Text from unsent edits");
  field.readOnly = true;
  field.value = text;
  field.addEventListener("focus", () => field.select());
  section.append(summary, field);
  return section;
}

export function mountEditor({mount, page, doc, viewer, api, onPeers, onStatus, onAccess}) {
  const client = Array.from(crypto.getRandomValues(new Uint8Array(16)), byte => byte.toString(16).padStart(2, "0")).join("");
  const root = document.createElement("div");
  root.className = "page-editor";
  const note = document.createElement("div");
  note.className = "page-editor-note";
  note.setAttribute("role", "status");
  const retry = document.createElement("button");
  retry.type = "button";
  retry.textContent = "Retry";
  retry.hidden = true;
  root.append(note, retry);
  mount.replaceChildren(root);

  let stopped = false, frozen = false, tools, timer, flight, failures = 0;
  let peers = [], people = [], lookupKey = "", refreshAt = 0;
  let pendingImage = null, bookmark = null, more = false, due = Infinity, lastWrite = 0;
  const confirmed = [];
  const editable = () => page.canEdit && !stopped && !frozen;
  const stateFor = (value, version) => EditorState.create({
    doc:validateDoc(value),
    plugins:[collab({version, clientID:client}), ...formattingPlugins(() => tools.showLink())],
  });
  const view = new EditorView(root, {
    state:stateFor(doc, page.version),
    editable,
    attributes:{role:"textbox", "aria-label":"Page content", "aria-multiline":"true"},
    decorations:state => remoteCursors(state, peers, people, confirmed),
    dispatchTransaction(tr) {
      if (stopped || (tr.docChanged && !editable())) return;
      if (tr.docChanged) {
        if (tr.steps.some(step => sizeOf(step) + 3 > MAX_STEP_BYTES) || sizeOf(tr.doc) > 900 * 1024) {
          note.textContent = "This edit is too large. Paste smaller sections or remove an image.";
          return;
        }
        note.textContent = "";
      }
      if (bookmark) bookmark = bookmark.map(tr.mapping);
      view.updateState(view.state.apply(tr));
      tools.update();
      if (tr.docChanged) {
        if (!failures) onStatus("Saving…");
        schedule(130);
      } else if (tr.selectionSet && peers.length) schedule(220);
    },
    handlePaste(_view, event) { return fileEvent(event.clipboardData); },
    handleDrop(_view, event, _slice, moved) {
      if (moved) return false;
      const pos = view.posAtCoords({left:event.clientX, top:event.clientY})?.pos;
      return fileEvent(event.dataTransfer, pos);
    },
    handleDOMEvents:{
      blur() { schedule(150); return false; },
      focus() { schedule(150); return false; },
      compositionend() { schedule(100); return false; },
    },
  });
  tools = toolbar(root, view, insertImage);
  tools.update();

  function fileEvent(data, pos) {
    const image = Array.from(data?.files || []).find(file => file.type.startsWith("image/"));
    if (!image) return false;
    insertImage(image, pos);
    return true;
  }

  function insertImage(file, pos) {
    if (!editable()) return;
    if (pendingImage) { note.textContent = "Finish adding this image first."; return; }
    const selection = pos == null ? view.state.selection : Selection.near(view.state.doc.resolve(pos));
    bookmark = selection.getBookmark();
    note.textContent = "Preparing image…";
    pendingImage = imageSource(file).then(src => {
      if (!editable() || !bookmark) return;
      const tr = view.state.tr.setSelection(bookmark.resolve(view.state.doc));
      view.dispatch(tr.replaceSelectionWith(schema.nodes.image.create({src}), false).scrollIntoView());
      view.focus();
    }).catch(error => {
      if (!stopped) note.textContent = error.message || "This image could not be opened.";
    }).finally(() => { pendingImage = bookmark = null; });
  }

  function dirty() { return !stopped && !!(pendingImage || sendableSteps(view.state)); }

  function setAccess(value) {
    if (stopped || value.id !== page.id) return;
    if (value.policy !== page.policy && (dirty() || view.composing)) {
      pauseForSharing(value);
      return;
    }
    page = value;
    view.setProps({editable});
    tools.update();
    if (!page.canEdit && dirty()) freeze("Write access changed. Copy any unsaved changes before leaving.");
  }

  // A clean poll can become a dirty one before the response arrives. Keep
  // those steps bound to the old audience until their author explicitly accepts.
  function pauseForSharing(value) {
    if (frozen) return;
    freeze("Sharing changed. Your pending edits are still here. Review who can see the page before saving.");
    onAccess(value);
    if (!value.canEdit || getVersion(view.state) !== value.version || pendingImage) {
      note.textContent += " Copy your changes before reopening.";
      return;
    }
    const review = document.createElement("button");
    review.type = "button";
    review.textContent = "Save to " + value.scope + " page";
    review.onclick = () => {
      if (stopped || !frozen) return;
      review.remove();
      page = value;
      frozen = false;
      note.textContent = "";
      view.setProps({editable});
      tools.update();
      void poll();
    };
    note.after(review);
  }

  function updatePage(value) {
    const changed = ["title","owner","group","scope","write","canEdit","canManage","policy","source","updated","version"]
      .some(k => page[k] !== value[k]) || ["readers","writers"].some(k => JSON.stringify(page[k]) !== JSON.stringify(value[k]));
    if (!changed) return;
    if (value.canEdit !== page.canEdit) setAccess(value);
    else page = value;
    onAccess(value);
  }

  function stop() {
    if (stopped) return;
    stopped = true;
    clearTimeout(timer);
    window.removeEventListener("online", wake);
    document.removeEventListener("visibilitychange", wake);
    view.destroy();
    root.replaceChildren();
    people = peers = [];
    bookmark = null;
  }

  function loseAccess(current) {
    if (stopped) return;
    const unsaved = dirty();
    const text = viewer && viewer === current ? insertedText(view.state) : "";
    stop();
    if (text) root.append(recovery(text));
    onPeers([], []);
    onAccess(null, {dirty:unsaved});
  }

  function freeze(message) {
    frozen = true;
    clearTimeout(timer);
    peers = people = [];
    view.setProps({editable});
    tools.update();
    note.textContent = message;
    onStatus("Changes not saved", "error");
    onPeers([], []);
  }

  function present(list) {
    peers = (list || []).filter(peer => peer.id !== viewer || peer.client !== client);
    const ids = [...new Set(peers.map(peer => peer.id).filter(Boolean))].sort().slice(0, 48);
    const key = ids.join(",");
    people = people.filter(person => ids.includes(person.id));
    onPeers(peers, people);
    if (key === lookupKey && Date.now() < refreshAt) return;
    lookupKey = key;
    refreshAt = Date.now() + 60_000;
    if (!ids.length) return;
    lookupPeople(ids).then(result => {
      if (stopped || frozen || key !== lookupKey) return;
      if (result.viewer !== viewer) return loseAccess(result.viewer);
      people = result.people;
      onPeers(peers, people);
      if (!view.composing) view.updateState(view.state);
    }).catch(() => { refreshAt = Date.now() + 12_000; });
  }

  // If another tab has compacted our base document, fetch the current head
  // only while this editor is clean. Never replay stale offsets on a new doc.
  async function reopen() {
    const latest = await api({op:"open", id:page.id, actor:viewer});
    if (stopped) return;
    if (latest.viewer !== viewer) return loseAccess(latest.viewer);
    if (dirty() || view.composing) {
      if (latest.page.policy !== page.policy) return pauseForSharing(latest.page);
      freeze("This page changed while you were away. Copy your changes before reopening it.");
      return;
    }
    confirmed.length = 0;
    view.updateState(stateFor(latest.doc, latest.page.version));
    updatePage(latest.page);
    tools.update();
    present(latest.peers);
    more = false;
    onStatus(page.canEdit ? "Saved" : "Reading", "success");
  }

  async function synchronize() {
    const state = view.state;
    const request = {op:"sync", id:page.id, actor:viewer, client, policy:page.policy, version:getVersion(state)};
    const steps = outbound(state);
    if (steps.length) {
      request.steps = steps;
      lastWrite = Date.now();
    }
    // Positions refer to the post-edit document only if we sent all local
    // steps. A peer cannot use these offsets on an earlier batch.
    if (viewer && editable() && view.hasFocus() && !document.hidden &&
        (!steps.length || steps.length === sendableSteps(state).steps.length)) {
      const {anchor, head} = state.selection;
      request.cursor = {anchor, head, version:request.version + steps.length};
    } else request.cursor = null;
    let result;
    try {
      result = await api(request);
    } catch (error) {
      if (error.status === 409 && error.reset && !stopped) return reopen();
      throw error;
    }
    if (stopped) return;
    if (result.viewer !== viewer || result.page.id !== page.id) return loseAccess(result.viewer);
    // Android IMEs may still be replacing a provisional word. The next poll
    // can retrieve this same batch once composition is committed.
    if (view.composing) return;
    if (frozen) return;
    if (result.page.policy !== page.policy && dirty()) return pauseForSharing(result.page);
    const before = view.state;
    const {next, maps, mapping, dropped} = receive(before, result, client);
    if (bookmark && mapping) bookmark = bookmark.map(mapping);
    confirmed.push(...maps);
    if (confirmed.length > 128) confirmed.splice(0, confirmed.length - 128);
    more = result.more;
    if (dropped) {
      const text = insertedText(before);
      if (text) root.prepend(recovery(text));
      note.textContent = "Someone edited the same section. Review the current text.";
    }
    present(result.peers);
    view.updateState(next);
    tools.update();
    updatePage(result.page);
    if (frozen || stopped) return;
    const status = dirty() ? "Saving…" : more ? "Catching up…" : page.canEdit ? "Saved" : "Reading";
    onStatus(status, dirty() || more ? "info" : "success");
  }

  // Exactly one request in flight. A retry starts from getVersion(state),
  // including edits made while a previous request was travelling.
  function poll() {
    if (stopped || frozen) return Promise.resolve(false);
    if (flight) return flight;
    clearTimeout(timer);
    due = Infinity;
    if (view.composing) { schedule(250); return Promise.resolve(false); }
    flight = synchronize().then(() => {
      failures = 0;
      retry.hidden = true;
      return !stopped && !frozen;
    }).catch(error => {
      if (stopped) return false;
      if ([401, 403, 404, 409].includes(error.status)) loseAccess(error.viewer);
      else if ([400, 413, 422].includes(error.status) || error instanceof RangeError) {
        freeze("The page could not be synchronized. Copy unsaved changes before reopening.");
      } else {
        failures++;
        retry.hidden = false;
        onStatus(dirty() ? "Offline · unsaved edits · retrying" : "Disconnected · retrying", "error");
      }
      return false;
    }).finally(() => {
      flight = null;
      if (stopped || frozen) return;
      const delay = failures ? Math.min(30_000, 1000 * 2 ** Math.min(failures - 1, 5))
        : view.composing ? 250 : more || sendableSteps(view.state) ? 40 : document.hidden ? 7000 : peers.length ? 380 : 2000;
      schedule(delay, true);
    });
    return flight;
  }
  function schedule(delay, force = false) {
    if (stopped || frozen || flight || (failures && !force)) return;
    // Stay below the write budget during continuous typing. Pull-only
    // requests and an explicit flush can still run immediately.
    if (sendableSteps(view.state)) delay = Math.max(delay, lastWrite + 190 - Date.now());
    const next = Date.now() + delay;
    if (!force && due <= next) return;
    due = next;
    clearTimeout(timer);
    timer = setTimeout(poll, delay);
  }
  function wake() { if (!document.hidden || dirty()) void poll(); }
  async function flush() {
    if (pendingImage) await pendingImage;
    if (flight && !await flight && dirty()) return false;
    while (dirty()) if (!await poll()) return false;
    return !stopped && !frozen;
  }

  retry.addEventListener("click", wake);
  window.addEventListener("online", wake);
  document.addEventListener("visibilitychange", wake);
  schedule(0);
  return {dirty, flush, setAccess, loseAccess, destroy() { stop(); root.remove(); }};
}
