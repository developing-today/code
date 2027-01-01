// Map the hosted controls to the event vocabulary in each game/Game.roc.
// Only the guest owns simulation state. Read its records for the next move.
import { boroughCommands, boroughPad } from "./borough.mjs";

const directions = [
  ["w","arrowup","n","↑",0,-1], ["a","arrowleft","w","←",-1,0],
  ["s","arrowdown","s","↓",0,1], ["d","arrowright","e","→",1,0],
];
const moves = verb => directions.map(([, ,dir,arrow]) => [verb.toLowerCase()+"-"+dir,verb+" "+arrow]);
const reset = ["reset","Reset"];

// Line-mode guests need command words instead of terminal escape sequences.
// Direction order follows the shared WASD/arrow table above.
const linePads = {
  "gravity-flip": {
    keys:["left","right","flip","wait"], directions:["flip","left","flip","right"],
    action:"flip", hint:"Move left or right. Flip gravity when grounded or wait a tick. (Keyboard: arrows or WASD, Space flips, period waits.)",
  },
  "mirror-vault": {
    keys:["up","left","down","right","slash","backslash","rotate","take","test"],
    directions:["up","left","down","right"], action:"test",
    hint:"Move the cursor, place a mirror and test the beam. (Keyboard: arrows or WASD, Space tests.)",
  },
  "hex-pulse": {
    keys:["left","right","hold","flip","pulse"], directions:["flip","left","hold","right"],
    action:"hold", hint:"Turn left or right, hold your lane, flip across the core or pulse the shield. (Keyboard: arrows or WASD, Space holds, P pulses.)",
  },
  "well-plunge": {
    keys:["left","right","fall","jump","shoot"], directions:["jump","left","fall","right"],
    action:"shoot", hint:"Move left or right, fall, jump or shoot downward. (Keyboard: arrows or WASD, Space shoots.)",
  },
};

export function commandPad(id) {
  if (Object.hasOwn(linePads,id)) {
    const {keys,hint} = linePads[id];
    return {keys:keys.map(key => [key,key[0].toUpperCase()+key.slice(1)]),hint};
  }
  switch (id) {
    case "tunnel-digger": return {
      keys:[["w","↑"],["a","←"],["s","↓"],["d","→"],["pump","Pump"],["wait","Wait"],["restart","Restart"]],
      hint:"Move to dig. Use Pump when facing a burrower. (Keyboard: WASD, arrows, Space or P, period to wait.)",
    };
    case "chomper-maze": return {
      keys:[["w","↑"],["a","←"],["s","↓"],["d","→"],["wait","Wait"],["retry","Retry"],["next","Next stage"],["trace","Trace"],["play","Board"]],
      hint:"Gather every crystal and dodge the sentry. (Keyboard: WASD, arrows, Space waits, R retries, Enter advances.)",
    };
    case "mind-map": return {
      keys:[],
      hint:"Try add trip R Plan a trip, then link trip Q. Rename and reparent use the node ID.",
    };
    case "sketch": return {
      keys:[],
      hint:"Try rect box 20 30, then undo box or copy new box. Other shapes are line, circle and text.",
    };
    case "chip8": return {
      layout:"chip8-debugger",
      toolbarKeys:[["step","Step"],["frame","Run 4"],["sample","Load example"]],
      keypadRows:[
        [["1","1"],["2","2"],["3","3"],["c","C"]],
        [["4","4"],["5","5"],["6","6"],["d","D"]],
        [["7","7"],["8","8"],["9","9"],["e","E"]],
        [["a","A"],["0","0"],["b","B"],["f","F"]],
      ],
      keys:[["step","Step"],["frame","Run 4"],["sample","Load example"],...[..."123c456d789ea0bf"].map(k=>[k,k.toUpperCase()])],
      hint:"Run 4 moves the sample square. Step runs one instruction. A keypad tap holds that key for one instruction. Paste ROM hex below to load a program.",
    };
    case "signal-circuit": return {
      keys:[["up","Up"],["left","Left"],["down","Down"],["right","Right"],
        ["wire","Wire"],["not","NOT"],["and","AND"],["or","OR"],["xor","XOR"],
        ["rot","Rotate"],["del","Delete"],["run","Run"]],
      hint:"Move with arrows or WASD. Place a wire or gate, then Run to check the truth table.",
    };
    case "apex-chrono": return {
      keys:[["gas","Gas"],["brake","Brake"],["left","Steer left"],["right","Steer right"],
        ["drift","Drift"],["boost","Boost"],["wait","Wait"],["reset","Reset"],["help","Help"]],
      hint:"Tap Gas or Brake to change speed, Left or Right to steer, Drift through corners, and Boost when charged. Keyboard: arrows or WASD steer and accelerate, Space boosts.",
    };
    case "bubble-keep": return {
      // Explicit tokens for the guest's legend, never arbitrary painted text.
      keys:[["left","Left"],["right","Right"],["jump","Jump"],["bubble","Bubble"],
        ["down","Fast fall"],["p","Pause / resume"],["help","Help"],["next","Next stage"],reset],
      hint:"Move, jump and blow bubbles. Keyboard: A/D or arrows, Space to jump, F to bubble. Controller: A to jump, B or X to bubble.",
    };
    case "basalt-borough": return boroughPad;
    case "cells": return {
      keys:[["step","Step"],["clear","Clear"],reset],
      hint:"Tap Step to advance a generation, Clear to wipe the grid, or Reset to restore the glider. (Keyboard: Space/Enter, C, R.)",
    };
    case "cloud-cobbler": return {
      keys:[["stitch","Stitch"],["east","East →"],["shift","Switch lane"],["wait","Wait"],
        ["undo","Undo"],["reset","Retry"],["next","Next sky"]],
      hint:"Reach the flag in 12 skies. Tap Stitch, East, Switch lane, Wait for lightning, Undo, Retry, or Next sky. (Keyboard: S, →, ↑, W, U, R, N.)",
    };
    case "burrow": return {
      keys:[...moves("Dig"),...moves("Walk"),reset],
      hint:"Clear three soil squares and reach the exit. Tap Dig or Walk buttons to move. (Keyboard: Arrows or WASD.)",
    };
    case "colony": return {
      keys:[...moves("Mine"),...moves("Walk"),["deposit","Deposit"],reset],
      hint:"Mine adjacent ore or walk, then carry one ore at a time to the stockpile on the left and tap Deposit. (Keyboard: Arrows/WASD, Enter.)",
    };
    case "orbit": return {
      keys:[["left","←"],["fire","Fire"],["right","→"],["left-fire","← + Fire"],
        ["right-fire","→ + Fire"],["tick","Wait"],["wave","New wave"],reset],
      hint:"Each action takes one turn. Tap ←, Fire, →, Wait, or New wave after clearing a target. (Keyboard: A/D/←/→, Space, ↓, N.)",
    };
    case "sokoban": return {
      keys:[["u","↑"],["l","←"],["d","↓"],["r","→"],["undo","Undo"],["restart","Restart"]],
      hint:"Push every crate ($) onto a goal (.). * marks a crate on a goal; @ is you. Tap ↑ ← ↓ → to move, Undo to step back, or Restart to reset.",
    };
    default: return null;
  }
}

// Rewrites keyboard-only phrasing when touch buttons are visible so mobile
// players are never shown desktop keybindings as their sole instruction.
export function formatControlHint(hint, touch = false) {
  if (!hint || typeof hint !== "string") return "";
  if (!touch) return hint;
  const cleaned = hint
    .replace(/\s*\(Keyboard:[^)]*\)\.?/gi, "")
    .replace(/\s*B auto is for practice in the terminal\.?/gi, "")
    .replace(/\bX toggles the engine\b/gi, "Tap Engine to toggle thrust")
    .replace(/\bX starts the engine and X again cuts it\b/gi, "Hold or tap Engine to climb; release or tap again to fall")
    .replace(/\bPress Enter\b/gi, "Tap the button")
    .replace(/\bA\/D steer,?\s*/gi, "Tap Left/Right to steer, ")
    .trim();
  return cleaned || "Tap the controls below to play.";
}

const event = (kind, fields) => JSON.stringify({kind,...fields});

function move(id, key, records) {
  if (id === "colony" && ["deposit","enter"," "].includes(key)) return [event("Deposit")];
  const verb = id === "burrow" ? "Dig" : "Mine";
  for (const [letter,arrow,dir,,dx,dy] of directions) {
    const direction = dir.toUpperCase();
    if (key === "walk-"+dir) return [event("Walk",{direction})];
    if (key === verb.toLowerCase()+"-"+dir) return [event(verb,{direction})];
    if (key !== letter && key !== arrow) continue;
    const [x,y] = (id === "burrow" ? records?.digger : records?.worker) ?? [];
    const cells = id === "burrow" ? records?.soil : records?.ore_cells;
    const blocked = cells?.some(([cx,cy]) => cx === x+dx && cy === y+dy);
    return [event(blocked ? verb : "Walk",{direction})];
  }
  return [];
}

function orbit(key, records) {
  if (key === "wave" || key === "n") return [event("NewWave")];
  const number = (records?.tick ?? 0)+1;
  if (!Number.isSafeInteger(number) || number < 1) return [];
  const tick = event("Tick",{number});
  if (["tick","s","arrowdown"].includes(key)) return [tick];
  const left = ["left","left-fire","a","arrowleft"].includes(key);
  const right = ["right","right-fire","d","arrowright"].includes(key);
  const fire = ["fire","left-fire","right-fire","w","arrowup"," ","enter"].includes(key);
  if (!left && !right && !fire) return [];
  // A manually queued order already occupies this turn. Never replace it.
  if (records?.pending?.some(order => order.for_tick === number)) return [tick];
  return [event("QueueControls",{
    id:"player-"+number, for_tick:number, steer:left ? -1 : right ? 1 : 0, fire,
  }),tick];
}

// These editors use the document guest, which accepts structured events.
// Keep typed IDs and labels intact. The guest decides ownership and cycles.
function editorCommands(id, text, records) {
  const [verb, ...args] = text.trim().split(/\s+/);
  const [first, second, third] = args;
  if (id === "mind-map") {
    if (verb === "add" && args.length >= 3)
      return [event("AddNode",{id:first,parent:second,name:args.slice(2).join(" "),x:records.nodes.length,y:2})];
    if (verb === "rename" && args.length >= 2)
      return [event("Rename",{id:first,name:args.slice(1).join(" ")})];
    if (verb === "reparent" && args.length === 2)
      return [event("Reparent",{id:first,new_parent:second})];
    if (verb === "link" && args.length === 2)
      return [event("AddCrossLink",{source:first,target:second})];
  } else {
    if (verb === "undo" && args.length === 1) return [event("UndoOwnStroke",{id:first})];
    if (verb === "copy" && args.length === 2) return [event("CopyOwnStroke",{id:first,copy_of:second})];
    if (["rect","line","circle","text"].includes(verb) && args.length >= 3 &&
        [second,third].every(s=>/^-?\d+$/.test(s) && Number.isSafeInteger(Number(s)))) {
      const x = Number(second), y = Number(third);
      if (Number.isSafeInteger(x+20) && Number.isSafeInteger(y+10))
        return [event("AddShape",{shape:verb,id:first,x,y,x2:x+20,y2:y+10,label:args.slice(3).join(" ")})];
    }
  }
  return [];
}

// Gamepad parity (#26276): a standard-layout gamepad (W3C "standard"
// mapping) speaks the same token vocabulary as the keyboard, so a pad
// press dispatches exactly the command a key press would. club/console.mjs
// is a draw-only scene renderer with no input surface, so the mapping
// lives here, beside the keyboard vocabulary it mirrors, and player.mjs
// polls it into the same input() path the keyboard uses.
//
//   D-pad (buttons 12-15) / left stick -> Arrow keys (the WASD equivalents)
//   A (0) -> Enter, X (2) -> Space, Y (3) -> step's keyboard peers below
//   Start (9) -> reset, LB (4) -> undo, RB (5) -> next
// Buttons name pad keys directly where a pad has them ("step", "undo",
// "next", "reset"); every token still goes through commands(), so a game
// that does not know a token answers [] exactly as it does for a key.
const gamepadButtons = [
  [0,"enter"],[2," "],[3,"step"],[9,"reset"],[4,"undo"],[5,"next"],
  [12,"arrowup"],[13,"arrowdown"],[14,"arrowleft"],[15,"arrowright"],
];
// Controls with a command that is specific to one game's keyboard vocabulary.
// Keep the common standard-layout actions above as the default, then override
// only the controls whose meaning differs for these command-pad games.
const gamepadButtonOverrides = {
  "gravity-flip": [[1,"wait"],[2,"wait"],[3,"flip"],[4,"left"],[5,"right"]],
  "mirror-vault": [[1,"take"],[2,"slash"],[3,"backslash"],[4,"rotate"],[5,"test"]],
  "hex-pulse": [[1,"flip"],[2,"pulse"],[3,"hold"],[4,"left2"],[5,"right2"]],
  "well-plunge": [[1,"jump"],[2,"fall"],[3,"shoot"],[4,"left"],[5,"right"]],
  "basalt-borough": [[1,"light"],[3,"harvest"],[4,"stair-01"],[5,"stair-12"],[6,"descend"],[9,"retry"]],
  "cells": [[1,"c"]],
  "chip8": [
    [0,"1"],[1,"2"],[2,"3"],[3,"c"],[4,"step"],[5,"frame"],[6,"sample"],[9,"reset"],
    [12,"4"],[13,"5"],[14,"6"],[15,"d"],
  ],
  "bubble-keep": [[0,"jump"],[1,"bubble"],[2,"bubble"],[3,"help"],[9,"p"]],
  "cloud-cobbler": [[3,"w"]],
  "orbit": [[3,"n"]],
  "sokoban": [[4,"undo"],[9,"restart"]],
};
export const GAMEPAD_DEADZONE = 0.5;

function gamepadAxisTokens(pad, id) {
  const axes = Array.isArray(pad?.axes) ? pad.axes : [];
  const directions = (xIndex, yIndex, tokens) => {
    const [x,y] = [axes[xIndex],axes[yIndex]];
    if (typeof x !== "number" || typeof y !== "number") return [];
    const pressed = [];
    if (y <= -GAMEPAD_DEADZONE) pressed.push(tokens.up);
    if (y >= GAMEPAD_DEADZONE) pressed.push(tokens.down);
    if (x <= -GAMEPAD_DEADZONE) pressed.push(tokens.left);
    if (x >= GAMEPAD_DEADZONE) pressed.push(tokens.right);
    return pressed;
  };
  if (id === "chip8") {
    // The standard keypad layout fits the D-pad, both sticks, and four face
    // buttons. The remaining shoulder/system buttons operate the emulator.
    return [
      ...directions(0,1,{up:"7",down:"8",left:"9",right:"e"}),
      ...directions(2,3,{up:"a",down:"0",left:"b",right:"f"}),
    ];
  }
  return directions(0,1,{up:"arrowup",down:"arrowdown",left:"arrowleft",right:"arrowright"});
}

/** Tokens for the controls currently held on a standard gamepad snapshot. */
export function gamepadTokens(pad, id) {
  if (!pad || !Array.isArray(pad.buttons)) return [];
  const buttons = new Map(gamepadButtons);
  const overrides = Object.hasOwn(gamepadButtonOverrides,id) ? gamepadButtonOverrides[id] : [];
  for (const [index,token] of overrides) buttons.set(index,token);
  const tokens = [];
  for (const [index,token] of buttons) {
    if (pad.buttons[index]?.pressed) tokens.push(token);
  }
  tokens.push(...gamepadAxisTokens(pad,id));
  if (id === "orbit") {
    const fireTokens = ["enter"," ","w","arrowup"];
    const fire = fireTokens.some(token => tokens.includes(token));
    const left = tokens.includes("arrowleft"), right = tokens.includes("arrowright");
    // Orbit consumes a direction plus fire as one scheduled turn. Sending the
    // two keyboard tokens separately would queue a move before the shot.
    if (left && right) {
      // Conflicting inputs cancel steering, including when one comes from
      // the stick and the other from the D-pad.
      const rest = tokens.filter(t => !["arrowleft","arrowright",...fireTokens].includes(t));
      if (fire) rest.push("fire");
      return [...new Set(rest)];
    }
    if (fire && left !== right) {
      return [...new Set(tokens.filter(token =>
        ![...fireTokens,"arrowleft","arrowright"].includes(token))) ,
        left ? "left-fire" : "right-fire"];
    }
    if (fire) return [...new Set(tokens.filter(token => !fireTokens.includes(token))),"fire"];
  }
  return [...new Set(tokens)];
}

/** Newly pressed tokens since the previous snapshot (edge detection). */
export function gamepadEdges(previous, pad, id) {
  const held = new Set(gamepadTokens(pad,id));
  let pressed = [...held].filter(token => !previous?.has(token));
  if (id === "orbit") {
    for (const [combo,parts] of [
      ["left-fire",["arrowleft","fire"]],
      ["right-fire",["arrowright","fire"]],
    ]) {
      // Releasing one side of a chord must not turn the remaining held control
      // into a second orbit action.
      if (previous?.has(combo) && parts.some(token => held.has(token)))
        pressed = pressed.filter(token => !parts.includes(token));
    }
  }
  return { held, pressed };
}

/** The dispatched commands for a gamepad snapshot: gamepad in, keyboard out. */
export function gamepadCommands(id, pad, records) {
  return gamepadTokens(pad,id).flatMap(token => commands(id, token, records));
}

export function commands(id, token, records) {
  if (typeof token !== "string") return [];
  if (token.trimStart().startsWith("{")) return [token];
  if (id === "mind-map" || id === "sketch") return editorCommands(id,token,records);
  const key = token === " " ? token : token.trim().toLowerCase();
  if (id==="tunnel-digger" || id==="chomper-maze") {
    const direction=directions.find(([letter,arrow])=>key===letter || key===arrow || key===arrow.slice(5));
    if(direction)return [direction[0]];
    if (id==="tunnel-digger") {
      if(["p"," ","enter","pump"].includes(key))return ["pump"];
      if(["r","reset","restart"].includes(key))return ["restart"];
    } else {
      if([" ",".","wait"].includes(key))return ["wait"];
      if(["r","retry"].includes(key))return ["retry"];
      if(["enter","next"].includes(key))return ["next"];
    }
    return key==="." ? ["wait"] : key ? [key] : [];
  }
  if (id === "basalt-borough") return boroughCommands(token,records);
  if (id === "chip8") {
    // Clear, draw a square at (4,14), then advance one column per four instructions.
    if (key === "sample") return ["load 00E06004610EA212D01400E07001D014120AF09090F0",event("Step",{count:5})];
    if (key === "frame" || key === " ") return [event("Step",{count:4})];
    if (key === "enter") return ["step"];
    if (/^[0-9a-f]$/.test(key)) {
      const code = parseInt(key,16);
      return [event("KeyDown",{key:code}),"step",event("KeyUp",{key:code})];
    }
    return /^(step|reset|restart|eject|pause|stop|resume|play|run|runframe|demo(?: [123])?|next|tick|keyup [0-9a-f]|load .+)$/.test(key) ? [key] : [];
  }
  if (id === "cloud-cobbler") {
    if (["shift","arrowup","arrowdown","a"].includes(key)) return ["shift"];
    if (["undo","u"].includes(key)) return ["undo"];
    if (["next","n","enter"].includes(key)) return ["next"];
    if (["stitch","s"," "].includes(key)) return ["stitch"];
    if (["east","moveeast","arrowright","d"].includes(key)) return ["east"];
    if (key === "wait" || key === "w") return ["wait"];
    if (key === "reset" || key === "r") return ["reset"];
    return [];
  }
  if (Object.hasOwn(linePads,id)) {
    const pad = linePads[id];
    if (key === " " || key === "enter") return [pad.action];
    const index = directions.findIndex(([letter,arrow]) => key === letter || key === arrow);
    return [index < 0 ? token : pad.directions[index]];
  }
  if (id === "apex-chrono") {
    const controls = new Map([
      ["arrowup","gas"],["up","gas"],["w","gas"],["[a","gas"],
      ["arrowdown","brake"],["down","brake"],["s","brake"],["[b","brake"],
      ["arrowleft","left"],["left","left"],["a","left"],["[d","left"],
      ["arrowright","right"],["right","right"],["d","right"],["[c","right"],
      [" ","boost"],["enter","boost"],["space","boost"],
      ["commands","help"],
    ]);
    return [controls.get(key) ?? token];
  }
  if (id === "signal-circuit") {
    const direction = directions.find(([letter, arrow]) => key === letter || key === arrow);
    return [direction ? direction[1].slice("arrow".length) : token];
  }
  if (id === "bubble-keep") {
    // Keyboard and controller arrows go through the same guest actions.
    const direction = new Map([
      ["arrowleft","left"],["arrowright","right"],["arrowup","jump"],["arrowdown","down"],
    ]).get(key);
    return [direction ?? token];
  }
  if (id === "cells") {
    if (["step"," ","enter","s"].includes(key)) return ["step"];
    if (key === "clear" || key === "c") return ["clear"];
    if (key === "reset" || key === "r") return ["reset"];
    return [];
  }
  if (id === "sokoban") {
    if (["u","arrowup","up"].includes(key)) return ["u"];
    if (["d","arrowdown","down"].includes(key)) return ["d"];
    if (["l","arrowleft","left"].includes(key)) return ["l"];
    if (["r","arrowright","right"].includes(key)) return ["r"];
    if (["undo","z"].includes(key)) return ["undo"];
    if (["restart","reset"].includes(key)) return ["restart"];
    if (/^(?:[udlr]+|episode\s+\d+|new\s+\d+)$/.test(key)) return [key];
    return [];
  }
  if (!["burrow","colony","orbit"].includes(id)) return [token];
  if (key === "reset" || key === "r") return [event("Reset")];
  return id === "orbit" ? orbit(key,records) : move(id,key,records);
}

export const CHIP8_MAX_ROM_BYTES = 3584;

/** Preserve the base debugger command. Extended ROMs must explicitly select their profile. */
export function validateChip8RomHex(raw, profile = "chip8") {
  if (!["chip8", "superchip", "xochip"].includes(profile)) {
    return { ok: false, error: "Select a supported CHIP-8 profile." };
  }
  if (typeof raw !== "string") {
    return { ok: false, error: "Enter ROM hex bytes before loading (for example: 00E06004610EA212D014)." };
  }
  const compact = raw.replace(/\s+/g, "");
  if (!compact.length) {
    return { ok: false, error: "Enter ROM hex bytes before loading (for example: 00E06004610EA212D014)." };
  }
  if (/[^0-9a-fA-F]/.test(compact)) {
    return { ok: false, error: "ROM hex may only contain hexadecimal digits (0-9, A-F) and whitespace." };
  }
  if (compact.length % 2 !== 0) {
    return { ok: false, error: "ROM hex must have an even number of digits (2 hex digits per byte)." };
  }
  const bytes = compact.length / 2;
  const limit = profile === "xochip" ? 65024 : CHIP8_MAX_ROM_BYTES;
  if (bytes > limit) {
    const name = profile === "chip8" ? "base CHIP-8" : profile;
    return { ok: false, error: `ROM is ${bytes} bytes; maximum ${name} ROM size is ${limit} bytes.` };
  }
  const hex = compact.toUpperCase();
  const command = profile === "chip8" ? "load " + hex : JSON.stringify({ kind: "LoadHex", profile, hex });
  return { ok: true, hex, bytes, command };
}

/** Format an accessible CHIP-8 VM state summary from the guest's records(). */
export function formatChip8StateSummary(records) {
  const rec = records && typeof records === "object" ? records : {};
  const pc = typeof rec.pc === "number" && Number.isFinite(rec.pc)
    ? "0x" + Math.max(0, Math.trunc(rec.pc)).toString(16).toUpperCase().padStart(4, "0")
    : "?";
  const num = value => (typeof value === "number" && Number.isFinite(value) ? String(Math.trunc(value)) : "?");
  const err = typeof rec.error === "string" ? rec.error.trim() : "";
  const status = rec.halted === true
    ? (err ? `Halted (${err})` : "Halted")
    : (err ? `Error: ${err}` : "Running");
  return `PC ${pc} · Cycles ${num(rec.cycles)} · DT ${num(rec.dt)} · ST ${num(rec.st)} · SP ${num(rec.sp)} · ${status}`;
}
