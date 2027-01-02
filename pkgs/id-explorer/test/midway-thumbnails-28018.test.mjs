import test from "node:test";
import assert from "node:assert/strict";
import { register } from "node:module";
import { fileURLToPath, pathToFileURL } from "node:url";
import path from "node:path";

const here = path.dirname(fileURLToPath(import.meta.url));
const webDir = path.resolve(here, "../../id/examples/roc-web-wasm/web");
const realMidwayUrl = pathToFileURL(path.join(webDir, "midway.mjs")).href;
const stagedWebModules = ["midway.mjs", "runtime.mjs", "renderer.mjs", "live-session.mjs", "run-replay.mjs"];
const stagedUrls = Object.fromEntries(
  stagedWebModules.map(name => [name, pathToFileURL(path.join(webDir, name)).href]),
);

// Map staged runtime imports (`player/{midway,runtime,...}.mjs`) to the source modules for gallery testing.
register(
  `data:text/javascript,${encodeURIComponent(`
    const staged = ${JSON.stringify(stagedUrls)};
    export async function resolve(specifier, context, nextResolve) {
      const base = specifier.split("/").pop();
      if (Object.hasOwn(staged, base) && (specifier === "./" + base || specifier === "../" + base || specifier.endsWith("/player/" + base))) {
        return { url: staged[base], shortCircuit: true };
      }
      return nextResolve(specifier, context);
    }
  `)}`,
  import.meta.url,
);

const { midway } = await import(realMidwayUrl);
const { draw: drawBoards } = await import("../player/club/boards.mjs");
const { draw: drawPlayhouse } = await import("../player/club/playhouse.mjs");
const { extractTextGrid } = await import("../player/club/grid-canvas.mjs");
const { wireBoard } = await import("../player/club/tap.mjs");
const { thumbnail } = await import("../player/club/gallery.mjs");
const { clubBoard } = await import("../player/club/view.mjs");

function makeRecorder(canvas = null) {
  const calls = [];
  const labels = [];
  const colors = new Set();
  let depth = 0;
  const c = {
    canvas,
    lineCap: "butt",
    lineWidth: 1,
    font: "",
    textAlign: "left",
    textBaseline: "alphabetic",
    save() { depth++; },
    restore() { if (depth > 0) depth--; },
    set fillStyle(v) { if (typeof v === "string") colors.add(v); },
    set strokeStyle(v) { if (typeof v === "string") colors.add(v); },
    setLineDash() {},
    setTransform() {},
    createRadialGradient() { return this.createLinearGradient(); },
    createLinearGradient() {
      return { addColorStop(_, col) { if (typeof col === "string") colors.add(col); } };
    },
    fillText(text, ...args) {
      labels.push(String(text));
      calls.push(["fillText", text, ...args]);
    },
    drawImage(src, ...args) {
      calls.push(["drawImage", src?.width ?? 0, src?.height ?? 0, ...args]);
    },
  };
  for (const name of [
    "translate", "scale", "rotate", "beginPath", "lineTo", "moveTo", "closePath",
    "roundRect", "rect", "fillRect", "strokeRect", "clearRect", "ellipse", "arc", "arcTo",
    "bezierCurveTo", "stroke", "fill", "quadraticCurveTo",
  ]) {
    c[name] = (...args) => calls.push([name, ...args]);
  }
  return { c, calls, labels, colors, balanced: () => assert.equal(depth, 0) };
}

function makeMockEl(tag) {
  const listeners = new Map();
  const attrs = new Map();
  const classes = new Set();
  const children = [];
  const rec = tag === "canvas" ? makeRecorder(null) : null;
  const el = {
    tagName: tag.toUpperCase(),
    className: "",
    style: {},
    dataset: {},
    width: 0,
    height: 0,
    textContent: "",
    isConnected: false,
    midwayFigures: [],
    classList: {
      add: (...xs) => xs.forEach(x => classes.add(x)),
      contains: x => classes.has(x),
    },
    setAttribute: (k, v) => attrs.set(k, String(v)),
    getAttribute: k => attrs.get(k) ?? null,
    addEventListener: (ev, fn) => {
      if (!listeners.has(ev)) listeners.set(ev, []);
      listeners.get(ev).push(fn);
    },
    removeEventListener: (ev, fn) => {
      const list = listeners.get(ev) || [];
      listeners.set(ev, list.filter(x => x !== fn));
    },
    dispatchEvent: (ev) => {
      for (const fn of listeners.get(ev.type) || []) fn(ev);
    },
    getBoundingClientRect: () => ({ left: 0, top: 0, width: 480, height: 288 }),
    closest: () => ({ textContent: el.textContent }),
    append: (...nodes) => children.push(...nodes),
    replaceChildren: (...nodes) => {
      children.length = 0;
      children.push(...nodes);
    },
    querySelector: (sel) => {
      if (sel === "canvas") {
        for (const ch of children) {
          if (ch?.tagName === "CANVAS") return ch;
          const nested = ch?.querySelector?.("canvas");
          if (nested) return nested;
        }
      }
      return null;
    },
    getContext: () => rec?.c ?? null,
    _rec: rec,
    _children: children,
  };
  if (rec) rec.c.canvas = el;
  return el;
}

const sampleTwelveBridges = [
  "TWELVE BRIDGES  Hotseat  A to cross",
  " A-[r]-o- g -o",
  " g     t     r ",
  " o- t -o- r -o",
  " r     g     t ",
  " o- g -o- t -B",
  "Bridges left 12  Draws 1",
  "A drew red: cross a red bridge.",
  "A/D pick bridge  X cross  Bridges burn after crossing.",
].join("\n");

const sampleBinairo = [
  "BINAIRO  Normal  0 pts",
  "(0)(0)[.] 1  .  .  !",
  " .  1 (0) .  1  . ",
  "(1) .  . (0)(0) 1 ",
  " . (0) 1  .  .  0 ",
  " .  .  .  1 (1) . ",
  " 0  .  1  .  . (0)",
  "   !              ",
  "Blank 24  Marks 0",
].join("\n");

const sampleMinesweeper = [
  "MINE SWEEP  Normal  0 pts",
  "># # # # # #",
  " # # F # # #",
  " # 1 . . 1 #",
  " # 1 . . 1 #",
  " # # # # # #",
  "Mines 5",
].join("\n");

const sampleArtillery = [
  "ARTILLERY DUEL  Normal  Volley 1 of 6  Wind calm",
  "                    ",
  "        . .         ",
  "      .     .       ",
  " P            C     ",
  "####        #####   ",
  "Angle 45 deg  Power 20",
].join("\n");

const sampleElevator = [
  "ELEVATOR DISPATCH  Normal  tick 0  0 pts",
  " 4 | | | |  2 waiting",
  " 3 |E| | |",
  " 2 | | | |  1 waiting",
  " 1 | |E| |",
  " 0 | | |E|",
  "Delivered 0 of 10",
].join("\n");

const sampleFishTank = [
  "FISH TANK  Normal  day 1 of 8  tick 0  600 pts",
  "Fish 6  Born 0  Lost 0  Dirt 0%  Water changes 3  Food 0",
  "   v      ",
  "|  >   <  |",
  "|    *    |",
  "|  }   >  |",
  "|__1___2__|",
  "Feed with F, plant with G, then P starts the clock.",
].join("\n");

const samplePokerDice = [
  "POKER DICE  1/8",
  "P1 0   C2 0   C3 0   C4 0",
  "Dice  1 4 4 6 2",
  "Holds  . H H . .",
  "Die  3   Rolls  1/3",
  "One pair +20   F stand",
  "Roll again or hold dice.",
  "A/D die  Z hold  X re-roll",
  "P1 to play  /  B auto",
].join("\n");

const sampleMirrorMarket = [
  "MIRROR MARKET  Normal  0 pts",
  "North     >A  <B  >C  <D  >E",
  "Mirror    <E  >D  <C  >B  <A",
  "Yours     >A  >D  <C  <B  <E",
  "              ^^  --  **    ",
  "Match     ..  ok  ok  ..  ..",
  "Trades 1  Par 3  Matching 2 of 5",
].join("\n");

test("oracle: extractTextGrid handles 3x3 boards, adjacent binairo cells, and minesweeper while rejecting prose", () => {
  const tb = extractTextGrid("MAP\nA o o\no B o\no o o", null);
  assert.ok(tb);
  assert.equal(tb.rows.length, 3);
  assert.equal(tb.rows[0].length, 3);

  const tbMap = extractTextGrid(sampleTwelveBridges, null);
  assert.ok(tbMap);
  assert.equal(tbMap.rows.length, 5);

  const bin = extractTextGrid(sampleBinairo, null);
  assert.ok(bin);
  assert.equal(bin.rows.length, 6);
  assert.equal(bin.rows[0].length, 6);
  assert.equal(bin.rows[0][0], "(0)");
  assert.equal(bin.rows[0][1], "(0)");
  assert.equal(bin.rows[0][2], "[.]");
  assert.deepEqual(bin.cursor, [2, 0]);

  const mine = extractTextGrid(sampleMinesweeper, null);
  assert.ok(mine);
  assert.equal(mine.rows.length, 5);
  assert.equal(mine.rows[0].length, 6);
  assert.deepEqual(mine.cursor, [0, 0]);

  const prose = "Tempo: 120 BPM\nStatus: ready\nScore: 100\nLevel: 1";
  assert.equal(extractTextGrid(prose, null), null);
});

test("oracle: twelve-bridges renders archipelago board and emits bridge/island figures", () => {
  const canvas = makeMockEl("canvas");
  const lines = sampleTwelveBridges.split("\n");
  const region = drawBoards(canvas._rec.c, "twelve-bridges", lines);
  assert.deepEqual(region, [1, 5]);
  canvas._rec.balanced();
  const islands = canvas.midwayFigures.filter(f => f.kind === "island");
  const bridges = canvas.midwayFigures.filter(f => f.kind === "bridge");
  assert.equal(islands.length, 9);
  assert.equal(bridges.length, 12);
  assert.equal(bridges.filter(b => b.selected).length, 1);
  assert.equal(bridges.find(b => b.selected).value, "0:r");
});

test("oracle: playhouse renders poker-dice, binairo, minesweeper, artillery-wind, elevator-dispatch, fish-tank-sim, and mirror-market", () => {
  const cases = [
    ["poker-dice", samplePokerDice, [2, 4], "die", 5],
    ["binairo", sampleBinairo, [1, 6], "cell", 36],
    ["minesweeper", sampleMinesweeper, [1, 5], "cell", 30],
    ["artillery-wind", sampleArtillery, [1, 5], "cell", 100],
    ["elevator-dispatch", sampleElevator, [1, 5], "cell", 20],
    ["fish-tank-sim", sampleFishTank, [3, 6], "cell", 36],
    ["mirror-market", sampleMirrorMarket, [1, 5], "stall", 5],
  ];
  for (const [id, text, expectedRegion, figKind, minFigs] of cases) {
    const canvas = makeMockEl("canvas");
    const region = drawPlayhouse(canvas._rec.c, id, text.split("\n"), { tiles: "dusk" });
    assert.deepEqual(region, expectedRegion, `${id} region`);
    canvas._rec.balanced();
    const figs = canvas.midwayFigures.filter(f => f.kind === figKind);
    assert.equal(figs.length, minFigs, `${id} ${figKind} figure count`);
  }
});

test("oracle: tap.mjs dispatches direct clicks for twelve-bridges, poker-dice, binairo, minesweeper, and mirror-market", () => {
  // twelve-bridges: click selected bridge -> "x"; click adjacent legal red bridge -> "dx"
  {
    const canvas = makeMockEl("canvas");
    drawBoards(canvas._rec.c, "twelve-bridges", sampleTwelveBridges.split("\n"));
    const sent = [];
    const dispose = wireBoard(canvas, "twelve-bridges", () => sampleTwelveBridges, k => sent.push(k));
    const sel = canvas.midwayFigures.find(f => f.kind === "bridge" && f.selected);
    const other = canvas.midwayFigures.find(f => f.kind === "bridge" && f.value === "6:g");
    canvas.dispatchEvent({ type: "click", clientX: sel.x, clientY: sel.y });
    assert.deepEqual(sent, ["x"]);
    sent.length = 0;
    // Wild draw lets player tap any bridge touching A (e.g. 6:g)
    const wildView = sampleTwelveBridges.replace("A drew red: cross a red bridge.", "A drew red, but has no red bridge: cross any bridge.");
    wireBoard(canvas, "twelve-bridges", () => wildView, k => sent.push(k));
    canvas.dispatchEvent({ type: "click", clientX: other.x, clientY: other.y });
    assert.deepEqual(sent, ["d", "x"]);
    dispose();
  }

  // poker-dice: click die 5 (cursor on die 3) -> "dd" + "z"
  {
    const canvas = makeMockEl("canvas");
    drawPlayhouse(canvas._rec.c, "poker-dice", samplePokerDice.split("\n"));
    const sent = [];
    wireBoard(canvas, "poker-dice", () => samplePokerDice, k => sent.push(k));
    const die5 = canvas.midwayFigures.filter(f => f.kind === "die")[4];
    canvas.dispatchEvent({ type: "click", clientX: die5.x, clientY: die5.y });
    assert.deepEqual(sent, ["dd", "z"]);
  }

  // binairo: cursor at (2,0); click (0,1) -> "aas" + "x"
  {
    const canvas = makeMockEl("canvas");
    drawPlayhouse(canvas._rec.c, "binairo", sampleBinairo.split("\n"));
    const sent = [];
    wireBoard(canvas, "binairo", () => sampleBinairo, k => sent.push(k));
    const target = canvas.midwayFigures.find(f => f.kind === "cell" && f.value === "0,1");
    canvas.dispatchEvent({ type: "click", clientX: target.x, clientY: target.y });
    assert.deepEqual(sent, ["aas", "x"]);
  }

  // minesweeper: cursor at (0,0); click (2,1) -> "dds" + "x"
  {
    const canvas = makeMockEl("canvas");
    drawPlayhouse(canvas._rec.c, "minesweeper", sampleMinesweeper.split("\n"));
    const sent = [];
    wireBoard(canvas, "minesweeper", () => sampleMinesweeper, k => sent.push(k));
    const target = canvas.midwayFigures.find(f => f.kind === "cell" && f.value === "2,1");
    canvas.dispatchEvent({ type: "click", clientX: target.x, clientY: target.y });
    assert.deepEqual(sent, ["dds", "x"]);
  }

  // mirror-market: cursor on stall 1; click stall 3 -> "dd" + "x"
  {
    const canvas = makeMockEl("canvas");
    drawPlayhouse(canvas._rec.c, "mirror-market", sampleMirrorMarket.split("\n"));
    const sent = [];
    wireBoard(canvas, "mirror-market", () => sampleMirrorMarket, k => sent.push(k));
    const stall3 = canvas.midwayFigures.find(f => f.kind === "stall" && f.value === "3");
    canvas.dispatchEvent({ type: "click", clientX: stall3.x, clientY: stall3.y });
    assert.deepEqual(sent, ["dd", "x"]);
  }
});

test("oracle: gallery.thumbnail produces a drawn canvas for every Midway entry (with and without opening)", t => {
  const prevDoc = globalThis.document;
  const canvases = [];
  const warnings = t.mock.method(console, "warn", () => {});
  globalThis.document = {
    createElement(tag) {
      const el = makeMockEl(tag);
      if (tag === "canvas") canvases.push(el);
      return el;
    },
  };
  try {
    // These renderers consume fixed-width rows. A four-line generic
    // opening used to throw during rendering and silently use a cover.
    const field = (title, height, status) =>
      [title, ...Array.from({ length: height }, (_, i) => String(i + 1).padStart(2, "0") + " .".repeat(17)), status].join("\n");
    const sampleOpenings = {
      "crank-castle": ["CRANK CASTLE", "2 turns", "", "  o           @", "", "", "  =             ="].join("\n"),
      "pebble-sow": "PEBBLE SOW\nP1 0  P2 0\n    4   4   4   4   4   4\n    4   4   4   4   4   4",
      "fleet-five": "FLEET FIVE\nRoll 1\n[1] 2 3 4 5\nHold\n+ - + - +",
      "orchard-eights": "ORCHARD EIGHTS\nTop 4H  Suit H  Wild 8\nFox 5  Stock 41\n5H 8C\n2D 3S\nAS",
      "pyramid-sun": "PYRAMID SUN\nAS 2H\n3C\n4H 5C\n6H 7D 8C\n9D TH JS QH",
      "velvet-twenty-one": "VELVET TWENTY ONE\nDealer 10\nTH ??\nPlayer 15\n8C 7H",
      "twin-banco": "TWIN BANCO\nPlayer 6\n2C 4H\nBank 7\n2H 5C\nTrail PBB\n\nBet Player",
      "gilded-draw": "GILDED DRAW\nAS 3H 4D 6C 7H\n- - - - -\n^\nHigh card",
      "moon-wheel": "MOON WHEEL\nLast 7 red\nStake 1\nRed\nTrack 7 21 30",
      "morris-mill": field("MORRIS MILL", 6, "Place"),
      "lantern-boxes": field("LANTERN BOXES", 5, "Move"),
      "crown-crossing": field("CROWN CROSSING", 4, "Move"),
      "honey-run": field("HONEY RUN", 7, "Play"),
      "rain-diver": field("RAIN DIVER", 9, "Flood in 24"),
      "pinwheel-pier": field("PINWHEEL PIER", 9, "ready"),
      "twelve-bridges": sampleTwelveBridges,
      binairo: sampleBinairo,
      minesweeper: sampleMinesweeper,
      "artillery-wind": sampleArtillery,
      "elevator-dispatch": sampleElevator,
      "fish-tank-sim": sampleFishTank,
      "poker-dice": samplePokerDice,
      "mirror-market": sampleMirrorMarket,
      "lunar-lander": "LUNAR LANDER  Stage 1/3  SCORE 0\nAltitude 100 m\nFuel 50\nMain engine OFF",
    };
    assert.ok(midway.size >= 90, `expected >= 90 midway entries, got ${midway.size}`);
    for (const [id, game] of midway) {
      const opening = sampleOpenings[id] ?? `${game.name.toUpperCase()}\n####\n#..#\n####`;
      canvases.length = 0;
      const withOpening = thumbnail(id, game, opening, 240);
      const c1 = withOpening.querySelector("canvas");
      assert.ok(c1, `${id} with opening must produce a canvas`);
      assert.ok(c1._rec.calls.length > 0, `${id} with opening canvas must draw`);

      if (id === "crank-castle") {
        const scene = canvases.find(el => el._rec.calls.some(([name]) => name === "rotate"));
        assert.ok(scene, "draw the belfry wheels");
        const angles = scene._rec.calls.filter(([name]) => name === "rotate").map(([, angle]) => angle);
        assert.ok(angles.every(Number.isFinite) && angles.includes(0.3) && angles.includes(Math.PI / 6));
        scene._rec.balanced();
        assert.ok(c1._rec.calls.some(([name]) => name === "drawImage"), "copy the scene onto the cover");
      }
      const withoutOpening = thumbnail(id, game, undefined, 240);
      const c2 = withoutOpening.querySelector("canvas");
      assert.ok(c2, `${id} without opening must produce a fallback canvas`);
      assert.ok(c2._rec.calls.length > 0, `${id} without opening canvas must draw`);
    }
    assert.deepEqual(warnings.mock.calls.map(call => call.arguments.map(String)), [],
      "a renderer threw before the cover fallback");
  } finally {
    globalThis.document = prevDoc;
  }
});


test("Morris labelled and legacy rows retain exact cursor and board hit coordinates", () => {
  const bare = ["MORRIS MILL  A to play","Turns 0/30","[.]-- . -- . ","    |"," . -- . -- . ","    |"," . -- . -- . "];
  const labelled = bare.map((line,i)=>[2,4,6].includes(i)?"abc"[(i-2)/2]+"  "+line:line);
  for(const lines of [bare,labelled]) {
    const canvas=makeMockEl("canvas");
    assert.deepEqual(drawBoards(canvas._rec.c,"morris-mill",lines),[2,6]);
    const stones=canvas.midwayFigures.filter(f=>f.kind==="stone");
    assert.equal(stones.length,9);
    assert.deepEqual(stones.filter(f=>f.selected).map(f=>[f.x,f.y,f.value]),[[137,47,"."]]);
    assert.ok(stones.every(f=>f.value==="."));
    const sent=[];
    wireBoard(canvas,"morris-mill",()=>lines.join("\n"),keys=>sent.push(keys));
    canvas.dispatchEvent({type:"click",clientX:12,clientY:14});
    assert.deepEqual(sent,[]);
    canvas.dispatchEvent({type:"click",clientX:240,clientY:136});
    assert.deepEqual(sent,["ds","x"]);
  }
  const malformed=makeMockEl("canvas");
  assert.equal(drawBoards(malformed._rec.c,"morris-mill",["MORRIS MILL","Turns","a  ???"]),false);
  assert.deepEqual(malformed.midwayFigures,[]);
});

test("Lantern Boxes parses every guest preset with exact edge order and safe tap paths", () => {
  for(const posts of [3,4,5]) {
    const dim=posts-1, count=2*posts*dim;
    let n=0;
    const glyphs=[];
    function edge(horizontal) {
      const i=n++, cell=i===0?"[.]":i===1?(horizontal?"-A-":"|A|"):i===2?"(?)":" . ";
      glyphs.push(cell[1]); return cell;
    }
    const body=Array.from({length:2*dim+1},(_,r)=>{
      const horizontal=r%2===0;
      let line=horizontal?" + ":edge(false);
      for(let k=0;k<dim;k++) line+=horizontal?edge(true)+" + ":" . "+edge(false);
      return line+" | sidebar";
    });
    const lines=["LANTERN BOXES ["+posts+"x"+posts+" PvP]   A to play","GOAL: claim more","A 0 B 0","------",...body,"------","Buttons: [place]"];
    const canvas=makeMockEl("canvas");
    assert.deepEqual(drawBoards(canvas._rec.c,"lantern-boxes",lines),[4,4+2*dim]);
    const edges=canvas.midwayFigures.filter(f=>f.kind==="edge");
    assert.equal(edges.length,count);
    assert.deepEqual(edges.map(f=>f.value),glyphs);
    assert.deepEqual(edges.filter(f=>f.selected),[edges[0]]);
    assert.equal(canvas.midwayFigures.filter(f=>f.kind==="lamp").length,dim*dim);
    assert.ok(edges.every(f=>Number.isFinite(f.x)&&Number.isFinite(f.y)&&f.w>0&&f.h>0));
    canvas._rec.balanced();
    const sent=[];
    wireBoard(canvas,"lantern-boxes",()=>lines.join("\n"),keys=>sent.push(keys));
    const tap=f=>canvas.dispatchEvent({type:"click",clientX:f.x,clientY:f.y});
    tap({x:110,y:34}); tap(edges[1]); tap({x:12,y:14});
    assert.deepEqual(sent,[]);
    tap(edges.at(-1));
    assert.deepEqual(sent,["a","x"],"cyclic navigation never exceeds paired pad limit");
    const malformed=makeMockEl("canvas");
    const bad=lines.slice(); bad[4]=bad[4].replace("[.]","???");
    assert.equal(drawBoards(malformed._rec.c,"lantern-boxes",bad),false);
    assert.deepEqual(malformed.midwayFigures,[]);
  }
});


test("Fleet Five illustrated canvas retains the entire visible tactical text and falls back on help",()=>{
  const box=s=>"| "+s.padEnd(74)+" |";
  const row=(left,right)=>box(left.padEnd(36)+" | "+right+" | fleet");
  const lines=["+----+",box("FLEET FIVE [HARBOR] Seed 0 Cargo 0/14"),
    box("GOAL: Bank 14 cargo"),"+----+",box("Voy 1/3 Petrel Roll 1/3"),box("Rival 2"),"+----+",
    row(" D1     D2     D3     D4     D5","ROLES      "),
    row(".---.  .---.  .---.  .---.  .---.","[-] Ship  6 "),
    row(["[|2|]"," |5| "," |3| "," |5| "," |5| "].join("  "),"[+] Capt  5 "),
    row("'---'  '---'  '---'  '---'  '---'","[-] Crew  4 "),
    row(Array(5).fill("  .  ").join("  "),"Cargo: 0    "),
    row("  ^                               ","Hold: 0/5   "),"+----+"];
  const original=lines.join("\n"), prevDoc=globalThis.document;
  globalThis.document={createElement:makeMockEl};
  try {
    const render=clubBoard("fleet-five",()=>{});
    const pre=makeMockEl("pre");pre.textContent=original;
    assert.equal(render(pre,"fleet-five","dice",true),true);
    assert.equal(pre._children.length,2);
    assert.ok(pre.querySelector("canvas")?.classList.contains("selectable"));
    assert.equal(pre._children[1],original,"full original tactical dashboard remains visible");
    const textOnly=makeMockEl("pre");textOnly.textContent=original;
    assert.equal(render(textOnly,"fleet-five","dice",false),true);
    assert.equal(textOnly._children.length,0);
    assert.equal(textOnly.textContent,original);
    const help=makeMockEl("pre");help.textContent=box("FLEET FIVE - HELP");
    assert.equal(render(help,"fleet-five","dice",true),false);
    assert.equal(help._children.length,0);
  } finally {globalThis.document=prevDoc;}
});
