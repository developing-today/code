// Characters, glyphs and colors stay local to this browser or WebView.
// Sneak, Arch and Mech follow the original ID themes in pkgs/id/web/src/input.css.
export const appearanceKey = "id.launchpad.appearance.v1";
const colors = ["bg","panel","raised","border","text","muted","accent","link","warm","danger","on-accent"];

// Key, label, body face, title face and a space-separated palette in the order above.
export const themes = [
  ["app","App default","system","system","0b111c 151e2c 1b293c 40536a edf4ff b6c5d9 80f1c6 91cfff ffd58a ffa694 09271e"],
  ["auto","Follow device","system","system","0b111c 151e2c 1b293c 40536a edf4ff b6c5d9 80f1c6 91cfff ffd58a ffa694 09271e"],
  ["midnight","Midnight","system","system","0b111c 151e2c 1b293c 40536a edf4ff b6c5d9 80f1c6 91cfff ffd58a ffa694 09271e"],
  ["oled","ID original","terminal","terminal","000000 080b10 101921 295273 d6ecff 99b7cf 51ffab 59b8ff ffc05c ff9481 001e13"],
  ["sneak","Sneak · Blue","terminal","terminal","000000 080a0d 121820 285676 d6ecff 97bfde 53b5ff 82ceff ffb963 ff9481 00162b"],
  ["arch","Arch · Green","terminal","terminal","000000 060c08 101b13 245638 dbffe3 98c4a3 55f78b 87ffbf ffbe64 ff9589 031c0e"],
  ["mech","Mech · Amber","terminal","terminal","000000 0d0903 21180d 734622 ffe5c2 d9b58f ffad44 ffd186 ffdf64 ff9684 270e01"],
  ["plum","Violet hour","humanist","rounded","161023 241a36 302448 655088 f7edff c9bade dbb4ff 92daff ffcc89 ffa5ba 270d3a"],
  ["tide","Deep sea","sans","humanist","031c23 092e36 113943 396975 e0f9f7 aacfd1 6deddb 95dcff ffdb8b ffa99c 032527"],
  ["ember","Ember","system","book","241515 341f1d 442924 784e41 fff2db e1bfae ffad82 ffc888 f8db7e ffaaac 381606"],
  ["rose","Rose quartz","rounded","rounded","25101d 371d2b 48253a 85516b fff1f7 ebc1d5 ffa7ce d4c0ff ffd9a0 ffb698 3d0925"],
  ["paper","Book paper","serif","book","f6f0df fffbec efe6cf b9a98d 342816 604f39 774510 733626 813513 9c2029 fffbed"],
  ["meadow","Meadow","humanist","book","edf5eb fbfff8 dfedde 9eb79e 11342d 405e50 005939 135344 733b07 982621 ffffff"],
  ["sky","Daylight","system","system","f1f6ff ffffff e1ebfb a4b7d0 112641 425674 164d9a 134b9c 813500 9c2338 ffffff"],
  ["ink","Ink","sans","sans","ffffff ffffff ececec 414141 000000 333333 000000 002f93 723100 8c051c ffffff"],
  ["contrast","High contrast","system","system","000000 000000 101010 e4e4e4 ffffff d8d8d8 ffff54 7ee9ff ffd765 ff9e96 000000"]
].map(([id,label,body,title,hex])=>({
  id, label, body, title,
  light:["paper","meadow","sky","ink"].includes(id),
  terminal:["oled","sneak","arch","mech"].includes(id),
  colors:Object.fromEntries(hex.split(" ").map((v,i)=>[colors[i],"#"+v])),
}));


// Local font stacks keep previews and the installed player usable offline.
export const fonts = {
  theme: ["Theme default"],
  system: ["System default", "system-ui, sans-serif"],
  sans: ["Sans serif", 'Arial, "Helvetica Neue", sans-serif'],
  serif: ["Serif", 'Georgia, "Noto Serif", serif'],
  mono: ["Monospace", 'ui-monospace, "SFMono-Regular", Consolas, monospace'],
  rounded: ["Rounded", 'ui-rounded, "Arial Rounded MT Bold", "Trebuchet MS", system-ui, sans-serif'],
  humanist: ["Humanist", '"Gill Sans", Candara, "Trebuchet MS", "Droid Sans", sans-serif'],
  book: ["Book", '"Palatino Linotype", Palatino, Charter, "Book Antiqua", serif'],
  terminal: ["Terminal", '"Cascadia Mono", "Roboto Mono", "Courier New", monospace'],
  condensed: ["Condensed", '"Roboto Condensed", "Arial Narrow", sans-serif-condensed, sans-serif'],
};

export const defaults = Object.freeze({
  theme:"app", body:"theme", title:"theme", code:"theme", size:16, titleScale:100, codeScale:100,
});

const typeControls = [
  ["body", "Body", "size", 14, 24, "px"],
  ["title", "Headings", "titleScale", 80, 150, "%"],
  ["code", "Code", "codeScale", 80, 160, "%"],
];

export function normalizeAppearance(value) {
  const prefs = {...defaults};
  if (!value || typeof value !== "object") return prefs;
  if (themes.some(t=>t.id===value.theme)) prefs.theme = value.theme;
  for (const [role,,key,min,max] of typeControls) {
    const font = value[role], amount = value[key];
    if (typeof font==="string" && Object.hasOwn(fonts, font)) prefs[role] = font;
    if (Number.isFinite(amount)) prefs[key] = Math.min(max,Math.max(min,Math.round(amount)));
  }
  return prefs;
}

export function palette(id, dark) {
  if (id==="auto") id = dark ? "midnight" : "sky";
  return themes.find(t=>t.id===id) || themes[0];
}

let fallback = defaults;
let transient;
let dialog;
let deviceScheme;

function readAppearance() {
  if (transient) return transient;
  try {
    const saved = localStorage.getItem(appearanceKey);
    if (saved !== null) return normalizeAppearance(JSON.parse(saved));
    const original = localStorage.getItem("id-theme");
    if (["sneak","arch","mech"].includes(original)) return {...defaults,theme:original};
  } catch { /* Storage can be blocked or damaged. */ }
  return fallback;
}

function paint(prefs) {
  const root = document.documentElement;
  const theme = palette(prefs.theme, deviceScheme.matches);
  const custom = theme.id !== "app";
  function variable(key, value) {
    if (value == null) root.style.removeProperty("--id-"+key);
    else root.style.setProperty("--id-"+key,String(value));
  }
  const scheme = theme.light ? "light" : "dark";
  if (custom) {
    root.dataset.idTheme = theme.id;
    root.dataset.idScheme = scheme;
  } else {
    delete root.dataset.idTheme;
    delete root.dataset.idScheme;
  }
  root.toggleAttribute("data-id-terminal", theme.terminal);
  variable("scheme", custom ? scheme : null);
  variable("glow", theme.terminal ? "0 0 10px color-mix(in srgb,currentColor 40%,transparent)" : null);
  for (const key of colors) variable(key, custom ? theme.colors[key] : null);
  for (const [role] of typeControls) {
    const chosen = prefs[role];
    const face = chosen==="theme" ? theme[role] || "mono" : chosen;
    const enabled = custom || chosen!=="theme";
    root.toggleAttribute("data-id-"+role+"-font", enabled);
    variable(role==="body" ? "font" : role+"-font", enabled ? fonts[face][1] : null);
  }
  root.toggleAttribute("data-id-size", prefs.size !== defaults.size);
  variable("size", prefs.size !== defaults.size ? prefs.size+"px" : null);
  variable("title-scale", prefs.titleScale/100);
  variable("code-scale", prefs.codeScale/100);
}

// Installed Android pages share the launcher preference only until this origin
// has a choice of its own. Opening a page must never persist a preference.
export function applyNativeAppearance(prefs) {
  fallback = normalizeAppearance(prefs);
  if (!dialog?.open) paint(readAppearance());
}

function el(tag, className="", text="") {
  const node = document.createElement(tag);
  if (className) node.className = "ia-"+className;
  if (text) node.textContent = text;
  return node;
}
function action(label, onClick, className) {
  const button = el("button",className,label);
  button.type = "button";
  button.addEventListener("click",onClick);
  return button;
}

export function openAppearance() {
  if (dialog?.open) return;
  let draft = {...readAppearance()};
  const sheet = el("dialog");
  dialog = sheet;
  sheet.id = "id-appearance";
  sheet.setAttribute("aria-labelledby","ia-heading");
  const head = el("div","head");
  const title = el("div","title","Appearance");
  title.id = "ia-heading";
  const close = action("×",()=>sheet.close(),"close");
  close.setAttribute("aria-label","Cancel changes");
  head.append(title,close);

  const tabs = el("div","tabs"), scroller = el("div","scroll");
  const grid = el("div","grid"), type = el("div","type");
  const choices = [["Themes",grid],["Fonts & sizes",type]];
  for (const [index,[label,panel]] of choices.entries()) {
    panel.id = "ia-panel-"+index;
    const button = action(label,()=>show(panel));
    button.setAttribute("aria-controls",panel.id);
    tabs.append(button);
    scroller.append(panel);
  }
  function show(panel) {
    choices.forEach(([,section],i)=>{
      section.hidden = section!==panel;
      tabs.children[i].setAttribute("aria-pressed",String(section===panel));
    });
    scroller.scrollTop = 0;
  }
  show(grid);

  const tiles = new Map(), fields = new Map();
  function preview() {
    paint(draft);
    for (const [id,tile] of tiles) tile.setAttribute("aria-pressed",String(id===draft.theme));
    for (const [key,update] of fields) update(draft[key]);
  }
  for (const theme of themes) {
    const tile = action("",()=>{ draft.theme=theme.id; preview(); },"tile");
    tile.setAttribute("aria-label",theme.label);
    const sample = el("span","sample","Aa");
    sample.setAttribute("aria-hidden","true");
    const swatches = el("span","swatches");
    for (const key of ["link","accent","warm"]) {
      const dot = el("i");
      dot.style.backgroundColor = theme.colors[key];
      swatches.append(dot);
    }
    sample.append(swatches);
    sample.style.backgroundColor = theme.colors.bg;
    sample.style.color = theme.colors.accent;
    sample.style.fontFamily = fonts[theme.title][1];
    if (theme.terminal) sample.style.textShadow = "0 0 9px currentColor";
    if (theme.id==="auto") sample.classList.add("ia-auto");
    tile.append(sample,el("span","name",theme.label));
    if (theme.id==="oled") tile.append(el("span","edition","OLED"));
    grid.append(tile);
    tiles.set(theme.id,tile);
  }

  const proof = el("div","proof");
  proof.append(el("div","heading","Morning flight"),
    el("div","","A flock turns above the river."),el("div","code","flock.size = 128"));
  type.append(proof);
  for (const [role,name,key,min,max,unit] of typeControls) {
    const row = el("div","row"), label = el("label","label",name), family = el("select");
    family.id = "ia-"+role;
    label.htmlFor = family.id;
    for (const [id,[option]] of Object.entries(fonts)) {
      family.add(new Option(option,id));
    }
    family.addEventListener("change",()=>{ draft[role]=family.value; preview(); });
    fields.set(role,value=>{ family.value=value; });
    const size = el("input"), amount = el("output");
    size.type = "range";
    size.id = "ia-"+key;
    size.min = min;
    size.max = max;
    size.setAttribute("aria-label",name+" size");
    amount.setAttribute("for",size.id);
    size.addEventListener("input",()=>{ draft[key]=size.valueAsNumber; preview(); });
    fields.set(key,value=>{
      size.value = value;
      size.setAttribute("aria-valuetext",value+unit);
      amount.value = value+unit;
    });
    row.append(label,family,size,amount);
    type.append(row);
  }
  type.append(el("div","note","Fonts use the closest match installed on this device. Heading and code sizes are relative to the body size."));
  const foot = el("div","foot");
  const notice = el("div","note","Preview changes here. Save for this browser or app.");
  notice.setAttribute("role","status");
  let storageUnavailable = false;
  const save = action("Save",()=>{
    const prefs = normalizeAppearance(draft);
    if (storageUnavailable) {
      transient = prefs;
      sheet.close();
      return;
    }
    try {
      localStorage.setItem(appearanceKey,JSON.stringify(prefs));
      transient = undefined;
    } catch {
      notice.textContent = "Storage is unavailable. Changes will last until you leave this page.";
      storageUnavailable = true;
      save.textContent = "Use now";
      return;
    }
    sheet.close();
    window.dispatchEvent(new CustomEvent("id-appearance",{detail:prefs}));
  },"save");
  foot.append(action("Reset",()=>{ draft={...defaults}; preview(); }),save);
  sheet.append(head,tabs,scroller,notice,foot);
  sheet.addEventListener("close",()=>{
    deviceScheme.removeEventListener("change",preview);
    sheet.remove();
    if (dialog===sheet) {
      dialog = undefined;
      paint(readAppearance());
    }
  },{once:true});
  deviceScheme.addEventListener("change",preview);
  document.body.append(sheet);
  preview();
  sheet.showModal();
}

if (typeof document!=="undefined") {
  deviceScheme = window.matchMedia("(prefers-color-scheme: dark)");
  const refresh = ()=>{ if (!dialog?.open) paint(readAppearance()); };
  refresh();
  deviceScheme.addEventListener("change",refresh);
  window.addEventListener("pageshow",refresh);
  window.addEventListener("storage",event=>{
    if ([null,appearanceKey,"id-theme"].includes(event.key)) refresh();
  });
  document.addEventListener("click",event=>{
    if (event.defaultPrevented || event.button || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
    if (!event.target.closest?.("[data-id-appearance]")) return;
    event.preventDefault();
    openAppearance();
  });
  const url = new URL(location.href);
  if (url.pathname==="/try/store/" && url.searchParams.get("appearance")==="1") {
    url.searchParams.delete("appearance");
    history.replaceState(history.state,"",url);
    openAppearance();
  }
}
