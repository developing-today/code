// The two ID presets are reproducible from public data. The editor writes a
// concrete version and traits for every custom look, never an unstable seed.
import {drawAvatar, legacyAlias, symbols, trueColor} from "../player/club/identity.mjs";
import {decodePortrait, encodePortrait, portraitColors, portraitFor, portraitTraits} from "./portraits.mjs";

function el(tag, text, className) {
  const node = document.createElement(tag);
  if (text) node.textContent = text;
  if (className) node.className = className;
  return node;
}
function button(label, run) {
  const btn = el("button", label);
  btn.type = "button";
  btn.onclick = run;
  return btn;
}
const labels = {
  base:"Animal", hat:"Headwear", outfit:"Clothes", gear:"Gear",
  pose:"Pose", effect:"Effect", background:"Background", palette:"Palette",
};

function swatches(colors) {
  const strip = el("span", "", "id-portrait-palette");
  strip.setAttribute("aria-hidden", "true");
  for (const color of colors) {
    const dot = el("i");
    dot.style.backgroundColor = color;
    strip.append(dot);
  }
  return strip;
}

export function presetGallery(id, generatedName, chooseName) {
  const details = el("details", "", "id-presets");
  const grid = el("div");
  const traits = portraitFor(id), hue = trueColor(id) % 360;
  for (const [value, title, caption, alias] of [
    [encodePortrait(traits), "Portrait · v2", traits.base + " · " + traits.hat, generatedName],
    ["p1", "Pattern · v1", "Original ID mark", legacyAlias(trueColor(id))],
  ]) {
    const tile = el("div"), icon = el("i", "", "id-swatch");
    drawAvatar(icon, id, value, hue, "standard");
    tile.append(icon, el("b", title), el("small", caption), el("bdi", alias));
    if (chooseName) {
      const use = button("Use name", () => chooseName(alias));
      use.setAttribute("aria-label", "Use name " + alias + " from " + title);
      tile.append(use);
    }
    grid.append(tile);
  }
  details.append(el("summary", "ID presets"), grid,
    el("small", "Launchpad generates these presets from the public account ID. Changing a photo or editing a portrait keeps both originals available."),
    el("small", "V2 preset code · " + encodePortrait(traits)));
  if (chooseName) details.append(el("small", "Choose “Keep my v2 preset” in the portrait editor to keep this look when a new default arrives."));
  return details;
}

export function avatarPicker(id, initial, update, picture) {
  const picker = el("details", "", "id-picture");
  const box = el("fieldset", "", "id-portrait-options");
  const preview = el("div", "", "id-portrait-live");
  const icon = el("i", "", "id-swatch"), caption = el("div");
  const message = el("small"), note = el("small");
  message.setAttribute("role", "status");
  caption.setAttribute("aria-live", "polite");
  preview.append(icon, caption);
  const preset = portraitFor(id), pinned = encodePortrait(preset);
  let avatar = initial || "", saved = avatar, busy = false;
  let traits = decodePortrait(avatar) || preset;
  const mode = el("select"), select = el("label", "Avatar style");
  const file = el("input"), upload = el("label", "Upload a public picture");
  let photo = avatar.length === 4096 ? avatar : "";
  let symbol = symbols.includes(avatar) ? avatar : symbols[0];
  const modes = [
    ["auto", "Follow latest · v2"], ["pinned", "Keep my v2 preset"], ["legacy", "Original ID pattern · v1"],
    ["custom", "Customize portrait · v2"], ["symbol", "Symbol"], ["photo", "Photo"],
  ];
  for (const [value, title] of modes) mode.add(new Option(title, value));
  select.append(mode);
  const style = () => !avatar ? "auto" : avatar === pinned ? "pinned" : avatar === "p1" ? "legacy"
    : symbols.includes(avatar) ? "symbol" : avatar.length === 4096 ? "photo" : "custom";
  mode.onchange = () => {
    if (mode.value === "custom") {
      pick(encodePortrait(traits));
      settings.open = true;
    } else pick({auto:"", pinned, legacy:"p1", symbol, photo}[mode.value]);
  };

  const settings = el("details", "", "id-traits");
  settings.append(el("summary", "Edit traits & locks"),
    el("small", "Lock the parts you want to keep when you reroll. Your saved portrait keeps every trait."));
  const controls = new Map();
  const reroll = button("Reroll", () => {
    const keep = [...controls].filter(([, row]) => row.lock.checked);
    const seed = crypto.getRandomValues(new Uint32Array(1))[0] || 1;
    const next = {...portraitFor(id, seed)};
    for (const [key] of keep) next[key] = traits[key];
    // Even a single unlocked trait can roll the same value again.
    if (encodePortrait(next) === encodePortrait(traits)) {
      const key = [...controls].find(([, row]) => !row.lock.checked)?.[0];
      if (!key) return;
      const options = portraitTraits[key];
      next[key] = options[(options.indexOf(traits[key]) + 1) % options.length];
    }
    pick(encodePortrait(next));
  });
  function updateLocks() {
    const count = [...controls.values()].filter(row => row.lock.checked).length;
    reroll.disabled = count === controls.size;
    reroll.textContent = reroll.disabled ? "All locked" : count ? "Reroll unlocked" : "Reroll";
  }
  for (const [key, title] of Object.entries(labels)) {
    const line = el("div"), label = el("label", title), options = el("select");
    const lock = el("input"), keep = el("label", "", "id-check");
    lock.type = "checkbox";
    lock.setAttribute("aria-label", "Lock " + title.toLowerCase());
    lock.onchange = updateLocks;
    keep.append(lock, "Lock");
    for (const value of portraitTraits[key]) options.add(new Option(value, value));
    options.setAttribute("aria-label", title);
    options.onchange = () => pick(encodePortrait({...traits, [key]:options.value}));
    controls.set(key, {options, lock});
    label.append(options);
    line.append(label, keep);
    settings.append(line);
  }
  const undo = button("Revert", () => {
    traits = decodePortrait(saved) || preset;
    pick(saved);
  });
  const actions = el("div", "", "id-portrait-actions");
  actions.append(reroll, undo);
  const symbolsList = el("div", "", "id-symbols");
  for (const value of symbols) {
    const btn = button(value, () => pick(value));
    btn.value = value;
    symbolsList.append(btn);
  }
  file.type = "file";
  file.accept = "image/png,image/jpeg,image/webp";
  upload.append(file);
  file.onchange = async () => {
    if (!file.files?.length) return;
    busy = true;
    disable(true);
    message.textContent = "Preparing picture…";
    try { pick(await picture(file.files[0])); }
    catch (error) { message.textContent = error.message; }
    finally { busy = false; disable(false); file.value = ""; }
  };

  function reflect() {
    const kind = style();
    mode.value = kind;
    mode.querySelector('[value="photo"]').disabled = !photo;
    undo.disabled = saved === avatar;
    for (const [key, row] of controls) row.options.value = traits[key];
    for (const btn of symbolsList.children) btn.setAttribute("aria-pressed", String(btn.value === avatar));
    note.textContent = {
      auto:"Follows new releases. Choose Keep my v2 preset to freeze this look.",
      pinned:"Pinned to your original v2 portrait, even after an upgrade.",
      legacy:"Your original seven-row ID pattern.",
      custom:"This combination stays fixed when new traits arrive.",
      photo:"Your photo replaces the portrait. Both ID presets stay available.",
      symbol:"Your symbol replaces the portrait. Both ID presets stay available.",
    }[kind];
  }
  function pick(value) {
    avatar = value;
    if (value.length === 4096) photo = value;
    if (symbols.includes(value)) symbol = value;
    traits = decodePortrait(value) || (value ? traits : preset);
    reflect();
    message.textContent = value === saved ? "" : (value === photo && photo ? "Picture ready. " : "") +
      "Save your public profile to apply this change.";
    update();
  }
  function paint(hue, palette) {
    drawAvatar(icon, id, avatar, hue, palette);
    const kind = style();
    if (["auto","pinned","custom"].includes(kind)) {
      caption.replaceChildren(el("b", traits.base), el("small", traits.hat + " · " + traits.outfit),
        swatches(portraitColors(id, traits, hue, palette)));
    } else caption.replaceChildren(el("b", mode.selectedOptions[0].text));
  }
  function disable(value) { box.disabled = value; }
  reflect();
  box.append(preview, select, note, actions, settings, symbolsList, upload,
    el("small", "PNG, JPEG or WebP up to 5 MB. Only the center square is shared, at 32 × 32 pixels."), message);
  picker.append(el("summary", "Change avatar"), box);
  return {picker, disable, paint, saved() {
    saved = avatar;
    message.textContent = "";
    reflect();
  }, get avatar() { return avatar; }, get busy() { return busy; }};
}
