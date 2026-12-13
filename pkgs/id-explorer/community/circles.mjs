// This panel has its own account-bound composer. No public-room drafts,
// browsing history, guest app state or graph posts enter its request body.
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

export function groupPanel() {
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
    const data = await response.json();
    signal.throwIfAborted();
    if (!response.ok) throw Object.assign(new Error(data.error || "Group unavailable."),{status:response.status});
    if (!command && !data.viewer) throw Object.assign(new Error("Sign in to see groups."),{status:401});
    if (viewer && Object.hasOwn(data,"viewer") && data.viewer !== viewer) {
      throw Object.assign(new Error("Your account changed. Reopen groups."),{status:401});
    }
    return data;
  }

  // One request sequence at a time. Closing or losing access discards
  // everything, including retry nonces and drafts for inactive threads.
  async function load(next = {}, command, notice = "", background = false) {
    // Explicit actions supersede a pending refresh immediately.
    if (!background && controller && controller === poll) {
      poll.abort();
      controller = poll = undefined;
    }
    if (controller || !panel.open || document.hidden) return;
    controller = new AbortController();
    const {signal} = controller;
    if (background) poll = controller;
    else {
      body.disabled = true;
      status.textContent = command ? "Saving…" : "Loading groups…";
    }
    let saved = false;
    try {
      if (command) {
        const result = await request(signal, command);
        saved = true;
        if (command.op === "create") next = {circle:result.id};
        if (command.op === "post") drafts.delete(draftKey());
        if (command.op === "remove" && command.member === viewer) drafts.clear();
      }
      const data = await request(signal, next.circle ? {op:"read",...next} : null);
      if (background && (!idle() ||
          (page.items[0]?.id === data.items[0]?.id && page.members.join() === data.members.join()))) return;
      viewer = data.viewer;
      view = next;
      page = data;
      body.replaceChildren();
      if (next.circle) conversation();
      else directory();
      status.textContent = notice;
    } catch (error) {
      if (signal.aborted) return;
      if (saved || [401,403,404,409].includes(error.status) || body.hidden) reset();
      status.textContent = (saved ? notice+" " : "") + error.message;
      login.hidden = error.status !== 401;
      if (!body.childElementCount) body.append(button("Reload groups",()=>load()));
    } finally {
      if (controller?.signal === signal) {
        controller = poll = undefined;
        body.disabled = body.hidden = false;
      }
    }
  }

  function directory() {
    const account = el("details");
    account.append(el("summary","My Launchpad ID"),el("code",viewer),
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
    if (owner) {
      const id = field("Member’s Launchpad ID",160,true);
      box.append(el("p","Ask them to sign in, open Groups and copy their Launchpad ID."),
        form("Add member",()=>load(view,{op:"add",circle:circle.id,member:id.value.trim()},"Member added."),id));
    }
    for (const member of members) {
      const row = el("div",null,{class:"roster"});
      row.append(el("code",(member === viewer ? "You · " : "") + (member===circle.owner ? "Owner · " : "") + member));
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
      const signature = JSON.stringify(post);
      if (draft.signature !== signature) {
        draft.signature = signature;
        draft.nonce = crypto.randomUUID();
      }
      drafts.set(key,draft);
      const changed = (view.target && view.target !== post.target) || (view.category && view.category !== post.category);
      load(changed ? {circle:view.circle} : {...view,before:undefined},{...post,nonce:draft.nonce},"Sent to group.");
    },context,message);
    box.oninput = () => {
      Object.assign(draft,{text:message.value,target:target.value,category:category.value});
      drafts.set(key,draft);
    };
    return box;
  }

  function row(item, parent) {
    const message = el("li");
    const stamp = el("div",null,{class:"stamp"});
    const {circle} = view;
    stamp.append(el("strong",item.actor === viewer ? "You" : short(item.actor),{title:item.actor}),
      el("time",new Date(item.created).toLocaleString()),el("small",item.id.slice(-8)));
    if (item.replyTo) stamp.append(button("↳ "+item.replyTo.slice(-8),()=>load({circle,thread:item.replyTo})));
    message.append(stamp,el("p",item.text,{dir:"auto"}));
    const actions = el("div",null,{class:"tools"});
    if (item.category) actions.append(button("#"+item.category,()=>load({circle,category:item.category})));
    // Filter in this group only. Links are never navigated, prefetched
    // or mirrored into the public discussion panel.
    if (item.target) actions.append(button("Discuss · "+item.target,()=>load({circle,target:item.target})));
    if (!parent) actions.append(button("Reply & view thread",()=>load({circle,thread:item.id})));
    message.append(actions);
    return message;
  }

  function conversation() {
    const {circle,thread,category,target} = view;
    const tools = el("div",null,{class:"tools"});
    tools.append(button("My groups",()=>load()),button("Refresh chat",()=>load({...view,before:undefined})));
    if (thread || category || target) tools.append(button("All messages",()=>load({circle})));
    body.append(tools,el("h3",page.circle.name+" · "+circle.slice(-6)),members());
    if (thread) {
      const parent = el("ol",null,{"aria-label":"Replying to"});
      parent.append(row(page.parent,true));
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
    for (const item of page.items) list.append(row(item,false));
    body.append(composer(),list);
    if (!page.items.length) body.append(el("p",thread ? "No replies yet." : "No matching messages yet."));
    if (page.next != null) body.append(button("Older messages",()=>load({...view,before:page.next})));
  }

  panel.ontoggle = () => {
    if (panel.open) load();
    else reset();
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
      !body.querySelector("details[open]") && !body.querySelector("textarea")?.value &&
      ![...body.querySelectorAll("ol")].some(list=>list.scrollTop) && !window.getSelection()?.toString();
  }
  window.setInterval(()=>{
    if (!controller && idle()) load(view, null, "", true);
  }, 30000);
  window.addEventListener("pagehide",()=>{ panel.open = false; reset(); });
  return panel;
}
