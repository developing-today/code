import { discussionURL, graphId, normalizeCategory, normalizeTarget, quoteURL } from "./discussion.mjs";
import { openPicture } from "./picture.mjs";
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

function isCrossOrigin(href) {
  try { return new URL(href, location.href).origin !== location.origin; }
  catch { return false; }
}

function link(text, href) {
  const attrs = isCrossOrigin(href) ? { href, target: "_blank", rel: "noopener noreferrer" } : { href };
  return el("a", text, attrs);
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
// Only a PNG or JPEG is sent. The Worker validates the bytes separately.
const formats = ["image/jpeg","image/png","image/webp"];
async function picture(file) {
  if (!formats.includes(file.type) || file.size > 8*1024*1024)
    throw new Error("Choose a PNG, JPEG or WebP up to 8 MiB.");
  let bitmap;
  try { bitmap = await createImageBitmap(file); }
  catch { throw new Error("This picture could not be opened. Choose a different file."); }
  try {
    const canvas = document.createElement("canvas");
    const type = file.type === "image/jpeg" ? file.type : "image/png";
    let scale = Math.min(1,1600/Math.max(bitmap.width,bitmap.height));
    for (let pass=0;pass<6;pass++,scale*=0.72) {
      canvas.width = Math.max(1,Math.round(bitmap.width*scale));
      canvas.height = Math.max(1,Math.round(bitmap.height*scale));
      canvas.getContext("2d").drawImage(bitmap,0,0,canvas.width,canvas.height);
      const data = canvas.toDataURL(type,0.84);
      if (!data.startsWith("data:"+type+";base64,") || data.length >= 699040) continue;
      // Show local pixels without a blob URL or a trip through the server.
      const thumb = el("canvas",null,{role:"img","aria-label":"Attachment preview"});
      const size = Math.min(1,128/Math.max(canvas.width,canvas.height));
      thumb.width = Math.max(1,Math.round(canvas.width*size));
      thumb.height = Math.max(1,Math.round(canvas.height*size));
      thumb.getContext("2d").drawImage(canvas,0,0,thumb.width,thumb.height);
      return {data,thumb};
    }
    throw new Error("Choose a smaller picture.");
  } finally { bitmap.close(); }
}

export function attachments(viewerOptions) {
  const box = el("details",null,{class:"link-tools"});
  const label = el("summary","Add category or image");
  const category = field("Post category",{maxlength:32,spellcheck:"false"});
  const file = field("Upload picture",{type:"file",accept:formats.join(",")});
  const existing = field("Public image object ID",{maxlength:100,spellcheck:"false"});
  const note = el("p",null,{role:"status"});
  const preview = el("div",null,{class:"picture-preview"});
  let selected, prepared, message;
  const hasImage = ()=>!!(selected || existing.value.trim());
  function describe() {
    if (message) message.required = !hasImage();
    const parts = [!category.hidden && category.value && "#"+category.value, hasImage() && "Image attached"];
    label.textContent = parts.filter(Boolean).join(" · ") || (category.hidden ? "Add image" : "Add category or image");
  }
  function choose(next) {
    selected = next;
    preview.replaceChildren();
    note.textContent = selected ? "Preparing preview…" : "";
    // Decode once. A previous file must not repaint a different reply or
    // reappear after Remove, an account change or a successful delivery.
    prepared = selected ? picture(selected).catch(error=>({error})) : null;
    const task = prepared;
    task?.then(({thumb,error})=>{
      if (prepared !== task) return;
      note.textContent = error ? error.message : "Selected · "+selected.name;
      if (thumb) {
        const edit=action("",async()=>{
          const source=selected;
          const options=viewerOptions(true);
          if (!source || !options.attach) return;
          try {
            const bitmap=await createImageBitmap(source);
            if (source!==selected || options.signal.aborted || !edit.isConnected) return bitmap.close();
            openPicture(edit.getRootNode(),bitmap,options);
          } catch { note.textContent="Unable to edit this image."; }
        });
        edit.setAttribute("aria-label","Edit picture");
        edit.append(thumb,"Edit");
        preview.append(edit);
      }
    });
    describe();
  }
  file.onchange = () => {
    if (file.files[0]) existing.value = "";
    choose(file.files[0]);
  };
  existing.oninput = () => { file.value = ""; choose(null); };
  category.oninput = describe;
  box.append(label,category,el("p","Attach or paste a PNG, JPEG or WebP up to 8 MiB, or reuse a public image ID."),file,preview,note,existing,
    action("Remove image",()=>{ file.value = existing.value = ""; choose(null); }));
  return {
    box,
    bind(input) {
      message = input;
      describe();
      input.addEventListener("paste",event=>{
        if (file.disabled || event.defaultPrevented) return;
        const image = Array.from(event.clipboardData?.files ?? []).find(f=>formats.includes(f.type));
        if (!image) return;
        event.preventDefault();
        const files = new DataTransfer();
        files.items.add(image);
        file.files = files.files;
        box.open = true;
        file.dispatchEvent(new Event("change",{bubbles:true}));
      });
    },
    attach({file:next,image}) {
      file.value="";
      existing.value=image;
      box.open=true;
      choose(next);
      if (image) {
        const img=el("img",null,{alt:"Attached public picture",referrerpolicy:"no-referrer"});
        img.src="/try/graph/api?image="+encodeURIComponent(image);
        preview.append(img);
      }
    },
    get hasImage() { return hasImage(); },
    snapshot() { return {file:selected, image:existing.value, category:category.value}; },
    restore(state,reply) {
      file.value = "";
      existing.value = state?.image ?? "";
      category.value = state?.category ?? "";
      category.hidden = !!reply;
      box.open = false;
      choose(state?.file);
    },
    get dirty() { return !!(selected || existing.value || category.value); },
    async fields() {
      const data = {};
      if (!category.hidden && category.value.trim()) data.category = normalizeCategory(category.value.trim().toLowerCase());
      if (prepared) {
        const task = prepared;
        const result = await task;
        if (prepared !== task) throw new Error("The attachment changed. Check your message before sending.");
        if (result.error) throw result.error;
        data.imageData = result.data;
      } else if (existing.value.trim()) {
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

export function preview(source,conversationURL,contentURL,byline) {
  const block = el("blockquote",null,{class:"source"});
  const pack = source.room === "connections";
  const href = pack ? contentURL({id:source.id,object:{kind:"pack"}}) : conversationURL(source.room,source.id,undefined,source.target);
  block.append(link("From #"+source.room+" ↗",href),
    byline?.(source.actor) ?? el("bdi","Member"));
  if (source.text) block.append(el("div",Array.from(source.text).slice(0,360).join(""),{dir:"auto"}));
  else block.append(el("div",source.object?.label || "Open original for full content"));
  if (source.target) block.append(targetLink(source.target,"On "+source.target));
  return block;
}

export function enrich(row,item,conversationURL,contentURL,viewerOptions,byline) {
  if (item.category) row.append(el("span","#"+item.category,{class:"tag"}));
  if (item.target) row.append(targetLink(item.target,"On "+item.target));
  if (item.quoted) row.append(preview(item.quoted,conversationURL,contentURL,byline));
  if (typeof item.image === "string" && graphId.test(item.image) && connected()) {
    const figure = el("figure");
    const href = "/try/graph/api?image="+encodeURIComponent(item.image);
    const open = link("",href);
    open.setAttribute("aria-label","Open full picture");
    const retry = action("Retry picture",()=>{
      if (!connected()) return;
      retry.replaceWith(open);
      show();
    });
    function show() {
      const image = el("img",null,{loading:"lazy",decoding:"async",alt:"Image attached to this post",referrerpolicy:"no-referrer"});
      image.onerror = ()=>open.replaceWith(retry);
      open.onclick=event=>{
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey ||
            !image.naturalWidth || !viewerOptions) return;
        event.preventDefault();
        openPicture(open.getRootNode(),image,{...viewerOptions(false),href,id:item.image});
      };
      open.replaceChildren(image);
      image.src = href;
    }
    const caption = el("figcaption",null,{class:"tools"});
    caption.append(targetLink(item.image,"Discuss picture"),el("code",item.image));
    figure.append(open,caption);
    row.append(figure);
    show();
  }
}

export function addLinks(actions,id) {
  actions.append(targetLink(id,"Comments"),link("Quote in forum",quoteURL(id)));
}
