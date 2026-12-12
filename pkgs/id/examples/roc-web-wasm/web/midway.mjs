// Input and presentation for both ID browser hosts. The world remains
// responsible for the clock, physics, scores, and all move validation.
const arrows = [["a","←"],["w","↑"],["s","↓"],["d","→"]];
const game = (name, hint, keys, caps=[], seats) => ({name, hint, keys, caps, seats});
export const midway = new Map([
  ["switchback", game("Switchback",
    "W starts the run. Steer with A/D and stay in low gear for bends. Press X on JUMP to clear the next gap.",
    [["a","←"],["w","Go / fast"],["s","Slow"],["d","→"],["x","Jump"]], ["time.tick"])],
  ["lantern-karts", game("Lantern Karts",
    "Three laps. A uses WASD and X, B uses IJKL and M. Draft behind a rival or collect stars to charge a boost. Slow for water.",
    [["a","A ←"],["w","A fast"],["s","A slow"],["d","A →"],["x","A boost"],
     ["j","B ←"],["i","B fast"],["k","B slow"],["l","B →"],["m","B boost"]], ["time.tick"])],
  ["bellhop-peak", game("Bellhop Peak",
    "Ring all five bells. Aim with A/D before you jump, then brake with S above a narrow roof.",
    [["a","←"],["s","Brake"],["d","→"],["x","Jump"]], ["time.tick"])],
  ["drift-salvage", game("Drift Salvage",
    "Tap a direction to thrust. Coast to save fuel. Collect four crates and stop on H. Watch the next rock positions marked +.",
    [...arrows,["x","Stop"]], ["time.tick"])],
  ["faultline", game("Faultline",
    "Dig to M and bring all three miners home to H. Avoid O and +. Collect air at T. Wait to let a rock pass.",
    [...arrows,["x","Wait"]])],
  ["loomdeep", game("Loomdeep",
    "Step one day or run to winter’s end. Edit the highlighted instruction with ↑/↓, or send 12 letters. To duel, join as P1 then P2 before starting. Both players order each advance.",
    [["x","Day"],["z","+12"],["r","Run"],["c","Stop"],["t","Mode"],
     ["a","←"],["d","→"],["w","Op +"],["s","Op −"],["p","Join"],
     ["b","Build"],["f","Keep"],["h","Raid"]], ["players","time.tick"],["Moss","Iris"])],
  ["emberhold", game("Emberhold",
    "Survive 24 days. Shift workers with X. Mine east for ore, forge bars and build a wall before day 12. Stock coal for winter.",
    [...arrows,["x","Shift crew"],["f","Forge"],["b","Wall"],["h","Hothouse"],["p","Wait"]])],
  ["prism-quay", game("Prism Quay",
    "Route the beam from > to O in four harbors. Move the brackets to a mirror and flip it. Try flip, up, up, flip.",
    [...arrows,["x","Flip"]])],
  ["tide-lines", game("Tide Lines",
    "Connect four after the row shifts. Use one anchor to skip the shift. Share the controls or have each player reserve a different seat before play.",
    [...arrows,["x","Drift"],["z","Anchor"],["p","Reserve seat"]], ["players"],["X · P1","O · P2"])],
  ["cairn", game("Cairn",
    "Take turns building. Capture an adjacent rival from a pile at least as high. Control a row or column for two bonus points.",
    [...arrows,["x","Build"],["z","Double"]])],
]);

export function gameKey(key) {
  if (typeof key !== "string") return null;
  if (key === " " || key === "Enter") return "x";
  const arrow = ["ArrowLeft","ArrowUp","ArrowDown","ArrowRight"].indexOf(key);
  if (arrow >= 0) return arrows[arrow][0];
  if (key === "reset" || key === "tick") return key;
  return /^[a-z]$/i.test(key) ? key.toLowerCase() : null;
}

// Only sample a standard controller when this game has focus. A held button
// generates one order, even when the browser paints faster than the game.
export function gamepadEdges(pads, previous, dual) {
  const held = new Set(), events = [];
  const bindings = [[14,"a","j"],[12,"w","i"],[13,"s","k"],[15,"d","l"],
    [0,"x","m"],[1,"z"],[2,"f"],[3,"b"],[4,"h"],[5,"p"]];
  let seat = 1;
  for (const pad of pads) {
    if (!pad || pad.mapping !== "standard") continue;
    for (const binding of bindings) {
      const key = binding[seat];
      if (!key || !pad.buttons[binding[0]]?.pressed) continue;
      held.add(key);
      if (!previous.has(key)) events.push(key);
    }
    if (!dual || ++seat > 2) break;
  }
  return {held,events};
}

export function watchControllers(surface, id, send) {
  if (!navigator.getGamepads) return;
  let held = new Set(), frame;
  function poll() {
    let pads;
    try { pads = navigator.getGamepads(); } catch { return; }
    const state = gamepadEdges(pads,held,id === "lantern-karts");
    held = state.held;
    for (const key of state.events) send(key);
    frame = requestAnimationFrame(poll);
  }
  surface.addEventListener("focus",()=>{ frame=requestAnimationFrame(poll); });
  surface.addEventListener("blur",()=>{ cancelAnimationFrame(frame); held.clear(); });
}

// Decorate the guest's text without reconstructing game state. Keep the
// exact characters, including blanks, for screen readers and selection.
const ranges = new Map([
  ["loomdeep",[2,7]], ["faultline",[1,9]], ["switchback",[1,10]], ["emberhold",[2,8]],
  ["lantern-karts",[2,10]], ["drift-salvage",[1,11]], ["bellhop-peak",[2,14]],
  ["tide-lines",[3,7]], ["cairn",[2,6]], ["prism-quay",[1,7]],
]);
export function highlightBoard(surface, id) {
  const pre = surface.querySelector(".plain-pre");
  if (!pre || !ranges.has(id)) return;
  const [start,end] = ranges.get(id);
  const duo = id === "tide-lines" || id === "cairn";
  const colors = new Map();
  for (const [tone, chars] of [
    ["ground",".:|="], ["water","~<>"], ["rock","#O!+"],
    ["reward","*MTH"], ["player","@[]^"],
    ...(duo ? [["player","X"],["secondary","O"]] : []),
    ...(id === "lantern-karts" ? [["player","A"],["secondary","B"]] : []),
    ...(id === "emberhold" ? [["reward","+OC"]] : []),
    ...(id === "prism-quay" ? [["reward","+"],["secondary","/\\O"]] : []),
  ]) for (const c of chars) colors.set(c,tone);
  const fragment = document.createDocumentFragment();
  const append = (tone,text)=>{
    if (!tone) { fragment.append(text); return; }
    const span = document.createElement("span");
    span.className = "midway-"+tone;
    span.textContent = text;
    fragment.append(span);
  };
  for (const [row,line] of pre.textContent.split("\n").entries()) {
    if (row) fragment.append("\n");
    if (row < start || row > end) {
      append(row===0 ? "title" : null,line);
      continue;
    }
    let run="", last;
    for (const c of line) {
      const tone = colors.get(c);
      if (run && tone !== last) { append(last,run); run=""; }
      last=tone;
      run+=c;
    }
    append(last,run);
  }
  pre.replaceChildren(fragment);
}
