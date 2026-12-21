// Organising and discovery panel for the core graph app (#14037).
// id-web serves it at /apps/graph/organise.js, beside the shared renderer.
//
// The Rummager half on the live page: put the selected object into a
// collection, start a collection holding it, hang a typed link off it, and
// see what links here and what changed, and read the selected object
// composed live, with its embeds drawn in, and carry it out or in as a
// signed D4 bundle. Every control calls the core-graph
// API as the page's viewer; the server decides what the viewer may read and
// change, so the panel only shows what the API answers.
//
// Ids, verbs and change names only ever reach the page through
// textContent, never as markup.
(function (root) {
  "use strict";

  // The server's error codes, said in words. An unknown code is shown as it
  // came, so nothing is hidden behind a generic message.
  const ERRORS = {
    write_forbidden: "You can't change that.",
    not_found: "That isn't here.",
    id_taken: "That id is already taken.",
    field_required: "Fill in the id first.",
    actor_required: "There is no viewer to act as.",
    verb_not_kept: "The core graph doesn't keep that kind of link.",
    source_not_found: "The selected object isn't in the core graph.",
    focus_unavailable: "You can't read that here.",
    invalid_base64: "That isn't a bundle.",
    bad_signature: "The bundle's signature doesn't check out.",
    entry_malformed: "The bundle holds an entry the core graph can't read.",
  };

  function errorText(code) {
    return Object.prototype.hasOwnProperty.call(ERRORS, code)
      ? ERRORS[code]
      : `Refused: ${code}`;
  }

  function backlinkLine(link) {
    return `${link.verb} from ${link.source}`;
  }

  function changeLine(change) {
    return `#${change.seq} ${change.id}: ${change.what}`;
  }

  // The composed view as plain lines, in reading order. An embed the viewer
  // may not read is one line that names nothing about it.
  function composedLines(body) {
    if (!body || !body.ok) return ["You can't read this here."];
    if (body.kind === "collection") {
      const members = body.members.map((m) => `${m.title || m.id}: ${m.body}`);
      return [`Collection ${body.id}`].concat(
        members.length ? members : ["Nothing in it that you can read."],
      );
    }
    const lines = [body.title || body.id, body.body];
    for (const embed of body.embeds) {
      if (embed.status !== "shown") {
        lines.push("[embed not available to you]");
      } else if (embed.collection) {
        lines.push(`[${embed.kind}] collection ${embed.id}`);
        for (const m of embed.members) lines.push(`  ${m.title || m.id}: ${m.body}`);
        if (!embed.members.length) lines.push("  Nothing in it that you can read.");
      } else {
        lines.push(`[${embed.kind}] ${embed.title || embed.id}: ${embed.body}`);
      }
    }
    return lines;
  }

  // What an import did, in one line.
  function importLine(body) {
    const parts = [`Imported ${body.imported.length}`];
    if (body.kept_existing.length) {
      parts.push(`left ${body.kept_existing.length} already here as they were`);
    }
    if (body.links_not_kept.length) {
      parts.push(`${body.links_not_kept.length} links not kept`);
    }
    return `${parts.join(", ")}.`;
  }

  // A link id is taken once and never replaced, so each new link gets a
  // fresh one: the verb, the time and a random tail.
  function newLinkId(verb, nowMs, random) {
    const tail = Math.floor(random * 0x100000000).toString(36);
    return `link:${verb}:${nowMs.toString(36)}:${tail}`;
  }

  function fill(doc, list, lines, empty) {
    while (list.firstChild) list.removeChild(list.firstChild);
    for (const line of lines.length ? lines : [empty]) {
      const item = doc.createElement("li");
      item.textContent = line;
      list.appendChild(item);
    }
  }

  function call(url, init) {
    return fetch(url, init).then((response) =>
      response.json().then(
        (body) => body,
        () => ({ ok: false, error: `http_${response.status}` }),
      ),
    );
  }

  function post(url, body) {
    return call(url, {
      method: "POST",
      headers: { "content-type": "application/json", accept: "application/json" },
      body: JSON.stringify(body),
    });
  }

  function query(path, params) {
    const search = new URLSearchParams(params);
    return call(`${path}?${search}`, { headers: { accept: "application/json" } });
  }

  // `handle` is what the renderer's mount returned; `load(id)` fetches the
  // frame focused on `id`, as boot.js does.
  function mount(doc, data, handle, load) {
    const $ = (id) => doc.getElementById(id);
    const viewer = data.viewer;
    const status = $("organise-status");
    let since = 0;
    // True while refresh() redraws, so the redraw's own selection changes
    // don't each ask for backlinks; refresh asks once afterwards.
    let redrawing = false;

    function subject() {
      return handle.state.selected || handle.state.focus;
    }

    function say(text) {
      status.textContent = text;
    }

    function showBacklinks() {
      const id = subject();
      $("selected").textContent = id;
      return query("/api/core-graph/backlinks", { id, viewer }).then((body) => {
        const lines = body && body.ok ? body.links.map(backlinkLine) : [];
        fill(doc, $("backlinks"), lines, "Nothing links here that you can see.");
      });
    }

    function showComposed() {
      const id = subject();
      return query("/api/core-graph/compose", { id, viewer }).then((body) => {
        const box = $("composed");
        while (box.firstChild) box.removeChild(box.firstChild);
        for (const line of composedLines(body)) {
          const para = doc.createElement("p");
          para.textContent = line;
          box.appendChild(para);
        }
      });
    }

    // What follows the subject: what links here and the composed view.
    function showSubject() {
      return Promise.all([showBacklinks(), showComposed()]);
    }

    function moreChanges() {
      return query("/api/core-graph/changes", { viewer, since: String(since) }).then((body) => {
        if (!body || !body.ok) return;
        const list = $("changes");
        if (body.truncated) {
          const gap = doc.createElement("li");
          gap.textContent = "Older changes are no longer kept.";
          list.appendChild(gap);
        }
        for (const change of body.changes) {
          const item = doc.createElement("li");
          item.textContent = changeLine(change);
          list.appendChild(item);
        }
        since = body.next;
      });
    }

    // Redraw from a fresh frame after a change, keeping the selection when
    // the new frame still holds it.
    function refresh() {
      const focus = handle.state.focus;
      const kept = handle.state.selected;
      return load(focus).then((frame) => {
        if (!frame) return;
        data.frames = {};
        data.frames[focus] = frame;
        redrawing = true;
        try {
          handle.focus(focus);
          if (kept && frame.nodes.some((node) => node.id === kept)) handle.identify(kept);
        } finally {
          redrawing = false;
        }
        return Promise.all([showSubject(), moreChanges()]);
      });
    }

    function act(request, done) {
      return request.then((body) => {
        if (body && body.ok) {
          say(done);
          return refresh();
        }
        say(errorText(body ? body.error : "no_answer"));
        return null;
      });
    }

    function collectionId() {
      return $("collection-id").value.trim();
    }

    $("collect").addEventListener("click", () => {
      const id = collectionId();
      if (!id) return say(errorText("field_required"));
      const member = subject();
      return act(
        post("/api/core-graph/collection/add", { id, member_id: member, actor: viewer }),
        `Added ${member} to ${id}.`,
      );
    });

    $("new-collection").addEventListener("click", () => {
      const id = collectionId();
      if (!id) return say(errorText("field_required"));
      const member = subject();
      return act(
        post("/api/core-graph/collection", {
          id,
          owner: viewer,
          members: [member],
          actor: viewer,
          create_only: true,
        }),
        `Started ${id} with ${member}.`,
      );
    });

    $("link").addEventListener("click", () => {
      const target = $("link-target").value.trim();
      if (!target) return say("Fill in what to link to first.");
      const verb = $("link-verb").value;
      const source = subject();
      return act(
        post("/api/core-graph/link", {
          id: newLinkId(verb, Date.now(), Math.random()),
          verb,
          source,
          target,
          actor: viewer,
        }),
        `Linked ${source} as ${verb} to ${target}.`,
      );
    });

    // A change elsewhere can alter what the composed view draws in, so
    // checking for changes reads it again too.
    // Export carries what the viewer sees around the subject; the bundle
    // lands in the text box to copy. Import takes the box's bundle in as
    // the viewer's own private copies.
    $("export").addEventListener("click", () => {
      const focus = subject();
      return post("/api/d5/export", { viewer, focus }).then((body) => {
        if (!body || !body.ok) return say(errorText(body ? body.error : "no_answer"));
        $("bundle").value = body.bundle_b64;
        return say(`Bundle of ${body.object_count} entries around ${focus}: ${body.bundle_uri}`);
      });
    });

    $("import").addEventListener("click", () => {
      const bundle = $("bundle").value.trim();
      if (!bundle) return say("Paste a bundle first.");
      return post("/api/d5/import", { bundle_b64: bundle, actor: viewer }).then((body) => {
        if (!body || !body.ok) return say(errorText(body ? body.error : "no_answer"));
        say(importLine(body));
        return refresh();
      });
    });

    $("changes-more").addEventListener("click", () =>
      Promise.all([moreChanges(), showComposed()]),
    );

    data.onSelect = () => (redrawing ? undefined : showSubject());
    showSubject();
    moreChanges();
    return { refresh, showBacklinks, showComposed, moreChanges };
  }

  const api = {
    errorText,
    backlinkLine,
    changeLine,
    composedLines,
    importLine,
    newLinkId,
    mount,
  };
  if (typeof module === "object" && module.exports) {
    module.exports = api;
  } else {
    root.IdGraphOrganise = api;
  }
})(typeof globalThis !== "undefined" ? globalThis : this);
