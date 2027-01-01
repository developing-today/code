// Oracle: bracketed Buttons rows and each app's game/Game.roc input decoder.
// Only reviewed aliases belong here. Unknown commands need an effect probe.
import { midway } from "../../id/examples/roc-web-wasm/web/midway.mjs";

const dock = { left:"a", right:"d", straight:"w", winch:"s", burst:"x" };
const aliases = {
  "wildfire-spread": { Left:"a", Up:"w", Down:"s", Right:"d", Break:"x", Step:"n", Burn:"g",
    Level:"v", Hint:"h", Help:"help", Next:"next", Reset:"reset" },
  "dockyard-dash": {
    ...dock, ...Object.fromEntries(Object.entries(dock).map(([action,key]) => ["a-"+action,key])),
    "b-left":"j", "b-right":"l", "b-straight":"i", "b-winch":"k", "b-burst":"m",
  },
  "crank-castle": { left:"a", brake:"s", right:"d", hook:"x", coil:"w" },
  "drift-salvage": { "^":"w", "<":"a", v:"s", ">":"d", stop:"x", coast:"c" },
};

export function contract(app, state, width) {
  const names = new Map(midway.get(app)?.keys);
  names.set("reset","Reset");
  if (app === "dockyard-dash") {
    names.set("solo","Solo");
    names.set("launch","Launch");
    names.set("next","Next");
  }
  if (app === "crank-castle") {
    // The keycap's CSS ::before participates in Chromium's accessible name.
    for (const [key,label] of names) if (width >= 560 && key.length === 1) names.set(key,key.toUpperCase()+label);
    for (const action of ["tick","pause","resume","undo","classic","clockwork","master"])
      names.set(action,action[0].toUpperCase()+action.slice(1));
    names.set("solo",state.solo ? "Two players" : "Solo");
    names.set("hint","Hint −50");
  }
  if (app === "drift-salvage") names.set("hint",`Hint ${state.hints}/3 used, −25 pts`);
  if (app === "wildfire-spread") {
    names.set("h","Hint −50");
    names.set("help","Help");
    names.set("next","Next");
    for (const [key,label] of names) if (width >= 560 && key.length === 1) names.set(key,key.toUpperCase()+label);
  }
  return names;
}

export function compare(app, state, surface, controls) {
  const names = contract(app,state);
  const tokens = new Set();
  for (const line of surface.split("\n")) {
    const row = /^\s*\|?\s*Buttons:\s*(.*)$/.exec(line);
    if (row) for (const [,token] of row[1].matchAll(/\[([^\]]+)\]/g)) tokens.add(token);
  }
  const findings = [], exceptions = [], unknown = [], mapped = [];
  if (!Object.hasOwn(aliases,app) || !tokens.size) return {unsupported:true};
  for (const token of tokens) {
    const map = aliases[app];
    const key = Object.hasOwn(map,token) ? map[token] : token;
    if (!names.has(key)) {
      unknown.push(token);
      continue;
    }
    if (key !== token) mapped.push(token+"="+key);
    const matches = controls.filter(c => c.key === key);
    if (app === "crank-castle" && state.solo && /^[jklmi]$/.test(key)) {
      (matches.length ? findings : exceptions).push("cpu:"+key);
      continue;
    }
    if (!matches.length) findings.push("missing:"+token);
    else if (matches.length > 1) findings.push("duplicate:"+token);
    else if (!matches[0].named) findings.push("name:"+token);
    else if (matches[0].disabled) findings.push("disabled:"+token);
  }
  if (!tokens.has("reset") && !tokens.has("Reset") && controls.some(c=>c.key==="reset")) exceptions.push("host:reset");
  if (app === "drift-salvage" && state.hints === 3) {
    const hint = controls.find(c=>c.key==="hint");
    (hint?.disabled && hint.named ? exceptions : findings).push("spent:hint");
  }
  return {actions:tokens.size,mapped,unknown,exceptions,findings};
}

export function effect(state, expected) {
  return Object.keys(expected).filter(field => state[field] !== expected[field]);
}
