// The same subscription manager serves Chat, Forum and the offline reader.
// Only explicit follows persist. Reading an existing copy never pulls.
import { digest } from "../graph/pack.mjs";
import { discussionURL, graphId } from "./discussion.mjs";
import { pullObject, referencePack } from "./objects.mjs";
import { createReplica } from "./replica.mjs";

function el(tag, text, name) {
  const node = document.createElement(tag);
  if (name) node.className = name;
  if (text != null) node.textContent = text;
  return node;
}

function button(label, action) {
  const node = el("button",label);
  node.type = "button";
  node.onclick = action;
  return node;
}

function choice(label, checked = false) {
  const box = el("label"), input = el("input");
  input.type = "checkbox";
  input.checked = checked;
  box.append(input,label);
  return {box,input};
}

function notice() {
  const node = el("div",null,"pull-notice");
  node.setAttribute("role","status");
  return node;
}

function connected({guard,signal}) {
  return !signal?.aborted && navigator.onLine && guard();
}

const short = id => id.slice(-10);
const key = s => s && JSON.stringify([s.room,s.target,s.category,s.thread]);
const time = value => new Date(value).toLocaleString();

// Do not put the URL, query string, actor or invite in a list of follows.
// A short fingerprint distinguishes different targets on the same host.
function title(scope) {
  const {target,room,category,thread} = scope;
  const parts = ["#"+room];
  if (target) {
    if (graphId.test(target)) parts.push("Object "+short(target));
    else if (/^id:app\/[a-z0-9_-]{1,80}$/.test(target)) parts.push(target.slice(7));
    else {
      const name = target.startsWith("id:") ? "ID" : new URL(target).hostname;
      parts.push(name+" · "+short(digest(new TextEncoder().encode(target))));
    }
  }
  if (category) parts.push("#"+category);
  if (thread) parts.push("Thread "+short(thread));
  return parts.join(" · ");
}

// Keep the page poller independent of any particular embed. Each panel
// has its own guarded reader so an unmounted panel cannot borrow another
// panel's permission to finish an outstanding pull.
const events = new EventTarget();
function onChange(scope) {
  events.dispatchEvent(new CustomEvent("change",{detail:scope}));
}

let stopFollowing;
export function startFollowing({guard,signal}) {
  if (signal?.aborted) return () => {};
  if (stopFollowing) return stopFollowing;
  const halt = createReplica({guard,signal,onChange}).start();
  function stop() {
    if (stopFollowing !== stop) return;
    stopFollowing = null;
    halt();
    signal?.removeEventListener("abort",stop);
  }
  stopFollowing = stop;
  signal?.addEventListener("abort",stop,{once:true});
  return stop;
}

// Local bytes only. Canvas keeps the page's same-origin image policy intact.
// Limit display memory and release the decoder even if drawing fails.
function picture(bytes) {
  const box = el("div");
  const show = button("Show saved image",async () => {
    show.disabled = true;
    let bitmap;
    try {
      bitmap = await createImageBitmap(new Blob([bytes]));
      if (!box.isConnected) return;
      const canvas = el("canvas");
      const scale = Math.min(1,960/Math.max(bitmap.width,bitmap.height));
      canvas.width = Math.max(1,Math.round(bitmap.width*scale));
      canvas.height = Math.max(1,Math.round(bitmap.height*scale));
      canvas.setAttribute("role","img");
      canvas.setAttribute("aria-label","Saved image from this post");
      canvas.getContext("2d").drawImage(bitmap,0,0,canvas.width,canvas.height);
      show.disabled = false;
      box.replaceChildren(canvas,button("Hide image",()=>box.replaceChildren(show)));
    } catch {
      box.textContent = "This saved image cannot be displayed.";
    } finally { bitmap?.close(); }
  });
  box.append(show);
  return box;
}

function reader(page, saved, options) {
  const {scope,items,updated,more} = page;
  const area = el("section",null,"saved-posts");
  area.append(el("h4",title(scope)));
  if (!updated) {
    area.append(el("div","No copy yet. Pull when connected to save the first posts."));
    return area;
  }
  area.append(el("div",(saved ? "Saved" : "One-time pull")+" · "+time(updated)+" · "+items.length+
    (items.length === 1 ? " post" : " posts"),"stamp"));
  if (more) area.append(el("div","More updates are available. Pull again to catch up."));
  if (!items.length) area.append(el("div","No posts in this copy yet."));
  const rows = el("div",null,"saved-list");
  const posts = new Map();
  for (const item of items) {
    const row = el("article");
    row.tabIndex = -1;
    posts.set(item.id,row);
    const stamp = el("div",null,"stamp");
    stamp.append(el("strong",item.id === scope.thread ? "Original post" : short(item.id)),
      el("time",time(item.created)));
    if (item.category) stamp.append(el("span","#"+item.category));
    for (const [name,id] of [["Reply to",item.replyTo],["Quotes",item.quote]]) {
      if (!id) continue;
      const label = name+" "+short(id);
      if (items.some(post=>post.id === id))
        stamp.append(button(label,()=>posts.get(id).focus()));
      else stamp.append(el("span",label));
    }
    const body = el("div",item.text ?? "Reference only","saved-body");
    body.dir = "auto";
    row.append(stamp,body);
    if (item.image) row.append(item.image.bytes ? picture(item.image.bytes) :
      el("div","Image not saved","stamp"));
    row.append(objectTools(item,options));
    rows.append(row);
  }
  area.append(rows);
  return area;
}

function confirm(label, action, perform) {
  const box = el("span",null,"tools");
  const trigger = button(label,()=>{
    const accept = button(action,perform);
    box.replaceChildren(accept,button("Cancel",()=>{ box.replaceChildren(trigger); trigger.focus(); }));
    accept.focus();
  });
  box.append(trigger);
  return box;
}

export function followTools({scope,guard,signal}) {
  const panel = el("details",null,"follow-tools");
  panel.append(el("summary","Following & offline"));
  if (signal?.aborted) return panel;
  const options = {guard,signal};
  const replica = createReplica({guard,signal,onChange});
  const fieldset = el("fieldset"), info = notice(), output = el("div");
  fieldset.setAttribute("aria-label","Follow public discussions");
  panel.append(el("p","Follow up to 8 public discussions. While Launchpad is open it checks for new posts. Anyone using this browser can read the saved copies, up to 32 posts or 3 MiB each."),
    fieldset,info,output);
  let running = false, selected, generation = 0;

  function show(page, saved = true) {
    if (!panel.open || signal?.aborted) page = null;
    selected = page && saved ? key(page.scope) : null;
    output.replaceChildren(...(page ? [reader(page,saved,options)] : []));
  }

  async function run(work) {
    if (running || signal?.aborted) return;
    running = fieldset.disabled = true;
    info.textContent = "Working…";
    let status;
    try { status = await work(); }
    catch (error) {
      status = error.name === "AbortError" ? "Pull paused. Try again when connected." :
        error.message || "Could not update this copy.";
    } finally {
      running = fieldset.disabled = false;
      if (panel.open && !signal?.aborted) {
        info.textContent = status || "";
        await refresh();
      }
    }
  }

  function pull(topic,save,once = false) {
    return run(async () => {
      if (save) await replica.follow(topic);
      if (!connected(options)) return save ? "Following. Posts will load when connected." : "Reconnect to pull new posts.";
      const page = await (once ? replica.preview(topic) : replica.pull(topic));
      if (!page) return "This discussion is no longer followed.";
      show(page,!once);
      return once ? "Preview only. No copy was saved." : "Saved for offline reading.";
    });
  }

  function current(topic) {
    const box = el("div",null,"follow-current");
    const images = choice("Save image files");
    const actions = el("div",null,"tools");
    function request(once) {
      if (key(scope()) !== key(topic)) {
        info.textContent = "Discussion changed. Check the new selection.";
        return refresh();
      }
      return pull({...topic,images:images.input.checked},!once,once);
    }
    actions.append(button("Pull once",()=>request(true)),button("Follow this discussion",()=>request(false)));
    box.append(el("strong",title(topic)),images.box,actions,
      el("small","Pull once to inspect recent posts without saving them."));
    return box;
  }

  function card(topic) {
    const box = el("div",null,"follow-card");
    const actions = el("div",null,"tools");
    const images = choice("Save image files",topic.images);
    const update = button("Apply image setting",()=>{
      if (selected === key(topic)) show(null);
      pull({...topic,images:images.input.checked},true);
    });
    update.hidden = true;
    images.input.onchange = () => { update.hidden = images.input.checked === topic.images; };
    actions.append(button("Read saved posts",()=>run(async () => {
      const page = await replica.read(topic);
      show(page);
      return page?.updated ? "Reading this browser’s copy." : "No saved copy yet.";
    })),button("Pull now",()=>pull(topic,false)),
      confirm("Unfollow","Remove saved posts",()=>run(async () => {
        await replica.unfollow(topic);
        if (selected === key(topic)) show(null);
        return "Unfollowed and removed this browser’s copy.";
      })));
    box.append(el("strong",title(topic)),images.box,update,actions);
    return box;
  }

  async function refresh() {
    if (!panel.open || signal?.aborted || running) return;
    const ticket = ++generation;
    let topics = [];
    try { topics = await replica.list(); }
    catch { info.textContent = "Browser storage unavailable. You can still pull once."; }
    if (ticket !== generation || !panel.open || running || signal?.aborted) return;
    const now = scope();
    const followed = topics.find(t=>key(t) === key(now));
    fieldset.replaceChildren();
    if (!now) fieldset.append(el("div","Open a public room, object or thread to follow it."));
    else if (!followed) fieldset.append(current(now));
    if (!topics.length) return;
    fieldset.append(el("h4","Following · "+topics.length));
    if (followed) fieldset.append(card(followed));
    for (const topic of topics) if (topic !== followed) fieldset.append(card(topic));
    fieldset.append(confirm("Clear all","Remove all copies",()=>run(async () => {
      await replica.clear();
      show(null);
      return "All follows and saved posts removed.";
    })));
  }

  events.addEventListener("change",async ({detail})=>{
    if (running || !panel.open) return;
    if (!detail) { show(null); return refresh(); }
    if (key(detail) !== selected) return;
    try {
      const page = await replica.read(detail);
      if (!panel.open || running || signal?.aborted || key(detail) !== selected) return;
      if (!page) { show(null); return refresh(); }
      info.textContent = "Copy updated. Read saved posts again to refresh.";
    } catch { /* Keep the current view during transient storage errors. */ }
  },{signal});
  panel.addEventListener("scopechange",refresh);
  panel.ontoggle = () => {
    if (panel.open) refresh();
    else {
      show(null);
      fieldset.replaceChildren();
      info.textContent = "";
    }
  };
  return panel;
}

// Display typed graph information only. Source hints, URLs, arbitrary object
// properties and embedded commands never become HTML or automatic requests.
function references(post, options, info) {
  const result = el("div",null,"object-list");
  const labels = new Map([[post.id,"Post"]]);
  if (post.action) labels.set(post.action.id,"Action · "+post.action.value.verb);
  const download = button("Download references",()=>{
    try {
      const bytes=referencePack(post);
      const href=URL.createObjectURL(new Blob([bytes],{type:"application/octet-stream"}));
      const a=el("a");
      a.href=href;
      a.download="discussion-"+short(post.id)+".idgraph";
      a.click();
      setTimeout(()=>URL.revokeObjectURL(href),30000);
      info.textContent="Reference pack prepared. Open it in Connections to inspect these relationships.";
    } catch {
      info.textContent="This selection refers to a collection or a further graph. Open it in Connections to export.";
    }
  });
  result.append(download);
  const add = (id,label) => {
    if (graphId.test(id) && !labels.has(id)) labels.set(id,label);
  };
  const names = new Map([["reply","Reply to"],["quote","Quoted post"],["image","Image"],
    ["comment","Discussion target"],["publishes","Publication"],["reference","App reference"]]);
  for (const {id,object} of post.edges || []) {
    if (object.kind === "link") {
      const outgoing = object.from === post.id;
      const name = names.get(object.relation) || "Related object";
      add(outgoing ? object.to : object.from,outgoing ? name : "Linked from");
      add(id,"Link · "+name);
    } else if (object.kind === "property") add(id,"Property");
  }
  if (post.action) add(post.action.id,"App action");
  if (post.image) add(post.image.id,"Image");
  for (const {id} of post.refs || []) add(id,"Reference");

  for (const [id,label] of labels) {
    const row = el("div",null,"object-ref");
    const code = el("code",id);
    const tools = el("div",null,"tools");
    tools.append(el("strong",label),button("Copy ID",async () => {
      try { await navigator.clipboard.writeText(id); info.textContent = "ID copied."; }
      catch { info.textContent = "Select the ID below to copy it."; }
    }),button("Discuss",()=>{
      if (!connected(options)) { info.textContent = "Reconnect to open the public discussion."; return; }
      window.open(discussionURL(id),"_blank","noopener,noreferrer");
    }));
    row.append(tools,code);
    result.append(row);
  }
  return result;
}

export function objectTools(item,{guard,signal}) {
  const box = el("details",null,"object-tools");
  box.append(el("summary","Graph references"));
  const options = {guard,signal};
  let rendered = false;
  box.ontoggle = () => {
    if (!box.open || rendered || signal?.aborted) return;
    rendered = true;
    const info = notice();
    box.append(info);
    function show(post) {
      info.textContent = "Content IDs checked. This does not verify who wrote the post.";
      box.append(references(post,options,info));
    }
    // Replicas already carry the checked descriptors. Inspecting a saved
    // post, even with a restored connection, must stay entirely local.
    if (Array.isArray(item.edges) && Array.isArray(item.refs)) {
      show(item);
      return;
    }
    let loading = false;
    const load = button("Load references",async () => {
      if (loading) return;
      if (!connected(options)) { info.textContent = "Reconnect to load references."; return; }
      loading = load.disabled = true;
      info.textContent = "Checking graph objects…";
      try {
        const post = await pullObject(item.id,{guard:()=>connected(options),signal,images:false});
        if (!box.isConnected || !connected(options)) { info.textContent = "Load paused."; return; }
        load.remove();
        show(post);
      } catch {
        info.textContent = "Could not check these references. Try again when connected.";
      } finally { loading = load.disabled = false; }
    });
    box.append(load);
  };
  return box;
}
