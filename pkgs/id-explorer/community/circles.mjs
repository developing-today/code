// This panel has its own account-bound composer. No public-room drafts,
// browsing history, guest app state or graph posts enter its request body.
import { readJson, retryAfter, watchReads } from "./refresh.mjs";
import { hasOverride } from "./target.mjs";

function el(tag, text, attributes = {}) {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  for (const [name,value] of Object.entries(attributes)) node.setAttribute(name,value);
  return node;
}

function button(text, action) {
  const control = el("button", text, {type:"button"});
  control.onclick = action;
  return control;
}

function field(label, max, required = false) {
  const input = el("input", null, {placeholder:label,"aria-label":label,maxlength:max,autocomplete:"off"});
  input.required = required;
  return input;
}

function form(label, action, ...nodes) {
  const result = el("form", null, {autocomplete:"off"});
  result.append(...nodes,el("button",label,{type:"submit"}));
  result.onsubmit = event => {
    event.preventDefault();
    event.stopPropagation();
    action();
  };
  return result;
}

const short = id => id.slice(0,8)+"…"+id.slice(-8);

const maxPNG = 192 * 1024;

// Re-encode the pixels locally. No file name, camera metadata or raw upload
// enters a message. Keep the processed bytes for an identical nonce retry.
async function prepareImage(file) {
  if (!["image/png","image/jpeg"].includes(file.type) || file.size > 8 * 1024 * 1024)
    throw new Error("Choose a PNG or JPEG up to 8 MiB.");
  const bitmap = await createImageBitmap(file);
  try {
    const canvas = el("canvas");
    const context = canvas.getContext("2d");
    let scale = Math.min(1, 1280 / Math.max(bitmap.width,bitmap.height));
    for (let pass = 0; pass < 8; pass++, scale *= .75) {
      canvas.width = Math.max(1,Math.round(bitmap.width * scale));
      canvas.height = Math.max(1,Math.round(bitmap.height * scale));
      context.drawImage(bitmap,0,0,canvas.width,canvas.height);
      const data = canvas.toDataURL("image/png").split(",")[1];
      if (data && data.length <= maxPNG * 4 / 3) return {data,canvas};
    }
    throw new Error("Choose a smaller picture.");
  } finally { bitmap.close(); }
}

// Canvas avoids putting a member's bytes into a URL or the HTTP image
// cache. The server validates the PNG and checks membership on every read.
async function renderImage(image, signal) {
  if (image.mime !== "image/png" || image.data.length > maxPNG * 4 / 3)
    throw new Error("Group image unavailable.");
  const bytes = Uint8Array.from(atob(image.data), c => c.charCodeAt(0));
  const bitmap = await createImageBitmap(new Blob([bytes], {type:"image/png"}));
  try {
    signal.throwIfAborted();
    if (bitmap.width !== image.width || bitmap.height !== image.height)
      throw new Error("Unexpected image dimensions.");
    const canvas = el("canvas",null,{role:"img","aria-label":image.alt || "Group image",
      width:bitmap.width,height:bitmap.height});
    canvas.getContext("2d").drawImage(bitmap,0,0);
    return canvas;
  } finally { bitmap.close(); }
}

export function groupPanel(peopleEnabled = () => false, people) {
  const panel = el("details", null, {class:"circles"});
  const status = el("p", "", {role:"status"});
  const body = el("fieldset",null,{"aria-label":"Group conversations"});
  const login = el("a","Sign in at Launchpad",{
    href:"/try/store/?signin=1",target:"_blank",rel:"noopener noreferrer",
  });
  login.hidden = true;
  panel.append(el("summary","Groups · members only"),
    el("link",null,{rel:"stylesheet",href:"/try/community/circles.css"}),
    el("p","Current members can read the entire history, including messages sent before they joined. Launchpad stores messages without end-to-end encryption."),
    status,login,body);
  for (const type of ["input","change","keypress","keyup","paste","copy"]) {
    panel.addEventListener(type, event => event.stopPropagation());
  }

  let viewer, controller, poll, page, view = {};
  // Only pass the actor and current viewer. Circle IDs, private messages
  // and group membership are never part of a public profile.
  const byline = id => viewer && /^u-[0-9a-f]{64}$/.test(id) && peopleEnabled()
    ? people.personBadge(id,viewer) : el("bdi",short(id),{title:id});
  const drafts = new Map();
  function reset() {
    controller?.abort();
    controller = poll = viewer = page = undefined;
    view = {};
    drafts.clear();
    body.replaceChildren();
    body.disabled = body.hidden = false;
    status.textContent = "";
    login.hidden = true;
  }

  async function request(signal, command) {
    const url = new URL(location.href);
    if (!["http:","https:"].includes(url.protocol) || hasOverride(url.searchParams) || !navigator.onLine) {
      throw new Error("Groups are disconnected.");
    }
    const response = await fetch("/try/community/circles",{
      signal, credentials:"same-origin",mode:"same-origin",referrerPolicy:"no-referrer",
      cache:"no-store",redirect:"error",
      ...(command && {method:"POST",headers:{"Content-Type":"application/json"},
        body:JSON.stringify({...command,viewer})}),
    });
    const data = await readJson(response);
    signal.throwIfAborted();
    if (!response.ok) throw Object.assign(new Error(data.error || "Group unavailable."),{status:response.status,retryAfterMs:retryAfter(response)});
    if (!command && !data.viewer) throw Object.assign(new Error("Sign in to see groups."),{status:401});
    if (viewer && Object.hasOwn(data,"viewer") && data.viewer !== viewer) {
      throw Object.assign(new Error("Your account changed. Reopen groups."),{status:401});
    }
    return data;
  }

  // One request sequence at a time. Closing or losing access discards
  // everything, including retry nonces and drafts for inactive threads.
  let readError;
  async function run(label, task, background = false) {
    // Explicit actions supersede a pending refresh immediately.
    if (!background) updates.defer();
    if (!background && controller && controller === poll) {
      poll.abort();
      controller = poll = undefined;
    }
    if (controller || !panel.open || document.hidden) return;
    controller = new AbortController();
    const {signal} = controller;
    if (background) {
      poll = controller;
      const current = poll;
      background.addEventListener("abort",()=>current.abort(),{once:true,signal});
    }
    else {
      body.disabled = true;
      status.textContent = label;
    }
    let saved;
    try {
      const result = await task(signal, notice => { saved = notice; });
      if (signal.aborted) return;
      if (!background) status.textContent = result || "";
      else if (readError && status.textContent === readError) status.textContent = "";
      readError = undefined;
    } catch (error) {
      if (signal.aborted) return;
      if (saved || [401,403,404,409].includes(error.status) || body.hidden) reset();
      status.textContent = (saved ? saved+" " : "") + error.message;
      login.hidden = error.status !== 401;
      if (!body.childElementCount) body.append(button("Reload groups",()=>load()));
      if (background) { readError = status.textContent; throw error; }
    } finally {
      if (controller?.signal === signal) {
        controller = poll = undefined;
        body.disabled = body.hidden = false;
      }
    }
  }

  function load(next = {}, command, notice = "", background = false) {
    return run(command ? "Saving…" : "Loading groups…", async (signal, saved) => {
      if (command) {
        const result = await request(signal, command);
        saved(notice || "Saved.");
        if (command.op === "create") next = {circle:result.id};
        if (command.op === "post") drafts.delete(draftKey());
        if (command.op === "remove" && command.member === viewer) drafts.clear();
      }
      const data = await request(signal, next.circle ? {op:"read",...next} : null);
      if (background && peopleEnabled()) people.refreshPeople();
      if (background && (!idle() ||
          (page.items[0]?.id === data.items[0]?.id && page.members.join() === data.members.join()))) return;
      viewer = data.viewer;
      view = next;
      page = data;
      body.replaceChildren();
      if (next.circle) conversation();
      else directory();
      return notice;
    },background);
  }

  function directory() {
    const account = el("details");
    account.append(el("summary","My Launchpad ID"),byline(viewer),el("code",viewer),
      button("Copy ID", async () => {
        const id = viewer;
        try { await navigator.clipboard.writeText(id); }
        catch {
          if (viewer === id) status.textContent = "Select and copy the ID above.";
          return;
        }
        if (viewer === id) status.textContent = "Launchpad ID copied.";
      }));
    body.append(account);
    const groups = el("nav",null,{"aria-label":"My groups"});
    for (const group of page.circles) {
      groups.append(button(group.name+(group.owner===viewer ? " · Owner" : "")+" · "+group.id.slice(-6),
        ()=>load({circle:group.id})));
    }
    if (!page.circles.length) groups.append(el("p","Create a group or share your ID with a group owner."));
    const name = field("Group name",80,true);
    body.append(groups,button("Refresh groups",()=>load()),
      form("Create group",()=>load({}, {op:"create",name:name.value.trim()}, "Group created."),name));
  }

  function members() {
    const {circle,members} = page;
    const owner = circle.owner === viewer;
    const box = el("details");
    box.append(el("summary","Members ("+members.length+")"));
    if (peopleEnabled()) box.append(el("p","Tap a name to check the ID or set a private nickname."));
    if (owner) {
      const id = field("Member’s Launchpad ID",160,true);
      box.append(el("p","Ask them to sign in, open Groups and copy their Launchpad ID."),
        form("Add member",()=>load(view,{op:"add",circle:circle.id,member:id.value.trim()},"Member added."),id));
    }
    // Keep closed rosters out of profile lookups during message refreshes.
    const labels = new Map();
    box.ontoggle = () => {
      if (!box.open || !box.isConnected || !peopleEnabled()) return;
      for (const [id, identity] of labels) identity.prepend(byline(id));
      labels.clear();
    };
    for (const member of members) {
      const row = el("div",null,{class:"roster"});
      const identity = el("div",null,{class:"member-id"});
      identity.append(el("code",(member === viewer ? "You · " : "") + (member===circle.owner ? "Owner · " : "") + member));
      labels.set(member,identity);
      row.append(identity);
      if (member !== circle.owner && (owner || member === viewer)) {
        const leave = member === viewer;
        const action = button(leave ? "Leave group" : "Remove",()=>{
          const confirm = button(leave ? "Confirm leave" : "Confirm removal",()=>{
            load(leave ? {} : view,{op:"remove",circle:circle.id,member},leave ? "Left group." : "Member removed.");
          });
          const prompt = el("div",null,{class:"tools"});
          prompt.append(confirm,button("Cancel",()=>prompt.replaceWith(action)));
          action.replaceWith(prompt);
        });
        row.append(action);
      }
      box.append(row);
    }
    return box;
  }

  function draftKey() {
    return JSON.stringify([view.circle,view.thread,view.target,view.category]);
  }

  function composer() {
    const key = draftKey();
    const draft = drafts.get(key) || {};
    const message = el("textarea",null,{rows:2,required:"",maxlength:8192,autocomplete:"off",
      placeholder:view.thread ? "Write a group reply…" : "Message this group…","aria-label":"Group message"});
    message.value = draft.text || "";
    const target = field("Link or graph ID (optional)",1024);
    const category = field("Category (optional)",32);
    target.value = draft.target ?? view.target ?? "";
    category.value = draft.category ?? view.category ?? "";
    const context = el("details");
    context.append(el("summary","Link and category"),target,category);
    context.open = Boolean(target.value || category.value);
    context.hidden = Boolean(view.thread);
    const citation = el("blockquote",null,{class:"circle-source"});
    const attachment = el("details");
    const imageTitle = el("summary","Add group image");
    const file = el("input",null,{type:"file",accept:"image/png,image/jpeg","aria-label":"Group image file"});
    const alt = field("Describe the group image",160);
    alt.value = draft.alt || "";
    const selected = el("div");
    const clearImage = button("Remove image",()=>{
      draft.image = undefined;
      alt.value = "";
      saveDraft();
      update();
    });
    attachment.append(imageTitle, el("p","Choose a PNG or JPEG up to 8 MiB. Only the resized picture and its description are shared."),
      file,selected,alt,clearImage);
    function update() {
      citation.hidden = !draft.quote;
      citation.replaceChildren();
      if (draft.quote) citation.append(el("strong","Quoting")," ",byline(draft.quote.actor),
        el("p",draft.quote.text,{dir:"auto"}),button("Remove quote",()=>{ draft.quote = undefined; update(); }));
      selected.replaceChildren();
      clearImage.hidden = !draft.image;
      alt.hidden = !draft.image?.data;
      imageTitle.textContent = draft.image ? "Group image attached" : "Add group image";
      if (draft.image?.data) selected.append(draft.image.canvas);
      else if (draft.image) selected.append(el("p","Reusing "+(draft.image.alt || short(draft.image.id))));
      if (draft.image) attachment.open = true;
    }
    update();
    function saveDraft() {
      Object.assign(draft,{text:message.value,target:target.value,category:category.value,alt:alt.value});
      drafts.set(key,draft);
    }
    file.onchange = () => {
      const picture = file.files[0];
      file.value = "";
      if (!picture) return;
      draft.image = undefined;
      alt.value = "";
      saveDraft();
      update();
      run("Preparing picture…", async signal => {
        const image = await prepareImage(picture);
        signal.throwIfAborted();
        draft.image = image;
        update();
      });
    };
    const box = form(view.thread ? "Reply to group" : "Send to group",()=>{
      if (!message.value.trim()) {
        status.textContent = "Write a message before sending.";
        return;
      }
      const post = {op:"post",circle:view.circle,text:message.value};
      if (view.thread) post.replyTo = view.thread;
      else {
        if (target.value.trim()) post.target = target.value.trim();
        if (category.value.trim()) post.category = category.value.trim();
      }
      if (draft.quote) post.quote = draft.quote.id;
      if (draft.image?.data) {
        post.image = {data:draft.image.data};
        if (alt.value.trim()) post.image.alt = alt.value.trim();
      } else if (draft.image) post.image = draft.image.id;
      const signature = JSON.stringify(post);
      if (draft.signature !== signature) {
        draft.signature = signature;
        draft.nonce = crypto.randomUUID();
      }
      drafts.set(key,draft);
      const changed = (view.target && view.target !== post.target) || (view.category && view.category !== post.category);
      load(changed ? {circle:view.circle} : {...view,before:undefined},{...post,nonce:draft.nonce},"Sent to group.");
    },context,citation,message,attachment);
    box.oninput = saveDraft;
    return {
      box,
      quote(item) {
        draft.quote = {id:item.id,actor:item.actor,text:item.text};
        saveDraft();
        update();
        message.focus();
      },
      reuse(image) {
        draft.image = image;
        alt.value = "";
        saveDraft();
        update();
        message.focus();
      },
    };
  }

  function picture(image, writer, openObject) {
    const figure = el("figure");
    const caption = el("figcaption",null,{class:"tools"});
    const show = button("Show image",()=>run("Loading picture…",async signal=>{
      const result = await request(signal,{op:"media",circle:view.circle,id:image.id});
      if (result.id !== image.id) throw new Error("Unexpected group image.");
      const preview = await renderImage(result,signal);
      signal.throwIfAborted();
      figure.prepend(preview);
      show.hidden = true;
    }));
    caption.append(show,button("Reuse image",()=>writer.reuse(image)));
    if (openObject) caption.append(button("Image references",()=>openObject(image.id)));
    if (image.alt) figure.append(el("p",image.alt,{dir:"auto"}));
    figure.append(caption);
    return figure;
  }

  // Traverse only authorized edges in this circle. Each hop replaces the
  // previous page and never opens another URL or consults the public graph.
  function explorer(writer) {
    const box = el("section",null,{class:"circle-object",tabindex:"-1","aria-label":"Group references"});
    box.hidden = true;
    function open(id,before) {
      run("Loading references…",async signal=>{
        const circle = view.circle;
        const {object,edges,next} = await request(signal,{op:"object",circle,id,before});
        if (object.id !== id) throw new Error("Unexpected group object.");
        const post = object.kind === "post";
        box.replaceChildren(el("strong",post ? "Message" : "Image")," ",byline(object.actor),
          el("code",object.id));
        if (post) {
          if (object.target) box.append(el("p",object.target,{dir:"auto"}));
          if (object.category) box.append(el("strong","#"+object.category));
          box.append(el("p",object.text,{dir:"auto"}),button("Quote in group",()=>writer.quote(object)),
            button("Open thread",()=>load({circle,thread:id})));
        } else box.append(picture(object,writer));
        const links = el("div",null,{class:"tools"});
        for (const {from,to,relation} of edges) {
          const outgoing = from === id;
          const other = outgoing ? to : from;
          const names = {reply:["Reply to","Reply from"],quote:["Quotes","Quoted by"],image:["Image","Attached to"]};
          const label = names[relation][outgoing ? 0 : 1] + " · " + short(other);
          links.append(button(label,()=>open(other)));
        }
        if (!links.childElementCount) links.append(el("p","No references yet."));
        if (next != null) links.append(button("Older references",()=>open(id,next)));
        box.append(links,button("Close references",()=>{box.hidden = true; box.replaceChildren();}));
        box.hidden = false;
        box.scrollIntoView({block:"nearest"});
      });
    }
    return {box,open};
  }

  function row(item, parent, writer, openObject) {
    const message = el("li");
    const stamp = el("div",null,{class:"stamp"});
    const {circle} = view;
    if (item.actor === viewer) stamp.append(el("strong","You",{title:item.actor}));
    stamp.append(byline(item.actor),
      el("time",new Date(item.created).toLocaleString()),el("small",item.id.slice(-8)));
    if (item.replyTo) stamp.append(button("↳ "+item.replyTo.slice(-8),()=>load({circle,thread:item.replyTo})));
    message.append(stamp);
    if (item.quote) message.append(button("View quote",()=>openObject(item.quote)));
    message.append(el("p",item.text,{dir:"auto"}));
    if (item.image) message.append(picture(item.image,writer,openObject));
    const actions = el("div",null,{class:"tools"});
    if (item.category) actions.append(button("#"+item.category,()=>load({circle,category:item.category})));
    // Filter in this group only. Links are never navigated, prefetched
    // or mirrored into the public discussion panel.
    if (item.target) actions.append(button("Discuss · "+item.target,()=>load({circle,target:item.target})));
    if (!parent) actions.append(button("Reply & view thread",()=>load({circle,thread:item.id})));
    actions.append(button("Quote in group",()=>writer.quote(item)),
      button("Message references",()=>openObject(item.id)));
    message.append(actions);
    return message;
  }

  function conversation() {
    const {circle,thread,category,target} = view;
    const tools = el("div",null,{class:"tools"});
    tools.append(button("My groups",()=>load()),button("Refresh chat",()=>load({...view,before:undefined})));
    if (thread || category || target) tools.append(button("All messages",()=>load({circle})));
    body.append(tools,el("h3",page.circle.name+" · "+circle.slice(-6)),members());
    const writer = composer();
    const graph = explorer(writer);
    if (thread) {
      const parent = el("ol",null,{"aria-label":"Replying to"});
      parent.append(row(page.parent,true,writer,graph.open));
      body.append(parent);
    } else {
      const filters = el("details");
      filters.open = Boolean(target || category);
      const link = field("Filter by link or graph ID",1024);
      const tag = field("Filter by category",32);
      link.value = target || "";
      tag.value = category || "";
      filters.append(el("summary","Filter messages"),form("Apply filters",()=>load({
        circle,target:link.value.trim() || undefined,category:tag.value.trim() || undefined,
      }),link,tag));
      body.append(filters);
    }
    const list = el("ol",null,{"aria-label":"Newest group messages first"});
    for (const item of page.items) list.append(row(item,false,writer,graph.open));
    body.append(graph.box,writer.box,list);
    if (!page.items.length) body.append(el("p",thread ? "No replies yet." : "No matching messages yet."));
    if (page.next != null) body.append(button("Older messages",()=>load({...view,before:page.next})));
  }

  panel.ontoggle = () => {
    if (panel.open) load();
    else { updates.defer(); reset(); }
  };
  // Returning from another account or a revoked session requires a
  // fresh authorization check before revealing the conversation again.
  function conceal() {
    body.hidden = true;
    status.textContent = "";
    controller?.abort();
    controller = poll = undefined;
  }
  document.addEventListener("visibilitychange",()=>{
    if (!panel.open) return;
    if (document.hidden) conceal();
    else load(view);
  });
  // Only follow the newest messages in an active, idle conversation.
  // Check twice so typing or scrolling during the request wins.
  function idle() {
    return panel.open && view.circle && !view.before && !document.hidden && navigator.onLine &&
      !hasOverride(new URL(location.href).searchParams) && !body.getRootNode().activeElement &&
      !body.querySelector("details[open], .circle-object:not([hidden]), figure canvas") && !body.querySelector("textarea")?.value &&
      ![...body.querySelectorAll("ol")].some(list=>list.scrollTop) && !window.getSelection()?.toString();
  }
  const updates = watchReads({
    interval:30000,
    enabled:()=>!controller && idle(),
    read:signal=>load(view,null,"",signal),
  });
  window.addEventListener("pagehide",()=>{ panel.open = false; reset(); });
  return panel;
}
