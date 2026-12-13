import { discussionURL, graphId, normalizeCategory, normalizeTarget, quoteURL } from "./discussion.mjs";
import { hasOverride } from "./target.mjs";

function el(tag, text, attributes = {}) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  for (const [key,value] of Object.entries(attributes)) node.setAttribute(key,value);
  return node;
}

function field(label, opts) {
  return el("input",null,{"aria-label":label, placeholder:label, autocomplete:"off", ...opts});
}

function link(text, href) {
  return el("a",text,{href,target:"_blank",rel:"noopener noreferrer"});
}

function action(text, fn) {
  const control = el("button",text,{type:"button"});
  control.onclick = fn;
  return control;
}

function connected() {
  return navigator.onLine && !hasOverride(new URL(location.href).searchParams);
}

export function linkTools(app, forum) {
  const box = el("details",null,{class:"link-tools"});
  const form = el("form");
  const input = field("Link or graph ID",{required:"",maxlength:1024,spellcheck:"false"});
  const status = el("p",null,{role:"status"});
  const line = el("div",null,{class:"tools"});
  line.append(el("button","Open discussion",{type:"submit"}));
  if (/^[a-z0-9][a-z0-9_-]{0,79}$/.test(app || "")) {
    line.append(link("Discuss this app",discussionURL("id:app/"+app,forum)));
  }
  form.append(input, line, status);
  box.append(el("summary","Discuss a link or object"),
    el("p","Opening sends the whole address to Launchpad. Posting makes it public. Remove any private tokens first."), form);
  form.onsubmit = event => {
    event.preventDefault();
    if (!connected()) return;
    try {
      const href = discussionURL(input.value,forum);
      status.replaceChildren(link("Go to discussion ↗",href));
      window.open(href,"_blank","noopener,noreferrer");
    } catch (error) { status.textContent = error.message; }
  };
  return box;
}

export function filters(onApply) {
  const box = el("details",null,{class:"link-tools"});
  const heading = el("summary","Filter posts");
  const form = el("form",null,{class:"tools"});
  const category = field("Filter by category",{maxlength:32});
  const images = el("input",null,{type:"checkbox"});
  const label = el("label");
  label.append(images," With images");
  const error = el("p",null,{role:"status"});
  let applied = {};
  function apply() {
    try {
      const values = {};
      if (category.value.trim()) values.category = normalizeCategory(category.value.trim().toLowerCase());
      if (images.checked) values.images = "1";
      error.textContent = "";
      applied = values;
      heading.textContent = ["Filter posts",values.category && "#"+values.category,values.images && "Images"].filter(Boolean).join(" · ");
      onApply();
    } catch (e) { error.textContent = e.message; }
  }
  form.append(category,label,el("button","Apply",{type:"submit"}),action("Clear",()=>{
    form.reset();
    apply();
  }));
  form.onsubmit = event => { event.preventDefault(); apply(); };
  box.append(heading,form,error);
  return {box, get values() { return applied; }, clear() {
    applied = {};
    form.reset();
    heading.textContent = "Filter posts";
    error.textContent = "";
    box.open = false;
  }};
}

// Re-encode raster pixels, dropping filenames, camera metadata and location.
// The server independently checks format, dimensions and byte budget.
async function picture(file) {
  if (!["image/jpeg","image/png"].includes(file.type) || file.size > 8*1024*1024)
    throw new Error("Choose a PNG or JPEG up to 8 MiB.");
  const bitmap = await createImageBitmap(file);
  try {
    const canvas = document.createElement("canvas");
    let scale = Math.min(1,1600/Math.max(bitmap.width,bitmap.height));
    for (let pass=0;pass<6;pass++,scale*=0.72) {
      canvas.width = Math.max(1,Math.round(bitmap.width*scale));
      canvas.height = Math.max(1,Math.round(bitmap.height*scale));
      const context = canvas.getContext("2d");
      context.drawImage(bitmap,0,0,canvas.width,canvas.height);
      const encoded = canvas.toDataURL(file.type,0.84);
      if (encoded.startsWith("data:image/") && encoded.length < 699040) return encoded;
    }
    throw new Error("Choose a smaller picture.");
  } finally { bitmap.close(); }
}

export function attachments() {
  const box = el("details",null,{class:"link-tools"});
  const label = el("summary","Add category or image");
  const category = field("Post category",{maxlength:32,spellcheck:"false"});
  const file = field("Upload picture",{type:"file",accept:"image/jpeg,image/png"});
  const existing = field("Public image object ID",{maxlength:100,spellcheck:"false"});
  const note = el("p");
  let selected;
  function describe() {
    note.textContent = selected ? "Selected · "+selected.name : "";
    const parts = [!category.hidden && category.value && "#"+category.value, (selected || existing.value) && "Image attached"];
    label.textContent = parts.filter(Boolean).join(" · ") || (category.hidden ? "Add image" : "Add category or image");
  }
  file.onchange = () => {
    selected = file.files[0];
    if (selected) existing.value = "";
    describe();
  };
  existing.oninput = () => { file.value = ""; selected = null; describe(); };
  category.oninput = describe;
  box.append(label,category,el("p","Attach a PNG or JPEG, or reuse a public image ID. Describe it in your message."),file,note,existing,
    action("Remove image",()=>{ file.value = existing.value = ""; selected = null; describe(); }));
  return {
    box,
    snapshot() { return {file:selected, image:existing.value, category:category.value}; },
    restore(state,reply) {
      selected = state?.file;
      file.value = "";
      existing.value = state?.image ?? "";
      category.value = state?.category ?? "";
      category.hidden = !!reply;
      box.open = false;
      describe();
    },
    get dirty() { return !!(selected || existing.value || category.value); },
    async fields() {
      const data = {};
      if (!category.hidden && category.value.trim()) data.category = normalizeCategory(category.value.trim().toLowerCase());
      if (selected) data.imageData = await picture(selected);
      else if (existing.value.trim()) {
        if (!graphId.test(existing.value.trim())) throw new Error("Enter a complete public image object ID.");
        data.image = existing.value.trim();
      }
      return data;
    },
  };
}

function targetLink(target, text) {
  return link(text ?? target,discussionURL(target));
}

export function targetInfo(target,forum) {
  const box = el("section",null,{class:"linked-object"});
  const tabs = el("div",null,{class:"tools"});
  tabs.append(link(forum ? "Read as chat" : "Read as forum",discussionURL(target,!forum)));
  if (/^https?:/.test(target)) tabs.append(link("Open original ↗",normalizeTarget(target)));
  box.append(el("strong","Discussion about"),el("p",target,{dir:"auto"}),tabs);
  return box;
}

export function preview(source,conversationURL,contentURL) {
  const block = el("blockquote",null,{class:"source"});
  const pack = source.room === "connections";
  const href = pack ? contentURL({id:source.id,object:{kind:"pack"}}) : conversationURL(source.room,source.id,undefined,source.target);
  block.append(link("From #"+source.room+" · "+source.actor.slice(-10)+" ↗",href));
  if (source.text) block.append(el("div",Array.from(source.text).slice(0,360).join(""),{dir:"auto"}));
  else block.append(el("div",source.object?.label || "Open original for full content"));
  if (source.target) block.append(targetLink(source.target,"On "+source.target));
  return block;
}

export function enrich(row,item,conversationURL,contentURL) {
  if (item.category) row.append(el("span","#"+item.category,{class:"tag"}));
  if (item.target) row.append(targetLink(item.target,"On "+item.target));
  if (item.quoted) row.append(preview(item.quoted,conversationURL,contentURL));
  if (item.image && graphId.test(item.image) && connected()) {
    const figure = el("figure");
    const image = el("img",null,{loading:"lazy",decoding:"async",alt:"Image attached to this post",
      src:"/try/graph/api?image="+encodeURIComponent(item.image),referrerpolicy:"no-referrer"});
    image.onerror = () => image.replaceWith(el("p","Image unavailable."));
    const caption = el("figcaption",null,{class:"tools"});
    caption.append(targetLink(item.image,"Discuss picture"),el("code",item.image));
    figure.append(image,caption);
    row.append(figure);
  }
}

export function addLinks(actions,id) {
  actions.append(targetLink(id,"Comments"),link("Quote in forum",quoteURL(id)));
}
