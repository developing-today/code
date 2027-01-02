// Universal HiDPI 2D canvas renderer for grid/track games not covered by clubBoard or tiles.
// Handles `slipstream-sleds` with a bespoke track canvas and extracts rectangular ASCII/JSON grids
// for other playable puzzle/strategy boards while preserving accessible text fallback.
import {
  resolveCliGameType,
  resolveCliSprite,
  drawPixelSprite,
  resolveCliRenderTier,
  resolveCliAssetSource,
  resolveCliUnicodeTile,
} from "./cli-sprites.mjs";

const INK = "#0b1530";
const SURFACE = "#122142";
const BORDER = "#2c4676";
const IVORY = "#fff4cc";
const MUTED = "#9eb5d9";
const SKY = "#68dffa";
const MINT = "#62ffce";
const GOLD = "#ffce61";
const CORAL = "#ff725c";
const LILAC = "#d39aff";

const SKIP_APPS = new Set([
  "bill-split", "drive-time", "focus-blocks", "floor-pack", "paint-plan", "power-cost",
  "print-fit", "reading-pace", "sale-price", "savings-goal", "shift-hours", "trip-cost",
  "unit-price", "notebook", "checklist", "cloud", "vault", "irc", "forums",
  "launchpad", "chip8", "calendar", "timer", "pomodoro", "countdown", "stopwatch",
  "rhythm-lanes", "metronome-tap-tempo",
]);

// Use exact guest dimensions: river rows contain no wall markers and
// tunnel rows can consist entirely of open spaces. Preserve every cell.
export function arcadeGrid(id,text) {
  const spec=new Map([
    ["river-crossing",[1,11,9,"Y"]],
    ["tunnel-digger",[1,16,12,"@"]],
    ["chomper-maze",[2,7,7,"@"]],
  ]).get(id);
  if(!spec)return null;
  const [startLine,w,h,hero]=spec;
  const rows=String(text).replaceAll("\r","").split("\n").slice(startLine,startLine+h).map(line=>[...line]);
  if(rows.length!==h || !rows.every(row=>row.length===w))return null;
  const py=rows.findIndex(row=>row.includes(hero));
  if(py<0 && !rows.some(row=>row.includes("X")))return null;
  return {rows,startLine,endLine:startLine+h-1,hero:[rows[py]?.indexOf(hero)??-1,py]};
}

export function arcadeTap(id,[px,py],x,y) {
  if(px<0 || py<0)return "";
  const dx=x-px,dy=y-py;
  if(!dx && !dy)return id==="tunnel-digger"?"pump":id==="chomper-maze"?"wait":"";
  if(Math.abs(dx)>=Math.abs(dy))return dx>0?"d":"a";
  return dy>0?"s":"w";
}

function drawArcade(ctx,id,grid,zones,records) {
  const {rows,hero}=grid;
  const cell=Math.floor(Math.min(464/rows[0].length,280/rows.length));
  const left=(480-cell*rows[0].length)/2,top=(288-cell*rows.length)/2;
  ctx.fillStyle=INK;
  ctx.fillRect(0,0,480,288);
  rows.forEach((row,r)=>row.forEach((token,c)=>{
    const x=left+cell*c,y=top+cell*r;
    const box=(color,u,v,w,h)=>{
      ctx.fillStyle=color;
      ctx.fillRect(x+u*cell/10,y+v*cell/10,w*cell/10,h*cell/10);
    };
    const eye=(color,accent)=>{
      box(color,2,2,6,6); box(color,1,4,8,3);
      box(INK,2,4,6,2); box(accent,3,4,1,1); box(accent,6,4,1,1);
      box(color,2,8,2,1); box(color,6,8,2,1);
    };
    if(id==="river-crossing"){
      const bank=r===0||r===4||r===8;
      box(bank?"#265339":r<4?"#125282":"#263245",0,0,10,10);
      if (token==="~") {box("#2677a5",1,r+2,4,.5);box("#3c9ec1",6,7,2,.5);}
      if (token===".") box("#d5c895",1,0,4,.45);
      if (token==="C") {
        box(INK,1,1,7,8);box(r===6?GOLD:CORAL,0,2,10,6);
        box(SURFACE,2,3,6,4);box(SKY,r===6?6:2,3,2,4);
      }
      if (token==="=") {box("#874232",0,2,10,6);box("#d78749",0,2,10,2);box("#bd6739",2,5,6,1);}
      if (token==="o") {box(MINT,1,2,8,6);box("#147957",2,1,6,8);box("#65b871",3,3,4,4);}
      if (token==="#") {box("#387241",0,2,10,7);box("#67a554",2,1,5,2);}
      if (token==="_"||token==="!") {box(GOLD,0,0,10,9);box("#18363f",1,1,8,8);}
      if (token==="!") {box(IVORY,2,3,6,2);box(GOLD,4,2,2,5);}
      if (token==="Y"||token==="@") {eye(token==="Y"?MINT:"#80b259",IVORY);box(IVORY,3,1,1,2);box(IVORY,6,1,1,2);}
    } else if (id==="tunnel-digger"){
      if(token==="#") {box(r%2?"#824735":"#73412e",0,0,10,10);box("#ac6642",c%4,2,3,1);box("#542d27",5,7,2,1);}
      if(token==="a"||token==="A"){box(token==="A"?GOLD:CORAL,1,3,8,5);box("#c74b4a",2,8,6,1);box(MINT,5,1,3,2);box(IVORY,2,4,2,1);}
      if(token==="@"){
        eye(SKY,IVORY);box(GOLD,1,2,8,2);box(GOLD,3,1,4,1);
        const [u,v]=[[4,0],[0,4],[4,8],[8,4]][records?.digger?.[2]??2];
        box(IVORY,u,v,2,2);
      }
      if("e123".includes(token)){eye(LILAC,IVORY);for(let i=0;i<Number(token);i++)box(GOLD,1+i*3,0,2,1);}
    } else {
      if(token==="#"){box("#314875",.3,.3,9.4,9.4);box("#658fbe",.3,.3,9.4,1);box("#1c2d56",2,3,6,5);}
      if(token===".")box(IVORY,4.25,4.25,1.5,1.5);
      if(token==="O"){box(LILAC,2,2,6,6);box(IVORY,4,4,2,2);}
      if(token==="@"){eye(MINT,IVORY);box(GOLD,4,0,2,3);}
      if("GgX".includes(token)){eye(token==="g"?SKY:CORAL,IVORY);box(IVORY,1,1,2,2);box(IVORY,7,1,2,2);}
    }
    zones.push([x,y,cell,cell,()=>arcadeTap(id,hero,c,r)]);
  }));
}

function roundRect(ctx, x, y, w, h, r) {
  const rw = Math.max(0, Number.isFinite(w) ? w : 0);
  const rh = Math.max(0, Number.isFinite(h) ? h : 0);
  const rr = Math.max(0, Math.min(Number.isFinite(r) ? r : 0, rw / 2, rh / 2));
  ctx.beginPath();
  if (typeof ctx.roundRect === "function") {
    ctx.roundRect(x, y, rw, rh, rr);
  } else {
    ctx.moveTo(x + rr, y);
    ctx.lineTo(x + rw - rr, y);
    ctx.quadraticCurveTo(x + rw, y, x + rw, y + rr);
    ctx.lineTo(x + rw, y + rh - rr);
    ctx.quadraticCurveTo(x + rw, y + rh, x + rw - rr, y + rh);
    ctx.lineTo(x + rr, y + rh);
    ctx.quadraticCurveTo(x, y + rh, x, y + rh - rr);
    ctx.lineTo(x, y + rr);
    ctx.quadraticCurveTo(x, y, x + rr, y);
    ctx.closePath();
  }
}

function safeStr(v) {
  if (typeof v === "string") return v;
  if (v === null || v === undefined || typeof v === "symbol") return "";
  try { return String(v); } catch { return ""; }
}

export function unwrapScreenText(text) {
  const raw = safeStr(text);
  if (raw.trimStart().startsWith("{")) {
    try {
      const doc = JSON.parse(raw);
      if (doc && doc.kind === "screen" && Array.isArray(doc.rows) &&
          doc.rows.length > 0 && doc.rows.every(r => typeof r === "string")) {
        return { text: doc.rows.join("\n"), rows: doc.rows, screen: doc };
      }
    } catch {
      // Malformed JSON: fall back safely to raw string without throwing.
    }
  }
  return { text: raw, rows: null, screen: null };
}

function extractDefenderGrid(lines) {
  let bestStart = -1, bestLen = 0;
  let curStart = -1, curLen = 0, curWidth = 0;
  for (let i = 0; i < lines.length; i++) {
    const m = /^\|([^|\n]{8,64})\|$/.exec(lines[i]);
    if (m && (curLen === 0 || Math.abs(m[1].length - curWidth) <= 1)) {
      if (curLen === 0) { curStart = i; curWidth = m[1].length; }
      curLen++;
    } else {
      if (curLen >= 4 && curLen > bestLen) { bestStart = curStart; bestLen = curLen; }
      curStart = m ? i : -1;
      curLen = m ? 1 : 0;
      curWidth = m ? m[1].length : 0;
    }
  }
  if (curLen >= 4 && curLen > bestLen) { bestStart = curStart; bestLen = curLen; }
  if (bestStart < 0 || bestLen < 4) return null;
  const bodies = lines.slice(bestStart, bestStart + bestLen).map(l => l.slice(1, -1));
  const width = Math.max(...bodies.map(b => b.length));
  const rows = bodies.map(b => [...b.padEnd(width, " ")]);
  const radarLine = bestStart > 0 ? lines[bestStart - 1] : "";
  const radarMatch = /^\[([^\]]{8,64})\]$/.exec(radarLine);
  return {
    startLine: bestStart,
    endLine: bestStart + bestLen - 1,
    rows,
    cursor: null,
    radar: radarMatch ? radarMatch[1] : null,
  };
}

function extractSonarHuntGrid(lines) {
  const rowRe = /^\s*(\d{1,2})\s+([^\s](?:\s+[^\s]){3,})\s*$/;
  const tokenRe = /^[~^S+*!HWC.12D?]$/;
  let bestStart = -1, bestLen = 0;
  let curStart = -1, curLen = 0, curCols = 0;
  for (let i = 0; i < lines.length; i++) {
    const m = rowRe.exec(lines[i]);
    const toks = m ? m[2].trim().split(/\s+/) : null;
    const ok = Boolean(toks && toks.length >= 4 && toks.every(t => tokenRe.test(t)));
    if (ok && (curLen === 0 || toks.length === curCols)) {
      if (curLen === 0) { curStart = i; curCols = toks.length; }
      curLen++;
    } else {
      if (curLen >= 3 && curLen > bestLen) { bestStart = curStart; bestLen = curLen; }
      curStart = ok ? i : -1;
      curLen = ok ? 1 : 0;
      curCols = ok ? toks.length : 0;
    }
  }
  if (curLen >= 3 && curLen > bestLen) { bestStart = curStart; bestLen = curLen; }
  if (bestStart < 0 || bestLen < 3) return null;
  let cursor = null;
  const rows = lines.slice(bestStart, bestStart + bestLen).map((line, r) => {
    const m = rowRe.exec(line);
    const toks = m[2].trim().split(/\s+/);
    const cIdx = toks.indexOf("+");
    if (cIdx >= 0) cursor = [cIdx, r];
    return toks;
  });
  const hasHeader = bestStart > 0 && /^\s*A\s+B\s+C\b/.test(lines[bestStart - 1]);
  return {
    startLine: hasHeader ? bestStart - 1 : bestStart,
    endLine: bestStart + bestLen - 1,
    rows,
    cursor,
  };
}

function extractLunarLanderGrid(displayText, lines, records) {
  const stripIdx = lines.findIndex(l => /^\[([\^_=V]{11,35})\]$/.test(l.trim()));
  if (stripIdx < 0) return null;
  const strip = /^\[([\^_=V]{11,35})\]$/.exec(lines[stripIdx].trim())[1];
  const cols = strip.length;
  const rowCount = 10;

  const aglMatch = /Altitude\s+(-?\d+)\s+m/i.exec(displayText);
  const vyMatch = /Vertical\s+speed\s+(-?\d+)\s+m\/s/i.exec(displayText);
  const driftMatch = /Drift\s+(-?\d+)\s+m/i.exec(displayText);
  const tiltMatch = /Tilt\s+(-?\d+)/i.exec(displayText);
  const fuelMatch = /Fuel\s+(\d+)/i.exec(displayText);
  const agl = aglMatch ? Number(aglMatch[1]) : 60;
  const vy = vyMatch ? Number(vyMatch[1]) : 0;
  const angle = tiltMatch ? Number(tiltMatch[1]) : (records?.angle ?? 0);
  const fuel = fuelMatch ? Number(fuelMatch[1]) : Math.floor((records?.fuel_raw ?? 0) / 65536);
  const thrusting = /Main\s+engine\s+ON/i.test(displayText);
  const crashed = /Crashed!?/i.test(displayText) || records?.outcome === "crashed";

  const vIndex = strip.indexOf("V");
  const rawCx = driftMatch
    ? Number(driftMatch[1]) + Math.floor(cols / 2)
    : (vIndex >= 0 ? vIndex : Math.floor(cols / 2));
  const cx = Math.max(0, Math.min(cols - 1, rawCx));

  const rows = Array.from({ length: rowCount }, (_, r) =>
    Array.from({ length: cols }, (_, c) => (r < 8 && (r * 7 + c * 13) % 29 === 0 ? "." : " ")),
  );
  for (let c = 0; c < cols; c++) {
    const ch = strip[c];
    if (ch === "^") {
      rows[8][c] = "^";
      rows[9][c] = "#";
    } else if (ch === "=") {
      rows[9][c] = "=";
    } else if (ch === "_") {
      rows[9][c] = "_";
    } else {
      const prev = c > 0 ? strip[c - 1] : "";
      const next = c + 1 < cols ? strip[c + 1] : "";
      if (prev === "=" || next === "=") rows[9][c] = "=";
      else if (prev === "_" || next === "_") rows[9][c] = "_";
      else if (prev === "^" && next === "^") {
        rows[8][c] = "^";
        rows[9][c] = "#";
      } else {
        rows[9][c] = "_";
      }
    }
  }

  const maxY = rows[8][cx] === "^" ? 7 : 8;
  const clampedAgl = Math.max(0, Math.min(140, Number.isFinite(agl) ? agl : 60));
  const ly = Math.max(0, Math.min(maxY, Math.round((1 - clampedAgl / 140) * maxY)));
  rows[ly][cx] = crashed ? "X" : "@";
  if (thrusting && !crashed && ly + 1 <= maxY && (rows[ly + 1][cx] === " " || rows[ly + 1][cx] === ".")) {
    rows[ly + 1][cx] = "!";
  }

  return {
    startLine: stripIdx,
    endLine: stripIdx,
    rows,
    cursor: null,
    telemetry: { agl, vy, angle, fuel, thrusting, crashed },
  };
}

function extractTempestGrid(lines) {
  const rowRe = /^\s*(?:\d+|R):\s+(.+)$/;
  let bestStart = -1, bestLen = 0;
  let curStart = -1, curLen = 0, curCols = 0;
  for (let i = 0; i < lines.length; i++) {
    const m = rowRe.exec(lines[i]);
    const toks = m ? m[1].trim().split(/\s+/) : null;
    const ok = Boolean(toks && toks.length >= 3 && toks.every(t => t.length === 1));
    if (ok && (curLen === 0 || toks.length === curCols)) {
      if (curLen === 0) { curStart = i; curCols = toks.length; }
      curLen++;
    } else {
      if (curLen >= 3 && curLen > bestLen) { bestStart = curStart; bestLen = curLen; }
      curStart = ok ? i : -1;
      curLen = ok ? 1 : 0;
      curCols = ok ? toks.length : 0;
    }
  }
  if (curLen >= 3 && curLen > bestLen) { bestStart = curStart; bestLen = curLen; }
  if (bestStart < 0 || bestLen < 3) return null;
  const rows = lines.slice(bestStart, bestStart + bestLen).map(line =>
    rowRe.exec(line)[1].trim().split(/\s+/),
  );
  const tokenSet = new Set(rows.flat());
  if (tokenSet.size < 2) return null;
  const hasHeader = bestStart > 0 && /^\s+\d(?:\s+\d)+$/.test(lines[bestStart - 1]);
  return {
    startLine: hasHeader ? bestStart - 1 : bestStart,
    endLine: bestStart + bestLen - 1,
    rows,
    cursor: null,
  };
}

function extractCartRunnerGrid(lines) {
  const groundIdx = lines.findIndex(l => /^={4,}$/.test(l.trim()));
  if (groundIdx < 2) return null;
  let playStart = 0;
  while (playStart < groundIdx && /^(?:CART\b|HI\b|Controls:)/i.test(lines[playStart].trim())) {
    playStart++;
  }
  if (groundIdx - playStart < 2) playStart = Math.max(0, groundIdx - 2);
  let topContent = groundIdx;
  for (let i = playStart; i < groundIdx; i++) {
    if (lines[i].trim().length > 0) {
      topContent = i;
      break;
    }
  }
  let sliceStart = Math.max(playStart, Math.min(topContent, groundIdx - 8));
  if (groundIdx - sliceStart < 2) sliceStart = Math.max(0, groundIdx - 2);
  const slice = lines.slice(sliceStart, groundIdx + 1);
  if (slice.length < 3) return null;
  const width = Math.max(3, ...slice.map(r => r.length));
  const rows = slice.map(r => [...r.padEnd(width, " ")]);
  return {
    startLine: sliceStart,
    endLine: groundIdx,
    rows,
    cursor: null,
  };
}

function extractRogueFovGrid(lines) {
  const rowRe = /^[ #@.,>*$!?+^rgamW]{5,64}$/;
  let bestStart = -1, bestLen = 0;
  let curStart = -1, curLen = 0;
  const isCandidate = line => {
    const clean = line.replace(/\r$/, "");
    if (!rowRe.test(clean)) return false;
    if (clean.trim().length > 0 && !/[#@.,>*$!?+^]/.test(clean) && /[a-z]{3,}/i.test(clean)) return false;
    return true;
  };
  const commit = () => {
    if (curLen >= 3 && curLen > bestLen) {
      const joined = lines.slice(curStart, curStart + curLen).join("");
      const nonSpace = new Set([...joined].filter(ch => ch !== " "));
      if (joined.includes("#") && nonSpace.size >= 2) {
        bestStart = curStart;
        bestLen = curLen;
      }
    }
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].replace(/\r$/, "");
    if (isCandidate(line)) {
      if (curLen === 0) curStart = i;
      curLen++;
    } else {
      commit();
      curStart = -1;
      curLen = 0;
    }
  }
  commit();
  if (bestStart < 0 || bestLen < 3) return null;
  const slice = lines.slice(bestStart, bestStart + bestLen).map(r => r.replace(/\r$/, ""));
  const width = Math.max(5, ...slice.map(r => r.length));
  const rows = slice.map(r => [...r.padEnd(width, " ")]);
  const tokenSet = new Set(rows.flat().map(t => t.trim()).filter(Boolean));
  if (tokenSet.size < 2) return null;
  return {
    startLine: bestStart,
    endLine: bestStart + bestLen - 1,
    rows,
    cursor: null,
  };
}

function extractSokobanGrid(lines) {
  const rowRe = /^[ #@+$*.]{3,64}$/;
  let bestStart = -1, bestLen = 0;
  let curStart = -1, curLen = 0;
  const commit = () => {
    if (curLen >= 3 && curLen > bestLen) {
      const joined = lines.slice(curStart, curStart + curLen).join("");
      const nonSpace = new Set([...joined].filter(ch => ch !== " "));
      if (joined.includes("#") && nonSpace.size >= 2) {
        bestStart = curStart;
        bestLen = curLen;
      }
    }
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i].replace(/\r$/, "");
    if (rowRe.test(line) && line.trim().length >= 2) {
      if (curLen === 0) curStart = i;
      curLen++;
    } else {
      commit();
      curStart = -1;
      curLen = 0;
    }
  }
  commit();
  if (bestStart < 0 || bestLen < 3) return null;
  const slice = lines.slice(bestStart, bestStart + bestLen).map(r => r.replace(/\r$/, ""));
  const width = Math.max(3, ...slice.map(r => r.length));
  const rows = slice.map(r => [...r.padEnd(width, " ")]);
  const tokenSet = new Set(rows.flat().map(t => t.trim()).filter(Boolean));
  if (tokenSet.size < 2) return null;
  return {
    startLine: bestStart,
    endLine: bestStart + bestLen - 1,
    rows,
    cursor: null,
  };
}

export function extractGameGrid(id, text, records) {
  const unwrapped = unwrapScreenText(text);
  const displayText = unwrapped.text;
  const lines = displayText.replace(/\r/g, "").split("\n");
  if (id === "sokoban") {
    const hasRecGrid = records && typeof records === "object" &&
      (Array.isArray(records.grid) || Array.isArray(records.cells) || Array.isArray(records.rows));
    if (hasRecGrid) {
      const fromRec = extractTextGrid(displayText, records);
      if (fromRec) return fromRec;
    }
    return extractSokobanGrid(lines) ?? extractTextGrid(displayText, records);
  }
  if (id === "defender-scroll") return extractDefenderGrid(lines) ?? extractTextGrid(displayText, records);
  if (id === "sonar-hunt") return extractSonarHuntGrid(lines) ?? extractTextGrid(displayText, records);
  if (id === "lunar-lander") return extractLunarLanderGrid(displayText, lines, records);
  if (id === "tempest-tunnel") return extractTempestGrid(lines) ?? extractTextGrid(displayText, records);
  if (id === "cart-runner") return extractCartRunnerGrid(lines) ?? extractTextGrid(displayText, records);
  if (id === "rogue-fov-dungeon") return extractRogueFovGrid(lines) ?? extractTextGrid(displayText, records);
  return extractTextGrid(displayText, records);
}

export function extractTextGrid(text, records) {
  const displayText = unwrapScreenText(text).text;
  const lines = displayText.replace(/\r/g, "").split("\n");
  if (records && typeof records === "object") {
    const rawGrid = Array.isArray(records.grid) ? records.grid
      : Array.isArray(records.cells) ? records.cells
      : null;
    if (rawGrid && rawGrid.length >= 3 && Array.isArray(rawGrid[0]) && rawGrid[0].length >= 3) {
      const cols = rawGrid[0].length;
      if (rawGrid.every(r => Array.isArray(r) && r.length === cols)) {
        return {
          startLine: -1,
          endLine: -1,
          rows: rawGrid.map(r => r.map(v => safeStr(v))),
          cursor: Array.isArray(records.cursor) ? records.cursor : null,
        };
      }
    }
    if (Array.isArray(records.rows) && records.rows.length >= 3 &&
        records.rows.every(r => typeof r === "string" && r.length >= 3)) {
      const width = records.rows[0].length;
      if (records.rows.every(r => r.length === width)) {
        const startLine = lines.findIndex((line, i) =>
          line === records.rows[0] &&
          records.rows.every((row, offset) => lines[i + offset] === row));
        return {
          startLine,
          endLine: startLine >= 0 ? startLine + records.rows.length - 1 : -1,
          rows: records.rows.map(r => [...r]),
          cursor: Array.isArray(records.cursor) ? records.cursor : null,
        };
      }
    }
  }

  if (lines.length < 3) return null;

  const isBinairoRow = line => /^(?:\[[01.]\]|\([01.]\)| [01.] )+(?: !)?$/.test(line);
  const isMinesweeperRow = line => line.length >= 6 && line.length % 2 === 0 && /^(?:[ >][#F?.1-8*@x])+$/.test(line);

  // Detect contiguous fixed-width grid blocks (avoid prose or key-value tables with colons).
  let bestStart = -1;
  let bestLen = 0;
  let bestMode = "generic";
  let curStart = -1;
  let curLen = 0;
  let curWidth = 0;
  let curMode = "generic";

  const isCandidateRow = line => {
    const trimmed = line.trimEnd();
    if (trimmed.length < 3 || trimmed.length > 64) return false;
    // Prose / metadata lines commonly contain ': ' or 3+ letter words.
    if (/^[A-Za-z][A-Za-z0-9 _-]{1,24}:\s/.test(trimmed)) return false;
    if (/[a-z]{3,}/i.test(trimmed)) return false;
    const distinct = new Set(trimmed.replace(/\s+/g, "")).size;
    return distinct >= 1 && (trimmed.includes("#") || trimmed.includes(".") || trimmed.includes("|") ||
      trimmed.includes("+") || trimmed.includes("@") || trimmed.includes("-") || trimmed.includes("=") ||
      /\[.\]|\(.\)/.test(trimmed) ||
      /^[0-9.*#@XOABor gt+\-_|[\]() <>^v]+$/i.test(trimmed));
  };

  for (let i = 0; i < lines.length; i++) {
    const untrimmed = lines[i];
    const raw = untrimmed.trimEnd();
    let rowMode = null;
    if (isBinairoRow(untrimmed)) rowMode = "binairo";
    else if (isMinesweeperRow(raw)) rowMode = "minesweeper";
    else if (isCandidateRow(raw)) rowMode = "generic";
    const ok = rowMode !== null;
    const width = rowMode === "binairo" ? untrimmed.replace(/ !$/, "").length : raw.length;
    if (ok && (curLen === 0 || (curMode === rowMode && Math.abs(width - curWidth) <= 1))) {
      if (curLen === 0) {
        curStart = i;
        curWidth = width;
        curMode = rowMode;
      }
      curLen += 1;
    } else {
      if (curLen >= 3 && curLen > bestLen) {
        bestStart = curStart;
        bestLen = curLen;
        bestMode = curMode;
      }
      curStart = ok ? i : -1;
      curLen = ok ? 1 : 0;
      curWidth = ok ? width : 0;
      curMode = ok ? rowMode : "generic";
    }
  }
  if (curLen >= 3 && curLen > bestLen) {
    bestStart = curStart;
    bestLen = curLen;
    bestMode = curMode;
  }
  if (bestStart < 0 || bestLen < 3) return null;

  const slice = lines.slice(bestStart, bestStart + bestLen);
  // Strip outer +---+ border frame lines if present.
  const framed = slice.filter(l => !/^\s*[+-]{4,}\s*$/.test(l));
  if (framed.length < 3) return null;

  let cursor = null;
  let rows;
  if (bestMode === "binairo") {
    rows = framed.map((line, r) => {
      const body = line.replace(/ !$/, "");
      const cells = [];
      for (let i = 0; i < body.length; i += 3) {
        const seg = body.slice(i, i + 3);
        const col = cells.length;
        if (seg[0] === "[") cursor = [col, r];
        const ch = seg[1] ?? " ";
        cells.push(seg[0] === "(" ? `(${ch})` : seg[0] === "[" ? `[${ch}]` : ch);
      }
      return cells;
    });
  } else if (bestMode === "minesweeper") {
    rows = framed.map((line, r) => {
      const body = line.trimEnd();
      const cells = [];
      for (let i = 0; i < body.length; i += 2) {
        const col = cells.length;
        if (body[i] === ">") cursor = [col, r];
        cells.push(body[i + 1] ?? " ");
      }
      return cells;
    });
  } else {
    const strippedRows = framed.map(line => line.replace(/^\s*\|/, "").replace(/\|\s*$/, ""));
    const pipeRows = strippedRows.every(s => s.includes("|"))
      ? strippedRows.map(s => s.split("|").map(c => c.trim() || " "))
      : null;
    const spacedCandidates = strippedRows.map(s => s.trim().split(/\s+/));
    const useSpaced = !pipeRows &&
      spacedCandidates.every(t => t.length >= 3 && t.every(tok => tok.length <= 3)) &&
      spacedCandidates.every(t => t.length === spacedCandidates[0].length);
    rows = pipeRows ?? (useSpaced ? spacedCandidates : strippedRows.map(s => [...s]));
    // Allow 1-char ragged right edge (e.g. twelve-bridges island vs N-S bridge rows).
    const maxCols = Math.max(...rows.map(r => r.length));
    const minCols = Math.min(...rows.map(r => r.length));
    if (maxCols - minCols === 1) {
      rows = rows.map(r => r.length < maxCols ? [...r, " "] : r);
    }
  }

  const cols = rows[0]?.length ?? 0;
  if (cols < 3 || !rows.every(r => r.length === cols)) return null;

  // Reject uniform noise with only one repeated symbol.
  const tokenSet = new Set(rows.flat().map(t => t.trim()));
  if (tokenSet.size < 2) return null;

  return {
    startLine: bestStart,
    endLine: bestStart + bestLen - 1,
    rows,
    cursor,
  };
}

export function parseSlipstreamState(text, records) {
  const rec = records && typeof records === "object" ? records : {};
  if (Number.isFinite(rec.round) && rec.a && rec.b) {
    return {
      round: rec.round,
      outcome: rec.outcome ?? 0,
      a: { dist: rec.a.distance ?? 0, heat: rec.a.heat ?? 0, choice: rec.a.choice ?? 0 },
      b: { dist: rec.b.distance ?? 0, heat: rec.b.heat ?? 0, choice: rec.b.choice ?? 0 },
    };
  }
  const src = String(text || "");
  const rMatch = src.match(/round[:=\s]+(\d+)/i);
  const aDist = src.match(/P1[^\d\n]*dist(?:ance)?[:=\s]+(\d+)/i) || src.match(/A[:\s]+(\d+)\/12/i);
  const bDist = src.match(/P2[^\d\n]*dist(?:ance)?[:=\s]+(\d+)/i) || src.match(/B[:\s]+(\d+)\/12/i);
  return {
    round: Number(rMatch?.[1] ?? 0),
    outcome: 0,
    a: { dist: Number(aDist?.[1] ?? 0), heat: Number(src.match(/P1[^\n]*heat[:=\s]+(\d+)/i)?.[1] ?? 0), choice: 0 },
    b: { dist: Number(bDist?.[1] ?? 0), heat: Number(src.match(/P2[^\n]*heat[:=\s]+(\d+)/i)?.[1] ?? 0), choice: 0 },
  };
}

function drawSlipstreamSleds(ctx, state, zones) {
  ctx.fillStyle = INK;
  ctx.fillRect(0, 0, 480, 288);

  // Ice track panel
  ctx.fillStyle = SURFACE;
  roundRect(ctx, 16, 16, 448, 174, 12);
  ctx.fill();
  ctx.strokeStyle = BORDER;
  ctx.stroke();

  ctx.fillStyle = IVORY;
  ctx.font = "700 13px ui-sans-serif, system-ui, sans-serif";
  ctx.textBaseline = "middle";
  ctx.textAlign = "left";
  ctx.fillText(`SLIPSTREAM SLEDS · ROUND ${state.round + 1}`, 28, 34);
  ctx.textAlign = "right";
  ctx.fillStyle = (state.round + 1) % 4 === 0 ? GOLD : MUTED;
  ctx.fillText((state.round + 1) % 4 === 0 ? "TURN (BOOST x3 ACTIVE)" : "STRAIGHT (DRAFT HEATS)", 452, 34);

  const trackLeft = 52;
  const trackW = 392;
  const segW = trackW / 12;

  // Finish banner & turn markers at 4, 8, 12
  for (let d = 0; d <= 12; d++) {
    const x = trackLeft + d * segW;
    const isTurn = d > 0 && d % 4 === 0;
    ctx.strokeStyle = d === 12 ? GOLD : isTurn ? "rgba(255,206,97,0.45)" : "rgba(158,181,217,0.18)";
    ctx.lineWidth = d === 12 ? 2.5 : 1;
    ctx.beginPath();
    ctx.moveTo(x, 54);
    ctx.lineTo(x, 174);
    ctx.stroke();
    ctx.fillStyle = MUTED;
    ctx.font = "600 10px ui-monospace, monospace";
    ctx.textAlign = "center";
    ctx.fillText(String(d), x, 182);
  }

  // Render Rider 1 & Rider 2 lanes
  const riders = [
    { label: "P1", r: state.a, y: 84, color: SKY },
    { label: "P2", r: state.b, y: 138, color: CORAL },
  ];
  for (const item of riders) {
    ctx.fillStyle = "#0e1a36";
    roundRect(ctx, trackLeft, item.y - 18, trackW, 36, 8);
    ctx.fill();

    const posX = trackLeft + Math.min(12, Math.max(0, item.r.dist)) * segW;
    // Slipstream wake
    const wakeGrad = ctx.createLinearGradient(trackLeft, item.y, posX, item.y);
    wakeGrad.addColorStop(0, "rgba(104,223,250,0.03)");
    wakeGrad.addColorStop(1, item.color);
    ctx.fillStyle = wakeGrad;
    ctx.fillRect(trackLeft + 4, item.y - 4, Math.max(0, posX - trackLeft - 6), 8);

    // Sled body
    ctx.fillStyle = item.color;
    roundRect(ctx, posX - 11, item.y - 10, 22, 20, 6);
    ctx.fill();
    ctx.fillStyle = INK;
    ctx.font = "700 10px ui-sans-serif, system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(item.label, posX, item.y + 0.5);

    // Left heat pips
    ctx.fillStyle = IVORY;
    ctx.fillText(`${item.label}`, 30, item.y - 4);
    for (let h = 0; h < 3; h++) {
      ctx.fillStyle = h < item.r.heat ? GOLD : "#223760";
      ctx.fillRect(20 + h * 7, item.y + 6, 5, 5);
    }
  }

  // Clickable action strip at bottom for P1 (a/s/d) & P2 (j/k/l)
  const controls = [
    ["P1 Coast", "a", SKY], ["P1 Draft", "s", SKY], ["P1 Boost", "d", GOLD],
    ["P2 Coast", "j", CORAL], ["P2 Draft", "k", CORAL], ["P2 Boost", "l", GOLD],
  ];
  const btnW = 70;
  controls.forEach(([label, cmd, color], idx) => {
    const bx = 18 + idx * (btnW + 4);
    const by = 210;
    ctx.fillStyle = SURFACE;
    roundRect(ctx, bx, by, btnW, 56, 8);
    ctx.fill();
    ctx.strokeStyle = color;
    ctx.lineWidth = 1.25;
    ctx.stroke();
    ctx.fillStyle = IVORY;
    ctx.font = "600 11px ui-sans-serif, system-ui, sans-serif";
    ctx.textAlign = "center";
    ctx.fillText(label, bx + btnW / 2, by + 22);
    ctx.fillStyle = MUTED;
    ctx.font = "600 10px ui-monospace, monospace";
    ctx.fillText(`[${cmd.toUpperCase()}]`, bx + btnW / 2, by + 40);
    zones.push([bx, by, btnW, 56, cmd]);
  });
}

export function computeGridLayout({
  cols = 1,
  rows = 1,
  containerWidth = 480,
  viewportWidth = 480,
  viewportHeight = 768,
  padding = 16,
  headerHeight = 32,
} = {}) {
  const colCount = Math.max(1, Math.floor(Number.isFinite(cols) && cols > 0 ? cols : 1));
  const rowCount = Math.max(1, Math.floor(Number.isFinite(rows) && rows > 0 ? rows : 1));
  const vw = Number.isFinite(viewportWidth) && viewportWidth > 0 ? viewportWidth : 480;
  const vh = Number.isFinite(viewportHeight) && viewportHeight > 0 ? viewportHeight : 768;
  const cw = Number.isFinite(containerWidth) && containerWidth > 0 ? containerWidth : vw;
  // Reserve light horizontal margin on narrow screens so the frame never touches or clips off-screen.
  const vwCap = vw < 480 ? Math.max(120, vw - 16) : vw;
  const availW = Math.min(480, cw, vwCap);
  // When mobile soft keyboard shrinks viewportHeight (e.g. 390x420), scale height down proportionally.
  const vhCap = vh < 520 ? Math.max(120, Math.min(288, Math.floor(vh * 0.45))) : 288;
  const baseFrameW = Math.max(120, Math.min(480, Math.floor(availW)));
  const baseFrameH = Math.max(120, Math.min(288, Math.floor(vhCap)));
  const safePad = Number.isFinite(padding) ? Math.max(0, padding) : 16;
  const safeHdr = Number.isFinite(headerHeight) ? Math.max(0, headerHeight) : 32;
  const pad = Math.min(safePad, Math.max(6, Math.floor(baseFrameW * 0.035)));
  const hdr = Math.min(safeHdr, Math.max(22, Math.floor(baseFrameH * 0.14)));
  const bottomPad = Math.max(8, Math.floor(pad * 0.75));
  const maxW = Math.max(24, baseFrameW - pad * 2);
  const maxH = Math.max(24, baseFrameH - hdr - bottomPad);
  const fitCell = Math.min(Math.floor(maxW / colCount), Math.floor(maxH / rowCount));
  // Never inflate cell size above maxW/maxH; only ensure at least 1px for extreme grids.
  const cell = Math.max(1, fitCell);
  const boardW = cell * colCount;
  const boardH = cell * rowCount;
  const overflowX = boardW > maxW;
  const overflowY = boardH > maxH;
  const overflow = overflowX || overflowY;
  // When even 1px cells exceed maxW/maxH, expand the canvas frame instead of
  // positioning the board at negative left/top coordinates.
  const topPad = overflowY ? Math.max(hdr, bottomPad) : hdr;
  const frameW = overflowX ? boardW + pad * 2 : baseFrameW;
  const frameH = overflowY ? boardH + topPad + bottomPad : baseFrameH;
  const left = overflowX ? pad : Math.round((frameW - boardW) / 2);
  const top = overflowY ? topPad : Math.round(hdr + (frameH - hdr - bottomPad - boardH) / 2);
  return { frameW, frameH, maxW, maxH, cell, boardW, boardH, left, top, padding: pad, headerHeight: hdr, overflow, overflowX, overflowY };
}

export function computeExteriorVoid(rows) {
  const h = Array.isArray(rows) ? rows.length : 0;
  let maxW = 0;
  for (let r = 0; r < h; r++) {
    if (Array.isArray(rows[r]) && rows[r].length > maxW) maxW = rows[r].length;
  }
  const voidSet = new Set();
  if (!h || !maxW) return voidSet;
  const rowLen = r => (r >= 0 && r < h && Array.isArray(rows[r]) ? rows[r].length : 0);
  const isOpen = (r, c) => {
    const ch = safeStr(rows[r]?.[c]).trim();
    return !ch;
  };
  const queue = [];
  const push = (r, c) => {
    if (r < 0 || r >= h) return;
    const len = rowLen(r);
    if (c < 0 || c >= len) return;
    const key = r * maxW + c;
    if (voidSet.has(key) || !isOpen(r, c)) return;
    voidSet.add(key);
    queue.push([r, c]);
  };
  for (let r = 0; r < h; r++) {
    const len = rowLen(r);
    if (!len) continue;
    if (r === 0 || r === h - 1) {
      for (let c = 0; c < len; c++) push(r, c);
    } else {
      push(r, 0);
      push(r, len - 1);
      const prevLen = rowLen(r - 1);
      const nextLen = rowLen(r + 1);
      const minAdj = Math.min(prevLen, nextLen);
      for (let c = minAdj; c < len; c++) push(r, c);
    }
  }
  for (let i = 0; i < queue.length; i++) {
    const [r, c] = queue[i];
    push(r - 1, c);
    push(r + 1, c);
    push(r, c - 1);
    push(r, c + 1);
  }
  return voidSet;
}

export function tilePalette(token, id) {
  const raw = safeStr(token).trim();
  const fixed = /^\(.\)$/.test(raw);
  const selected = /^\[.\]$/.test(raw);
  const t = (fixed || selected) ? raw[1] : raw;
  if (id === "sokoban") {
    if (!t) return { bg: "transparent", fg: MUTED, glyph: "", empty: true };
    if (t === "#") return { bg: "#2b3f6c", fg: MUTED, glyph: "", wall: true };
    if (t === ".") return { bg: "#172b4d", fg: MINT, glyph: "·", goal: true };
    if (t === "$") return { bg: GOLD, fg: INK, glyph: "$", crate: true };
    if (t === "*") return { bg: MINT, fg: INK, glyph: "*", crate: true, goal: true };
    if (t === "@") return { bg: SKY, fg: INK, glyph: "@" };
    if (t === "+") return { bg: SKY, fg: INK, glyph: "@", goal: true };
    return { bg: "transparent", fg: MUTED, glyph: "", empty: true };
  }
  if (!t || t === " ") return { bg: "transparent", fg: MUTED, glyph: "", empty: true };
  if (t === ".") return { bg: "transparent", fg: "rgba(158,181,217,0.35)", glyph: "·", empty: true };
  if (t === "#" || t === "█" || t === "+") return { bg: "#263a66", fg: MUTED, glyph: "", wall: true };
  if (t === "@" || t === "P" || t === "S") return { bg: SKY, fg: INK, glyph: t };
  if (t === "*" || t === "$" || t === "G" || t === "H" || t === "E") return { bg: GOLD, fg: INK, glyph: t };
  if (t === "!" || t === "M" || t === "F") return { bg: CORAL, fg: INK, glyph: t };
  if (t === "O" || t === "o") return { bg: LILAC, fg: INK, glyph: t };
  if (t === "X" || t === "x") return { bg: MINT, fg: INK, glyph: t };
  if (/^\d+$/.test(t)) {
    const val = Number(t);
    if (id === "binairo" || fixed || selected) {
      return val === 0
        ? { bg: fixed ? "#284472" : "#1f3258", fg: IVORY, glyph: "0" }
        : { bg: fixed ? "#49c9ea" : SKY, fg: INK, glyph: t };
    }
    const bg = val >= 64 ? GOLD : val >= 16 ? LILAC : val >= 4 ? MINT : val >= 1 ? "#24497a" : "transparent";
    const fg = val >= 4 ? INK : IVORY;
    return { bg, fg, glyph: t === "0" ? "" : t, empty: val === 0 };
  }
  return { bg: "#1c3363", fg: IVORY, glyph: t.slice(0, 2) };
}

function drawExtractedGrid(ctx, id, grid, zones, layout = null) {
  const rowCount = grid.rows.length;
  const colCount = grid.rows[0].length;
  const metrics = layout ?? computeGridLayout({ cols: colCount, rows: rowCount });
  const { frameW, frameH, cell, boardW, boardH, left, top } = metrics;

  ctx.fillStyle = INK;
  ctx.fillRect(0, 0, frameW, frameH);

  const panelPadX = Math.min(8, Math.max(4, Math.floor(metrics.padding * 0.5)));
  const panelTop = Math.max(2, top - Math.min(24, metrics.headerHeight - 4));
  const panelH = Math.min(frameH - panelTop - 2, boardH + (top - panelTop) + panelPadX);
  ctx.fillStyle = SURFACE;
  roundRect(ctx, Math.max(2, left - panelPadX), panelTop, Math.min(frameW - 4, boardW + panelPadX * 2), panelH, Math.min(10, Math.max(4, cell * 0.4)));
  ctx.fill();
  ctx.strokeStyle = BORDER;
  ctx.lineWidth = 1;
  ctx.stroke();

  const labelFontSize = Math.max(10, Math.min(11, Math.round(metrics.headerHeight * 0.36)));
  const dimText = `${colCount}×${rowCount}`;
  ctx.fillStyle = MUTED;
  ctx.font = `600 ${labelFontSize}px ui-monospace, monospace`;
  ctx.textBaseline = "middle";
  const headerY = panelTop + Math.max(10, Math.round((top - panelTop) / 2));
  ctx.textAlign = "right";
  ctx.fillText(dimText, left + boardW, headerY);
  ctx.textAlign = "left";
  ctx.fillText(id.replaceAll("-", " ").toUpperCase(), left, headerY, Math.max(36, boardW - 44));

  const voidSet = id === "sokoban" ? computeExteriorVoid(grid.rows) : null;
  const gameType = resolveCliGameType(id, grid.rows, grid.meta);
  const isNumericPuzzleGame = id === "binairo" || id === "minesweeper" || id === "shikaku" ||
    id === "window-tax" || id === "lantern-logic" || id === "2048";

  for (let r = 0; r < rowCount; r++) {
    const rowStr = id === "cart-runner" ? grid.rows[r].join("") : "";
    const isCartOverlayRow = id === "cart-runner" && /[A-Za-z]{2,}/.test(rowStr);
    for (let c = 0; c < colCount; c++) {
      const token = grid.rows[r][c];
      const trimmed = String(token ?? "").trim();
      const pal = tilePalette(token, id);
      const isFixed = /^\(.\)$/.test(trimmed);
      const isBracketed = /^\[.\]$/.test(trimmed);
      const x = left + c * cell;
      const y = top + r * cell;
      if (id === "abyss-ledger") {
        drawAbyssTile(ctx, token, x, y, cell);
        zones.push([x, y, cell, cell, () => abyssStep(grid.rows, c, r)]);
        continue;
      }
      const isVoid = Boolean(voidSet?.has(r * colCount + c));
      if (isVoid) {
        continue;
      }
      const pad = id === "binairo" ? Math.max(1.5, Math.min(3, cell * 0.1)) : (cell >= 16 ? 1.5 : 0.75);
      const preserveDigits = isNumericPuzzleGame || isFixed || isBracketed || /^\d{2,}$/.test(trimmed);
      const spriteToken = trimmed || token;
      const sprite = (!isCartOverlayRow && cell >= 6 && !(id === "cart-runner" && /^[A-Za-z0-9]$/.test(trimmed)))
        ? resolveCliSprite(gameType, spriteToken, { id, preserveDigits })
        : null;

      if (sprite) {
        if (id === "sokoban") {
          ctx.fillStyle = "rgba(11,21,48,0.45)";
          ctx.fillRect(x, y, cell, cell);
        } else if (id === "sonar-hunt") {
          ctx.fillStyle = "#0e2240";
          ctx.fillRect(x, y, cell, cell);
        }
        drawPixelSprite(
          ctx,
          sprite,
          x + pad,
          y + pad,
          Math.max(1, cell - pad * 2),
          Math.max(1, cell - pad * 2),
        );
      } else {
        if (!pal.empty && pal.bg !== "transparent") {
          ctx.fillStyle = pal.bg;
          roundRect(ctx, x + pad, y + pad, Math.max(1, cell - pad * 2), Math.max(1, cell - pad * 2), Math.min(4, cell * 0.2));
          ctx.fill();
          if (pal.wall && cell >= 10) {
            ctx.fillStyle = "rgba(158,181,217,0.18)";
            ctx.fillRect(x + pad, y + pad, Math.max(1, cell - pad * 2), Math.max(1, Math.min(3, cell * 0.15)));
          }
        } else if (id === "sokoban") {
          // Subtle flat interior floor so rooms remain readable without giant blank tile blocks.
          ctx.fillStyle = "rgba(11,21,48,0.45)";
          ctx.fillRect(x, y, cell, cell);
        }
        if (pal.glyph && (cell >= 9 || !pal.empty)) {
          ctx.fillStyle = pal.fg;
          ctx.font = `700 ${Math.max(8, Math.round(cell * 0.48))}px ui-monospace, monospace`;
          ctx.textAlign = "center";
          ctx.textBaseline = "middle";
          ctx.fillText(pal.glyph, x + cell / 2, y + cell / 2 + 0.5);
        }
      }

      if (isFixed) {
        ctx.strokeStyle = "rgba(255,244,204,0.35)";
        ctx.lineWidth = Math.max(1, Math.min(1.5, cell * 0.06));
        ctx.strokeRect(x + pad + 1, y + pad + 1, Math.max(1, cell - pad * 2 - 2), Math.max(1, cell - pad * 2 - 2));
      }
      if (id === "sokoban" && pal.goal && cell >= 8) {
        ctx.strokeStyle = pal.crate ? GOLD : MINT;
        ctx.lineWidth = Math.max(1, Math.min(2, cell * 0.08));
        ctx.strokeRect(x + pad + 2, y + pad + 2, Math.max(1, cell - pad * 2 - 4), Math.max(1, cell - pad * 2 - 4));
      }
      if (id === "sokoban" && pal.crate && !sprite && cell >= 12) {
        ctx.strokeStyle = "rgba(11,21,48,0.28)";
        ctx.lineWidth = 1;
        ctx.strokeRect(x + pad + 2, y + pad + 2, Math.max(1, cell - pad * 2 - 4), Math.max(1, cell - pad * 2 - 4));
      }
      if (grid.cursor && grid.cursor[0] === c && grid.cursor[1] === r) {
        ctx.strokeStyle = GOLD;
        ctx.lineWidth = 2;
        ctx.strokeRect(x + 1, y + 1, Math.max(1, cell - 2), Math.max(1, cell - 2));
      }
      zones.push([
        x, y, cell, cell,
        () => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x: c, y: r }),
      ]);
    }
  }
}

const FAMILY_ACCENT = {
  boards: MINT,
  cards: CORAL,
  dice: GOLD,
  casino: LILAC,
  arcade: SKY,
  console: "#ff9b66",
  sports: "#7cf59a",
  strategy: "#7ea8ff",
  puzzles: "#ffd166",
};

function accentFor(id, family) {
  if (typeof family === "string" && Object.hasOwn(FAMILY_ACCENT, family)) return FAMILY_ACCENT[family];
  const palette = [SKY, MINT, GOLD, CORAL, LILAC];
  let hash = 0;
  for (const ch of safeStr(id)) hash = (hash * 31 + ch.charCodeAt(0)) >>> 0;
  return palette[hash % palette.length];
}

export function drawCoverFallback(ctx, width, height, id, game, opening) {
  if (!ctx || !Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) return;
  const accent = accentFor(id, game?.family);
  ctx.fillStyle = INK;
  ctx.fillRect(0, 0, width, height);

  // Subtle frame & top accent header bar
  const pad = Math.max(4, Math.round(Math.min(width, height) * 0.04));
  const innerW = Math.max(0, width - pad * 2);
  const innerH = Math.max(0, height - pad * 2);
  if (innerW > 0 && innerH > 0) {
    ctx.fillStyle = SURFACE;
    roundRect(ctx, pad, pad, innerW, innerH, Math.min(Math.max(6, Math.round(width * 0.03)), innerW / 2, innerH / 2));
    ctx.fill();
    ctx.strokeStyle = BORDER;
    ctx.lineWidth = Math.max(1, width * 0.006);
    ctx.stroke();
  }

  const barH = Math.min(innerH, Math.max(5, Math.round(height * 0.07)));
  if (innerW > 0 && barH > 0) {
    ctx.fillStyle = accent;
    roundRect(ctx, pad, pad, innerW, barH, Math.min(Math.max(4, Math.round(width * 0.02)), innerW / 2, barH / 2));
    ctx.fill();
  }

  const cx = width / 2;
  const title = (safeStr(game?.name) || safeStr(id) || "MIDWAY").slice(0, 26);
  const pillSource = typeof game?.family === "string" && game.family
    ? game.family
    : (typeof game?.mode === "string" && game.mode ? game.mode : "ARCADE");
  const pill = pillSource.toUpperCase();
  const titleSize = Math.max(11, Math.min(24, Math.round(width * 0.085)));
  const pillSize = Math.max(8, Math.min(13, Math.round(width * 0.042)));

  // Title header
  const titleMaxW = Math.max(0, width - pad * 4);
  if (titleMaxW > 0 && innerH > 0) {
    ctx.fillStyle = IVORY;
    ctx.font = `700 ${titleSize}px ui-sans-serif, system-ui, sans-serif`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(title, cx, pad + barH + Math.round(height * 0.14), titleMaxW);
  }

  // Stylized board/HUD preview lines from opening text, or geometric emblem if absent
  const previewTop = pad + barH + Math.round(height * 0.25);
  const rawPreviewH = height - previewTop - pad - Math.round(height * 0.19);
  const previewW = Math.max(0, width - pad * 4);
  const previewH = Math.max(0, Math.min(Math.max(0, height - previewTop - pad), Math.max(24, rawPreviewH)));
  if (previewW > 0 && previewH > 0) {
    ctx.fillStyle = "#0e1a36";
    roundRect(ctx, pad * 2, previewTop, previewW, previewH, Math.min(6, previewW / 2, previewH / 2));
    ctx.fill();

    const rawLines = typeof opening === "string"
      ? opening.replace(/\r/g, "").split("\n").map(l => l.trimEnd()).filter(l => l.trim().length > 0).slice(0, 6)
      : [];
    if (rawLines.length > 0) {
      const lineSize = Math.max(7, Math.min(12, Math.floor((previewH - 8) / Math.max(3, rawLines.length))));
      ctx.fillStyle = MUTED;
      ctx.font = `600 ${lineSize}px ui-monospace, monospace`;
      ctx.textAlign = "center";
      ctx.textBaseline = "middle";
      const step = Math.max(lineSize + 1, (previewH - 8) / rawLines.length);
      const lineMaxW = Math.max(1, previewW - 10);
      rawLines.forEach((line, idx) => {
        ctx.fillText(line.slice(0, 32), cx, previewTop + 4 + step * (idx + 0.5), lineMaxW);
      });
    } else {
      // Crisp geometric mini-grid emblem
      const cols = 5, rows = 3;
      const maxTile = Math.floor(Math.min(previewW / cols, previewH / rows));
      const tile = Math.min(maxTile, Math.max(6, Math.min(Math.floor((previewW - 24) / cols), Math.floor((previewH - 16) / rows))));
      if (tile >= 3) {
        const gw = cols * tile, gh = rows * tile;
        const gx = Math.round(cx - gw / 2), gy = Math.round(previewTop + (previewH - gh) / 2);
        const tileInner = tile - 2;
        const tileR = Math.min(2, tileInner / 2);
        for (let r = 0; r < rows; r++) {
          for (let c = 0; c < cols; c++) {
            ctx.fillStyle = (r + c) % 2 === 0 ? "#1f3460" : accent + "55";
            roundRect(ctx, gx + c * tile + 1, gy + r * tile + 1, tileInner, tileInner, tileR);
            ctx.fill();
          }
        }
      }
    }
  }

  // Family/mode pill
  const maxPillW = Math.max(0, width - pad * 6);
  const pillW = Math.min(maxPillW, Math.max(60, pill.length * pillSize * 0.72 + 16));
  const pillH = Math.min(innerH, pillSize * 1.5);
  if (pillW > 0 && pillH > 0) {
    const pillY = height - pad - Math.round(height * 0.095);
    ctx.fillStyle = accent + "28";
    roundRect(ctx, cx - pillW / 2, pillY - pillH / 2, pillW, pillH, Math.min(pillSize, pillW / 2, pillH / 2));
    ctx.fill();
    ctx.fillStyle = accent;
    ctx.font = `700 ${pillSize}px ui-monospace, monospace`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    if (pillW > 8) ctx.fillText(pill, cx, pillY, pillW - 8);
  }
}

export function createGridCanvas(id, send) {
  if (SKIP_APPS.has(id)) return null;

  const canvas = typeof document !== "undefined" ? document.createElement("canvas") : null;
  let zones = [];
  let frameW = 480;
  let frameH = 288;
  let lastArgs = null;
  let resizeBound = false;
  const getViewport = () => {
    const win = typeof window !== "undefined" ? window : null;
    const vv = win?.visualViewport;
    const width = Number.isFinite(vv?.width) && vv.width > 0
      ? vv.width
      : (Number.isFinite(win?.innerWidth) && win.innerWidth > 0 ? win.innerWidth : 480);
    const height = Number.isFinite(vv?.height) && vv.height > 0
      ? vv.height
      : (Number.isFinite(win?.innerHeight) && win.innerHeight > 0 ? win.innerHeight : 768);
    return { width, height };
  };
  const applyCanvasStyle = (w, h) => {
    if (!canvas?.style) return;
    canvas.style.display = "block";
    canvas.style.width = "100%";
    canvas.style.maxWidth = `min(100%, ${w}px)`;
    canvas.style.maxHeight = `${h}px`;
    canvas.style.height = "auto";
    canvas.style.aspectRatio = `${w} / ${h}`;
    canvas.style.margin = "0.5rem auto";
    canvas.style.objectFit = "contain";
    canvas.style.boxSizing = "border-box";
  };
  if (canvas) {
    canvas.width = frameW;
    canvas.height = frameH;
    canvas.className = "midway-scene grid-canvas-art selectable";
    canvas.setAttribute("aria-hidden", "true");
    applyCanvasStyle(frameW, frameH);
    if (send) {
      if(id==="abyss-ledger")abyssGestures(canvas,send);
      canvas.addEventListener("click", event => {
        const rect = canvas.getBoundingClientRect();
        if (!rect || !Number.isFinite(rect.left) || !Number.isFinite(rect.top) ||
            !Number.isFinite(rect.width) || !Number.isFinite(rect.height) ||
            rect.width <= 0 || rect.height <= 0 ||
            !Number.isFinite(event.clientX) || !Number.isFinite(event.clientY)) return;
        const scale = Math.min(rect.width / frameW, rect.height / frameH);
        if (!Number.isFinite(scale) || scale <= 0) return;
        const x = (event.clientX - rect.left - rect.width / 2) / scale + frameW / 2;
        const y = (event.clientY - rect.top - rect.height / 2) / scale + frameH / 2;
        if (!Number.isFinite(x) || !Number.isFinite(y)) return;
        for (let i = zones.length - 1; i >= 0; i--) {
          const [zx, zy, zw, zh, cmd] = zones[i];
          if (x < zx || y < zy || x >= zx + zw || y >= zy + zh) continue;
          const out = typeof cmd === "function" ? cmd() : cmd;
          if (typeof out === "string" && out) send(out);
          return;
        }
      });
    }
  }

  const puzzleState={};
  const onViewportResize = () => {
    if (!canvas?.isConnected || !lastArgs?.pre?.isConnected) {
      if (resizeBound && typeof window !== "undefined") {
        window.removeEventListener?.("resize", onViewportResize);
        window.visualViewport?.removeEventListener?.("resize", onViewportResize);
        resizeBound = false;
      }
      return;
    }
    draw(lastArgs.pre, lastArgs.text, lastArgs.records, true, lastArgs.snapshot);
  };
  const ensureResizeListener = () => {
    if (resizeBound || typeof window === "undefined" || !canvas?.isConnected) return;
    resizeBound = true;
    window.addEventListener?.("resize", onViewportResize);
    window.visualViewport?.addEventListener?.("resize", onViewportResize);
  };
  function draw(pre, text, records, enabled = true, snapshot) {
    if (!pre || !canvas) return false;
    lastArgs = { pre, text, records, snapshot };
    if(usesPuzzleDeck(id) && send){
      if(!enabled)return true;
      if(drawDeck(pre,id,records,send,puzzleState))return true;
    }
    if(puzzleGuides.has(id) && send){
      if(!enabled)return true;
      if(drawPuzzle(pre,id,records,send,puzzleState,snapshot?.()??""))return true;
    }
    const unwrapped = unwrapScreenText(text);
    const displayText = unwrapped.text;
    const isSlipstream = id === "slipstream-sleds";
    const arcade=arcadeGrid(id,displayText);
    const grid = isSlipstream ? null : arcade ?? extractGameGrid(id, displayText, records);
    if (!isSlipstream && !grid) return false;
    if (!enabled) return true;

    const vp = getViewport();
    const containerW = pre.clientWidth > 0 ? pre.clientWidth : (pre.getBoundingClientRect?.().width || vp.width);
    const useResponsive = !isSlipstream && !arcade && grid;
    const layout = useResponsive
      ? computeGridLayout({
          cols: grid.rows[0].length,
          rows: grid.rows.length,
          containerWidth: containerW,
          viewportWidth: vp.width,
          viewportHeight: vp.height,
        })
      : null;
    frameW = layout ? layout.frameW : 480;
    frameH = layout ? layout.frameH : 288;
    applyCanvasStyle(frameW, frameH);
    if (canvas.dataset) {
      if (layout?.overflow) canvas.dataset.overflow = "true";
      else delete canvas.dataset.overflow;
    }

    const rawDensity = pre.isConnected
      ? (typeof window !== "undefined" ? window.devicePixelRatio : 1)
      : Number(pre.dataset?.scale);
    const density = Number.isFinite(rawDensity) && rawDensity > 0
      ? Math.max(1, Math.min(3, rawDensity))
      : 1;
    const targetW = Math.round(frameW * density);
    const targetH = Math.round(frameH * density);
    if (canvas.width !== targetW || canvas.height !== targetH) {
      canvas.width = targetW;
      canvas.height = targetH;
    }
    const ctx = canvas.getContext("2d", { alpha: false });
    if (!ctx) return false;

    zones = [];
    ctx.save();
    try {
      ctx.setTransform(canvas.width / frameW, 0, 0, canvas.height / frameH, 0, 0);
      if (arcade) {
        drawArcade(ctx,id,arcade,zones,records);
      } else if (isSlipstream) {
        drawSlipstreamSleds(ctx, parseSlipstreamState(displayText, records), zones);
      } else {
        drawExtractedGrid(ctx, id, grid, zones, layout);
      }
    } catch {
      return false;
    } finally {
      ctx.restore();
    }

    const lines = displayText.replace(/\r/g, "").split("\n");
    if(arcade){
      if(id!=="tunnel-digger" && lines.at(-1)?.startsWith("WASD"))lines.pop();
      if(id==="river-crossing")lines.push("Ride logs and turtles to the gold bays. Avoid cars and water.");
      if(id==="tunnel-digger")lines.push("Face a burrower and pump four times. Watch for falling apples.");
      if(id==="chomper-maze")lines.push("Collect crystals. Violet blocks let you chase the sentry.");
    }
    const start = isSlipstream ? 1 : grid.startLine;
    const end = isSlipstream ? Math.max(1, lines.length - 1) : grid.endLine;
    const title = document.createElement("span");
    title.className = "midway-title";
    // A block boundary separates the heading visually but contributes no text.
    title.textContent = (lines[0] || id) + (start > 1 ? "\n" : "");
    if (title.style) {
      title.style.display = "block";
      title.style.whiteSpace = "pre-wrap";
      title.style.overflowWrap = "anywhere";
    }
    const hidden = document.createElement("span");
    hidden.className = "midway-source";
    hidden.textContent = start >= 0 && end >= start
      ? "\n" + lines.slice(start, end + 1).join("\n") + "\n"
      : "";
    const headingText = start > 1 ? lines.slice(1, start).join("\n") : "";
    const heading = headingText ? document.createElement("span") : "";
    if (heading) {
      heading.className = "grid-heading";
      heading.textContent = headingText;
      if (heading.style) {
        heading.style.display = "block";
        heading.style.whiteSpace = "pre-wrap";
        heading.style.overflowWrap = "anywhere";
      }
    }
    if (id==="abyss-ledger") {
      lines.pop(); // Keyboard shortcut list is still available in Text mode.
      if (lines.at(-1)?.startsWith("Floor 1. WASD")) lines.pop();
      if(!lines.slice(end+1).length)lines.push("Tap a tile or swipe to step. Bump a foe to attack. Reach the white stairs.");
    }
    const footerText = end >= 0 && end + 1 < lines.length
      ? lines.slice(end + 1).join("\n")
      : (start < 0 ? lines.slice(1).join("\n") : "");
    const footer = footerText ? document.createElement("span") : "";
    if (footer) {
      footer.className = "grid-footer";
      footer.textContent = footerText;
      if (footer.style) {
        footer.style.display = "block";
        footer.style.whiteSpace = "pre-wrap";
        footer.style.overflowWrap = "anywhere";
        footer.style.maxWidth = "100%";
      }
    }
    pre.classList.add("illustrated");
    if (pre.style) {
      pre.style.width = "100%";
      pre.style.maxWidth = "100%";
      pre.style.boxSizing = "border-box";
      pre.style.whiteSpace = "pre-wrap";
      pre.style.overflowWrap = "anywhere";
      pre.style.textAlign = "center";
    }
    if(id==="abyss-ledger" && records?.class && records.biome && send){
      const hud=abyssHud(records,send,headingText);
      const skill=document.querySelector('#keys [data-key="f"]');
      const clsKey = typeof records.class === "string" ? records.class.toLowerCase() : "";
      if(skill)skill.textContent=Object.hasOwn(abyssSkills,clsKey)?abyssSkills[clsKey]:"Skill";
      if(footer)footer.setAttribute("role","status");
      if(records.phase!=="in_progress"){
        const restart=abyssNode("button","",records.phase==="won"?"Victory · New run":"Run ended · Try again");
        restart.onclick=()=>send("reset");
        hud.append(restart);
      }
      pre.replaceChildren(hud,hidden,canvas,footer);
    }else pre.replaceChildren(title, heading, hidden, canvas, footer);
    ensureResizeListener();
    return true;
  }
  return draw;
}

// Each tap is exactly one Roc turn. Recompute after every step so the
// player can react to moving enemies, hazards and newly uncovered tiles.
export function abyssStep(rows,tx,ty) {
  const sy=rows.findIndex(row=>row.includes("@"));
  if (sy<0 || !rows[ty]?.[tx] || rows[ty][tx]==="#") return "";
  const sx=rows[sy].indexOf("@");
  const seen=new Set([sy*19+sx]), queue=[[sx,sy,""]];
  for (const [x,y,first] of queue) {
    if (x===tx && y===ty) return first;
    for (const [dx,dy,key] of [[1,0,"d"],[0,1,"s"],[-1,0,"a"],[0,-1,"w"]]) {
      const nx=x+dx,ny=y+dy,tile=rows[ny]?.[nx],cell=ny*19+nx;
      if (!tile || tile==="#" || seen.has(cell)) continue;
      if ((nx!==tx || ny!==ty) && "M^>".includes(tile)) continue;
      seen.add(cell);
      queue.push([nx,ny,first||key]);
    }
  }
  return "";
}

const abyssIcons={
  "@":["..mmmmm.","..mwwmm.",".mmkkkm.",".mmwkwm.","..mmmmm.","wmmbbmmw",".mmbbmm.","..m..m.."],
  "e":["........","........","..rrrr..",".rrrrrr.","rrkwkwrr","rrrrrrrr","rkrkkrkr","........"],
  "E":["g......g","gg.rr.gg",".rrrrrr.",".rkkkkr.","rrgyygrr",".rrrrrr.",".rrkkrr.",".g....g."],
  "B":["y..yy..y","gygyygyg",".gggggg.","rrkrrkrr","rwyrrywr","rrrkkrrr","grrrrrrg",".g....g."],
  "M":["...g....","..ggg...",".gggggg.","gggggggg","..wkkw..",".ggyygg.","gggyyggg","..g..g.."],
  "$":["........",".gyyyyg.","gyggggyg","gkkkkkkg","yyyyyyyy","ggryyrrg","ggrrrrgg",".gggggg."],
  "+":["...w....","..wmw...",".wmwmw..","..wmw...","...w....","..mmm...",".mmwwmm.","bbbbbbbb"],
  ">":["kkkkkkkk","kkkkkkww","kkkkkkbb","kkkkwwbb","kkkkbbbb","kkwwbbbb","kkbbbbbb","wwbbbbbb"],
  "g":["..llll..",".llllll.","llkllkll","llkllkll","llllllll","llllllll","ll.ll.ll","l......l"],
  "^":["........","........","........","...r....",".r.w..r.",".wrwr.w.","rwrwrwrw","rrrrrrrr"],
};
const abyssInk={m:MINT,w:"#ffffff",k:"#08132b",g:"#d28b38",y:GOLD,b:"#7399ce",r:CORAL,l:LILAC};

export function drawAbyssTile(ctx,token,x,y,size) {
  if (!ctx || !Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(size) || size <= 0) return;
  const block=(color,u,v,w,h)=>{
    ctx.fillStyle=color;
    ctx.fillRect(x+u*size/8,y+v*size/8,w*size/8,h*size/8);
  };
  block("#0c1529",0,0,8,8);
  if(token==="#"){
    block("#3d5074",0,0,7.7,7);
    block("#687fa7",0,0,7.7,1);
    block("#273952",0,5,7.7,2);
    return;
  }
  block(token==="@"?"#18525a":"#172641",.2,.2,7.6,7.6);
  if (typeof token === "string" && Object.hasOwn(abyssIcons, token)) {
    abyssIcons[token].forEach((row,v)=>{
      for(let u=0;u<row.length;u++) {
        const ch = row[u];
        if(ch!=="." && Object.hasOwn(abyssInk, ch)) block(abyssInk[ch],u,v,1.04,1.04);
      }
    });
  }
}

// Expose only the merchant's current stock and current inventory indices.
export function abyssPanelActions(text) {
  const actions=[];
  for (const [,id,price,count] of text.matchAll(/^([a-z0-9_]+): (\d+)g \(stock (\d+)\)$/gm)) {
    if(Number(count)>0) actions.push(["buy "+id,"Buy "+id.replaceAll("_"," ")+" · "+price+"g"]);
  }
  for (const {name,command} of abyssItems(text))
    actions.push([command,(command.startsWith("use ")?"Use ":"Equip ")+name]);
  return actions;
}

// Input adapters for the Roc puzzles. Commands always go through the same
// guest, history, private save and replay hooks as keyboard play.
const puzzleGuides = new Map([
  ["lights-out","Switch off the entire board. A tap flips a lamp and its four neighbours."],
  ["eight-queens","Place eight queens without sharing a row, column or diagonal. Tap again to remove."],
  ["knight-tour","Visit every square once. The highlighted squares are your next legal jumps."],
  ["fifteen-puzzle","Slide a neighbouring tile into the gap. Put the numbers in order."],
  ["nonogram-picross","Fill the runs shown along the edges. Leave at least one space between runs."],
  ["sudoku","Select an empty square, then choose a digit. Each row, column and box uses 1–9 once."],
  ["akari-lightup","Light every floor tile. Keep lamps out of each other's beams and match the wall numbers."],
  ["hitori","Shade repeated digits without touching another shade or splitting the board."],
]);

export function puzzleCells(id,r,snapshot="",alternate=false) {
  if (!puzzleGuides.has(id) || !r) return null;
  const queens=id==="eight-queens", knight=id==="knight-tour", slide=id==="fifteen-puzzle";
  const n=queens?8:slide?4:id==="akari-lightup"?7:id==="sudoku"?9:id==="lights-out"?5:r.size;
  if (!Number.isInteger(n) || n<4 || n>15) return null;
  const cells=[],path=[];
  if (queens || knight) {
    const parts=snapshot.split(":");
    if (knight) {
      if(parts[0]!=="K1"+n || !/^\d+$/.test(parts[1])) return null;
      path.push(Number(BigInt(parts[1])%BigInt(n*n)));
    } else if (!parts[0].startsWith("Q1")) return null;
    const packed=knight?parts[2]:parts[0].slice(2);
    if (typeof packed!=="string" || !/^(?:\d\d)*$/.test(packed)) return null;
    for (let i=0;i<packed.length;i+=2) path.push(Number(packed.slice(i,i+2)));
    if (path.length!==(knight?r.visited:r.queens)) return null;
  }
  for (let i=0;i<n*n;i++){
    const y=Math.floor(i/n),x=i%n,spot=(y+1)+" "+(x+1),rc=""+y+x;
    const dx=j=>Math.abs(x-j%n),dy=j=>Math.abs(y-Math.floor(j/n));
    let text="",tone="",command="",label="";
    if (queens) {
      const placed=path.includes(i);
      const attacked=path.some(j=>j!==i&&(!dx(j)||!dy(j)||dx(j)===dy(j)));
      text=placed?"♛":attacked?"·":"";
      tone=placed?(attacked?"danger":"gold"):attacked?"muted":"";
      command=rc;label=placed?"Queen":attacked?"Attacked":"Open";
    } else if(knight) {
      const here=path.at(-1),visited=path.indexOf(i);
      const canJump=visited===-1 && dx(here)*dy(here)===2;
      text=here===i?"♞":visited!==-1?String(visited+1):canJump?"•":"";
      tone=canJump?"target":here===i?"gold":visited!==-1?"muted":"";
      if(canJump)command=rc;
      label=canJump?"Jump here":here===i?"Knight":text;
    } else if(slide){
      const tile=r.tiles?.[i],gap=r.tiles?.indexOf(0);
      if (!Number.isInteger(tile) || gap<0) return null;
      text=tile?String(tile):"";
      tone=tile===0?"hole":(tile===i+1?"target":"");
      if (tile && dx(gap)+dy(gap)===1) command="move "+tile;
      label=tile?"Tile "+tile:"Gap";
    } else if(id==="lights-out"){
      const lit=r.lights?.[y]?.[x]==="*";
      tone=lit?"gold":"muted";text=lit?"●":"○";label=lit?"On":"Off";
      command="press "+spot;
    } else if(id==="akari-lightup"){
      const ch=r.cells?.[i],coord="abcdefg"[y]+(x+1);
      if (!ch)return null;
      const wall=/\d/.test(ch);
      tone=wall?"wall":ch==="!"?"danger":ch==="@"?"gold":ch==="+"?"lit":"";
      text=wall?ch:ch==="!"?"!":ch==="@"?"☀":ch==="x"?"×":ch==="+"?"·":"";
      if(!wall)command=(ch===(alternate?"x":"@") || !alternate && ch==="!"?"clear ":alternate?"mark ":"bulb ")+coord;
      label=wall?"Wall "+ch:ch==="@"?"Lamp":ch==="+"?"Lit":ch==="!"?"Glare":ch==="x"?"Marked":"Dark";
    } else if(id==="sudoku"){
      const ch=r.cells?.[y]?.[x],fixed=r.givens?.[y]?.[x]!==".";
      if (!ch)return null;
      text=ch==="."?r.notes?.[i]||"":ch;
      tone=r.conflicts?.includes(i)?"danger":fixed?"wall":ch==="."&&text?"notes":"";
      if (!fixed)command="select "+spot;
      label=fixed?"Given "+ch:ch!=="."?"Placed "+ch:text?"Empty; notes "+[...text].join(", "):"Empty";
    } else if(id==="hitori"){
      const mark=r.marks?.[y]?.[x];
      text=r.digits?.[y]?.[x];
      if(!text)return null;
      tone=r.touching?.includes(i)?"danger":mark==="#"?"shade":mark==="o"?"target":r.duplicates?.includes(i)?"duplicate":"";
      command=(mark===(alternate?"o":"#")?"clear ":alternate?"circle ":"shade ")+spot;
      label=text+(mark==="#"?" shaded":mark==="o"?" kept":"");
    } else {
      const ch=r.cells?.[y]?.[x];
      if (!ch)return null;
      tone=ch==="#"?"target":"";text=ch==="x"?"×":"";
      command=(ch===(alternate?"x":"#")?"clear ":alternate?"mark ":"fill ")+spot;
      label=ch==="#"?"Filled":ch==="x"?"Marked":"Empty";
    }
    cells.push({text,tone,command,label});
  }
  return {n,cells};
}

// Notes is a presenter preference, separate from guest moves and score.
const sudokuNotesKey="id.sudoku.notes.v1";
function drawPuzzle(pre,id,r,send,state,snapshot) {
  if(id==="sudoku"){
    const deal=r.seed+":"+r.level;
    if(state.deal!==deal){
      state.deal=deal;
      state.alternate=false;
      try { state.alternate=localStorage.getItem(sudokuNotesKey)===deal; } catch {}
    }
  }
  const board=puzzleCells(id,r,snapshot,state.alternate);
  if (!board)return false;
  const {n,cells}=board,root=pre.closest("#surface");
  if(!root)return false;
  const make=(tag,cls,label="")=>{
    const el=document.createElement(tag);
    el.className=cls;el.textContent=label;
    return el;
  };
  const stage=make("div","touch-puzzle");
  stage.dataset.puzzle=id;
  const won=r.won || r.solved || ["tour_complete","solved"].includes(r.app_result?.outcome);
  const summary=r.app_result?.outcome==="dead_end"?"No jumps left. Undo to try another route.":
    won?"Solved! "+(r.picture||r.app_result?.summary||""):id==="lights-out"?r.lit+" lights left · "+r.moves+" moves · Par "+r.par:
    id==="hitori"?r.duplicates.length+" duplicates · "+(r.connected?"Connected":"Split board"):
    id==="akari-lightup"?r.lit+" / "+r.white+" lit · "+r.glare+" glare":r.app_result?.summary;
  const status=make("strong","puzzle-status",summary);
  status.setAttribute("role","status");
  const grid=make("div","puzzle-grid");
  grid.style.setProperty("--side",String(n));
  const clues=id==="nonogram-picross";
  if(clues){
    grid.append(make("span",""));
    for(const clue of r.col_clues)grid.append(make("span","puzzle-clue",clue.join("\n")||"0"));
  }
  function play(cmd,index) {
    send(cmd);
    root.querySelector('[data-puzzle-index="'+index+'"]')?.focus({preventScroll:true});
  }
  cells.forEach(({text,tone,command,label},i)=>{
    if(clues && i%n===0)grid.append(make("span","puzzle-clue",r.row_clues[i/n].join(" ")||"0"));
    const btn=make("button","puzzle-cell "+tone,text);
    btn.type="button";
    btn.dataset.puzzleIndex=String(i);
    btn.setAttribute("aria-label","Row "+(Math.floor(i/n)+1)+", column "+(i%n+1)+" · "+(label||"Empty"));
    if(i===r.selected)btn.setAttribute("aria-pressed","true");
    if(command)btn.onclick=()=>play(command,i);
    else btn.setAttribute("aria-disabled","true");
    grid.append(btn);
  });
  const tools=make("div","puzzle-actions");
  function action(label,cmd){
    const button=make("button","",label);
    button.type="button";
    button.onclick=()=>send(cmd);
    tools.append(button);
    return button;
  }
  const puzzleModes={"sudoku":"Notes","hitori":"Keep","akari-lightup":"Mark","nonogram-picross":"Mark"};
  const mode=typeof id==="string"&&Object.hasOwn(puzzleModes,id)?puzzleModes[id]:undefined;
  if(mode){
    const toggle=action(mode,"");
    toggle.setAttribute("aria-pressed",String(!!state.alternate));
    toggle.onclick=()=>{
      state.alternate=!state.alternate;
      if(id==="sudoku"){
        try {
          if(state.alternate)localStorage.setItem(sudokuNotesKey,state.deal);
          else localStorage.removeItem(sudokuNotesKey);
        } catch {}
      }
      drawPuzzle(stage,id,r,send,state,snapshot);
      root.querySelector(".puzzle-actions button")?.focus({preventScroll:true});
    };
  }
  if(id==="sudoku"){
    for(let d=1;d<=9;d++)action(String(d),(state.alternate?"n":"")+d).disabled=!cells[r.selected]?.command;
    action("Erase","0").disabled=!cells[r.selected]?.command;
  }
  if (["knight-tour","eight-queens","akari-lightup"].includes(id))action("Undo","undo");
  action("Reset",id==="fifteen-puzzle"?"restart":"reset");
  if (id==="knight-tour")for(const size of [5,6,8])action(size+"×"+size,"size "+size);
  if (id==="akari-lightup" || id==="fifteen-puzzle")action("Next puzzle","new");
  stage.onkeydown=e=>{
    if(e.ctrlKey||e.altKey||e.metaKey||e.isComposing)return;
    if (id==="sudoku" && /^[0-9]$/.test(e.key)) {
      e.preventDefault();
      play((state.alternate && e.key!=="0"?"n":"")+e.key,r.selected);
      return;
    }
    const i=Number(e.target.dataset.puzzleIndex);
    if (!Number.isInteger(i))return;
    const nav={ArrowLeft:i-1,ArrowRight:i+1,ArrowUp:i-n,ArrowDown:i+n};
    const next=typeof e.key==="string"&&Object.hasOwn(nav,e.key)?nav[e.key]:undefined;
    if (next!==undefined){
      e.preventDefault();
      grid.querySelector('[data-puzzle-index="'+next+'"]')?.focus();
    }
  };
  stage.append(status,grid,tools,make("p","puzzle-guide",puzzleGuides.get(id)));
  root.replaceChildren(stage);
  return true;
}

// Only a pending gesture or incomplete guess lives in the interface. Each
// completed move goes through the guest so saves, history and replays agree.
const deckGuides=new Map([
  ["traffic-jam","Slide the red car to the right exit. Drag a vehicle, or select it and tap a highlighted space. Each slide costs one move."],
  ["word-search","Drag through the letters or tap the two ends. Words can run backwards and diagonally."],
  ["prism-match","Swap neighbouring gems to line up three or more of a kind. Chain cascades to reach the stage target."],
  ["pair-paths","Draw from one letter to its twin. Cover every tile. Crossing another path cuts it short. Trace back to undo a step."],
  ["hex-minesweeper","Each number counts mines in the six adjoining hexes. Flag mines, then tap a number to open its remaining neighbours."],
  ["mastermind","Crack the four-colour code in ten guesses. Colours can repeat. A solid dot means exact, a ring means right colour in another position."],
]);
export const usesPuzzleDeck=id=>deckGuides.has(id)||tabletopGuides.has(id);

const lineIndex=(n,i)=>[Math.floor(i/n),i%n];
const position=(n,i)=>lineIndex(n,i).map(x=>x+1).join(",");
const adjacent=(n,a,b)=>Math.abs(a%n-b%n)+Math.abs(Math.floor(a/n)-Math.floor(b/n))===1;
const bounded=(n,i)=>Number.isInteger(i)&&i>=0&&i<n*n;

export function wordLine(a,b){
  if(!bounded(10,a)||!bounded(10,b))return [];
  const dx=b%10-a%10,dy=Math.floor(b/10)-Math.floor(a/10);
  if(dx&&dy&&Math.abs(dx)!==Math.abs(dy))return [];
  return Array.from({length:Math.max(Math.abs(dx),Math.abs(dy))+1},(_,i)=>a+i*(Math.sign(dx)+10*Math.sign(dy)));
}

export function trafficMoves(rows,car){
  const moves=new Map();
  if(!car||rows.length!==6)return moves;
  const {horizontal:h,row,col,length,id}=car;
  for(const sign of [-1,1]){
    const direction=h ? sign<0?"l":"r" : sign<0?"u":"d";
    for(let step=1;step<6;step++){
      const offset=sign===1?length-1+step:-step;
      const x=col+(h?offset:0),y=row+(h?0:offset);
      if(rows[y]?.[x]!==".")break;
      moves.set(y*6+x,id+direction+step);
    }
  }
  return moves;
}

// A settled checkpoint has no existing runs. Checking just the swapped
// squares finds a legal suggestion without modifying the random stream.
export function prismHints(board){
  if(!/^[1-6]{36}$/.test(board))return [];
  const cells=[...board],moves=[];
  function run(i){
    const [y,x]=lineIndex(6,i);
    return [[1,0],[0,1]].some(([dx,dy])=>{
      let length=1;
      for(const sign of [-1,1]){
        for(let s=sign; s>=-2 && s<=2; s+=sign){
          const u=x+s*dx,v=y+s*dy;
          if(u<0||u>=6||v<0||v>=6||cells[v*6+u]!==cells[i])break;
          length++;
        }
      }
      return length>=3;
    });
  }
  for(let i=0;i<36;i++)for(const j of [i+1,i+6]){
    if(j>=36||!adjacent(6,i,j)||cells[i]===cells[j])continue;
    [cells[i],cells[j]]=[cells[j],cells[i]];
    if(run(i)||run(j))moves.push([i,j]);
    [cells[i],cells[j]]=[cells[j],cells[i]];
  }
  return moves;
}

// Join coalesced pointer samples on a single row or column. Backtracking
// trims the line, and another pair's endpoint can never be overwritten.
export function tracePair(rows,trail,to){
  const n=rows.length,last=trail.at(-1);
  if(!bounded(n,last)||!bounded(n,to)||!bounded(n,trail[0]))return trail;
  const mark=i=>rows[Math.floor(i/n)]?.[i%n];
  const start=mark(trail[0]);
  if(!/^[A-Z]$/.test(start))return trail;
  const old=trail.indexOf(to);
  if(old!==-1)return trail.slice(0,old+1);
  if(last%n!==to%n && Math.floor(last/n)!==Math.floor(to/n))return trail;
  const path=trail.slice(),step=last%n===to%n?n:1;
  for(let i=last;i!==to;){
    if(i!==path[0]&&mark(i)===start)break;
    i+=Math.sign(to-last)*step;
    if(mark(i)!==start&&/[A-Z]/.test(mark(i)))break;
    if(path.includes(i))path.length=path.indexOf(i)+1;
    else path.push(i);
  }
  return path;
}

const pegNames={R:"Red",O:"Orange",Y:"Yellow",G:"Green",B:"Blue",P:"Purple"};
const gemNames=["","Ruby","Amber","Emerald","Cyan","Violet","Pearl"];
const gemShapes=["","◆","▲","⬟","●","✦","■"];
const inks=["#fa8081","#ffb459","#8fe7af","#62d8ff","#c9a3ff","#ff9cdd","#ffe271","#8de6dc"];
const shade=letter=>inks[(letter.toUpperCase().charCodeAt(0)-65)%inks.length];

function drawDeck(pre,id,r,send,state){
  const root=pre.closest("#surface");
  if(!root)return false;
  if(tabletopGuides.has(id))return drawTabletop(root,id,r,send,state);
  if(r?.app_id!==id)return false;
  const cars=id==="traffic-jam", gems=id==="prism-match", words=id==="word-search",
    paths=id==="pair-paths", hex=id==="hex-minesweeper", code=id==="mastermind";
  const n=hex?2*r.radius+1:paths?r.size:words?10:6;
  const board=gems?r.board_checkpoint?.split(":").at(-1):words?r.board:
    cars?r.rows?.join(""):paths?r.grid?.join(""):hex?r.board?.join(""):"";
  if(!Number.isInteger(n)||n<5||n>11||typeof board!=="string"||
    (!code && board.length!==(hex?1+3*r.radius*(r.radius+1):n*n))||
    (gems&&!/^[1-6]{36}$/.test(board))||(code&&!Array.isArray(r.guesses)))return false;
  const key=[r.seed,r.episode,r.code,r.guesses?.length,r.moves,board,r.found?.length,r.status].join("/");
  if(key!==state.key){
    state.key=key;
    state.anchor=null;
    state.draft="";
    state.hint=[];
    if(!r.moves){state.flag=false;state.car=null}
    if(paths && state.path && !r.paths.includes(pairText(state.path)))state.path=null;
  }
  function make(tag,cls,text=""){
    const node=document.createElement(tag);
    node.className=cls;node.textContent=text;
    return node;
  }
  const stage=make("div","touch-puzzle puzzle-deck");
  stage.dataset.puzzle=id;
  const summary=make("strong","puzzle-status");
  const tools=make("div","puzzle-actions");
  // Keep Mastermind separate from the card editor's fixed-height deck-tools.
  const group=make("div",code?"puzzle-deck-tools":"deck-tools");
  const grid=make("div","puzzle-grid deck-grid");
  const message=make("div","deck-note");
  const guide=make("p","puzzle-guide",deckGuides.get(id));
  message.setAttribute("role","status");
  grid.style.setProperty("--side",n);
  group.append(summary,message,tools,guide);
  stage.append(grid,group);
  const won=r.won||r.status==="won"||r.app_result?.outcome==="won";
  const stopped=won||r.status==="lost"||r.phase==="out_of_moves"||r.app_result?.outcome==="lost";
  function action(title,fn,where=tools){
    const button=make("button","",title);
    button.type="button";button.onclick=fn;where.append(button);
    return button;
  }
  const note=text=>{message.textContent=text};
  function move(cmd,index){
    // Also clear an unsubmitted selection when restarting a fresh board.
    if(["restart","reset","new","seed","episode"].includes(cmd.split(" ")[0])){
      state.key=null;
      state.path=null;
      state.car=null;
    }
    send(cmd);
    const after=root.querySelector(".puzzle-deck");
    if(!after)return;
    if(code)after.focus({preventScroll:true});
    if(index!=null)after.querySelector('[data-cell="'+index+'"]')?.focus({preventScroll:true});
  }
  const play=(label,command)=>action(label,()=>move(command));
  function pairText(path){
    const letter=board[path[0]]?.toLowerCase();
    return letter+": "+path.map(i=>position(n,i)).join(" ");
  }
  const freshSeed=(Number(r.seed)%1000000+1)%1000000;
  if(code){
    grid.classList.add("deck-guesses");
    function pegs(text,line,label){
      for(const c of text){
        const peg=make("span","deck-peg",c==="."?"·":c);
        peg.dataset.peg=c;
        peg.setAttribute("aria-label",typeof c==="string"&&Object.hasOwn(pegNames,c)?pegNames[c]:"Empty");
        line.append(peg);
      }
      if(label)line.setAttribute("aria-label",label);
    }
    summary.textContent=won?"Solved in "+r.guesses.length+" guesses":stopped?"Code revealed":r.rows_left+" guesses left";
    const rows=make("div","deck-history");
    r.guesses.forEach((guess,k)=>{
      const line=make("div","deck-row");
      const [exact,other]=r.scores[k];
      line.append(make("small","",k+1));
      pegs(guess,line,guess+" · "+exact+" exact, "+other+" misplaced");
      line.append(make("strong","deck-rating","●".repeat(exact)+"○".repeat(other)+"·".repeat(4-exact-other)));
      rows.append(line);
    });
    const draft=make("div","deck-row current");
    grid.append(rows,draft);
    if(stopped){
      pegs(r.secret,draft,"Code "+r.secret);
      note(won?"All four positions correct.":"The answer is "+r.secret+".");
    }else{
      const palette=make("div","deck-palette");
      grid.append(palette);
      const update=()=>{
        draft.replaceChildren();
        pegs(state.draft.padEnd(4,"."),draft,"Guess "+state.draft);
        submit.disabled=state.draft.length!==4;
        remove.disabled=!state.draft;
        for(const button of palette.children)button.disabled=!submit.disabled;
      };
      const add=letter=>{if(state.draft.length<4){state.draft+=letter;update()}};
      for(const [letter,name] of Object.entries(pegNames)){
        const btn=action(letter,()=>add(letter),palette);
        btn.dataset.peg=letter;btn.setAttribute("aria-label",name);
        btn.className="deck-peg";
      }
      const remove=action("Erase",()=>{state.draft=state.draft.slice(0,-1);update()});
      const submit=action("Check guess",()=>move("guess "+state.draft));
      submit.classList.add("primary");
      update();
      const score=r.scores.at(-1);
      note(score?score[0]+" exact · "+score[1]+" misplaced":"Choose four colours. Press Enter to check.");
      stage.onkeydown=e=>{
        if(e.ctrlKey||e.altKey||e.metaKey||e.isComposing)return;
        const letter=e.key.toUpperCase();
        if(Object.hasOwn(pegNames,letter))add(letter);
        else if(e.key==="Backspace")remove.click();
        else if(e.key==="Enter" && (e.target===stage||e.target===root||e.target.dataset.peg))submit.click();
        else return;
        e.preventDefault();
      };
    }
    const candidateCount=Number.isSafeInteger(r.candidates)&&r.candidates>=0 ? " · "+r.candidates+" candidates" : "";
    if(!stopped){
      const feedback=r.last_msg;
      if(typeof feedback==="string" && /^(?:SUGGEST |AUTO |HINT |UNDO |ERROR:)/.test(feedback))note(feedback);
      summary.textContent+=candidateCount;
    }
    function assist(label,command){
      const button=action(label,()=>{
        move(command);
        root.querySelector('.puzzle-deck [data-assist="'+command+'"]')?.focus({preventScroll:true});
      });
      button.dataset.assist=command;
      return button;
    }
    if(!stopped){
      assist("Suggest","suggest");
      assist("Auto guess","auto");
      assist("Hint (−150 score)","hint").disabled=r.hints>=2;
    }
    if(r.guesses.length && (!stopped || (!won && r.rows_left===0)))assist("Undo (−50 score)","undo");
    if(won)assist("Next code","next");
    play(stopped?"Try again":"Restart","restart");play("New code","new");
    stage.tabIndex=0;
    root.replaceChildren(stage);
    rows.scrollTop=rows.scrollHeight;
    return true;
  }

  const nodes=[],coords=[],visited=new Set();
  const hints=gems?prismHints(board):[];
  const carList=cars?r.cars:[];
  const activeCar=()=>carList.find(c=>c.id===state.car);
  const pathSets=paths?r.paths.map(raw=>raw.slice(2).trim().split(" ").filter(Boolean).map(token=>{
    const [row,col]=token.split(",").map(Number);
    return (row-1)*n+col-1;
  })):[];
  function decoratePath(path){
    const ink=shade(board[path[0]]);
    path.forEach((i,k)=>{
      const node=nodes[i];
      node.style.setProperty("--ink",ink);
      node.dataset.path="1";
      for(const j of [path[k-1],path[k+1]]){
        if(j==null)continue;
        const side=j===i-1?"w":j===i+1?"e":j<i?"n":"s";
        node.append(make("i","deck-join "+side));
      }
    });
  }
  if(cars){
    summary.textContent=r.name+" · "+r.moves+" moves · Par "+r.par;
    grid.classList.add("deck-street");
    note(won ? (r.moves===r.par?"Perfect! ":"")+"Exit clear.": "Free the red car →");
    play("Undo","undo");play("Restart","restart");
    play("Next lot","episode "+(r.episode%r.episodes+1));
  }else if(words){
    summary.textContent=r.found.length+" / "+r.words.length+" found";
    const targets=make("div","deck-targets");
    for(const word of r.words){
      const found=r.found.includes(word);
      if(found)r.placements.find(p=>p.word===word)?.cells.forEach(i=>visited.add(i));
      targets.append(make("span",found?"found":"",word));
    }
    note(won?"You found the whole constellation!":"Find the hidden space words");
    group.insertBefore(targets,tools);
    play("Restart","reset");
  }else if(gems){
    summary.textContent="Stage "+r.stage+" · "+r.score+" points · "+r.moves_left+" moves left";
    const meter=make("progress","deck-progress");
    meter.max=r.stage_target;meter.value=r.stage_score;meter.setAttribute("aria-label","Stage progress");
    group.insertBefore(meter,message);
    note(stopped?"Out of moves":r.stage_score+" / "+r.stage_target+" · Best combo ×"+r.best_combo);
    if(!stopped){
      if(r.pending)play("Continue cascade","resolve");
      else if(!r.legal_moves)play("Shuffle","shuffle");
      else action("Hint",()=>{
        state.hint=hints[0]??[];state.anchor=null;
        mark(state.hint);note("Swap the two outlined gems");
      });
    }
    play("Undo","undo");play("Restart","reset");play("New gems","seed "+freshSeed);
  }else if(paths){
    summary.textContent=r.joined+" / "+r.pairs+" connected · "+r.filled+" / "+n*n+" tiles";
    note(won?"Perfect coverage!":"Start at a letter");
    grid.classList.add("deck-paths");
    action("Clear path",()=>{
      if(!state.path?.length){note("Select a path to clear it");return}
      const letter=board[state.path[0]];
      state.path=null;
      move("clear "+letter.toLowerCase());
    });
    play("Restart","reset");play("New board","new "+freshSeed+" "+n);
  }else if(hex){
    summary.textContent=r.mines+" mines · "+(board.match(/F/g)||[]).length+" flags · "+r.revealed+" clear";
    note(won?"All safe cells cleared!":stopped?"Mine hit. Try another route.":state.flag?"Flag mode · tap a covered cell":r.revealed?"Reveal or press F to flag":"Your first reveal is safe");
    grid.classList.add("deck-honeycomb");
    const flag=action("Flag",()=>{
      state.flag=!state.flag;
      flag.setAttribute("aria-pressed",String(state.flag));
      note(state.flag?"Flag mode · tap a covered cell":"Tap to reveal");
    });
    flag.setAttribute("aria-pressed",String(!!state.flag));
    flag.disabled=stopped;
    play("Restart","reset");play("New field","new "+freshSeed+" "+r.radius);
  }
  function mark(list=[]){
    nodes.forEach((node,i)=>node.classList.toggle("deck-picked",list.includes(i)));
  }
  const trafficCellPosition=i=>"Row "+coords[i][0]+", column "+coords[i][1];
  function pickCar(id){
    state.car=id;
    const moves=trafficMoves(r.rows,activeCar());
    const targets=[];
    nodes.forEach((node,i)=>{
      const isCar=board[i]!==".", selected=board[i]===id, legal=moves.has(i);
      node.classList.toggle("deck-destination",legal);
      node.classList.toggle("deck-picked",selected);
      if(isCar)node.setAttribute("aria-pressed",String(selected));
      const where=trafficCellPosition(i);
      const label=isCar?"Car "+board[i]:legal?"Lane · move Car "+id+" here":"Lane";
      node.setAttribute("aria-label",where+" · "+label);
      if(legal)targets.push(where.toLowerCase());
    });
    note(targets.length?"Car "+id+" · Legal destinations: "+targets.join("; "):"Car "+id+" is blocked");
  }
  function startPath(i){
    const existing=pathSets.find(path=>path.includes(i));
    if(existing)return existing.slice(0,existing.indexOf(i)+1);
    return /[A-Z]/.test(board[i])?[i]:[];
  }
  function trace(path,i){
    return tracePair(r.grid,path,i);
  }
  function commitPath(path){
    if(!path?.length){note("Start on a letter or an existing line");return}
    state.path=path;
    move("draw "+pairText(path).replace(":",""),path.at(-1));
  }
  function choose(i,right=false){
    if(stopped||!nodes[i])return;
    if(hex){
      const tile=board[i];
      if(tile==="." || (right && tile!=="F"&&tile!=="#"))return;
      const cmd=tile==="F"||tile==="#"&&(right||state.flag)?"flag":tile==="#"?"reveal":"chord";
      move(cmd+" "+coords[i].join(" "),i);
      return;
    }
    if(cars){
      if(board[i]!=="."){pickCar(board[i]);return}
      const cmd=trafficMoves(r.rows,activeCar()).get(i);
      if(cmd)move(cmd,i);
      else note("Select a vehicle, then move it along its lane");
      return;
    }
    if(paths){
      const extended=state.path?.length?trace(state.path,i):[];
      if(extended.length && extended.at(-1)===i)commitPath(extended);
      else commitPath(startPath(i));
      return;
    }
    const a=state.anchor;
    if(a===null||i===a){
      state.anchor=a===i?null:i;state.hint=[];
      mark([state.anchor]);
      return;
    }
    if(words){
      const line=wordLine(a,i);
      const token=line.map(j=>board[j]).join("");
      if(!r.words.includes(token)&&!r.words.includes([...token].reverse().join(""))){
        note(line.length?"Try a different word":"Choose a straight line");
        state.anchor=null;mark();return;
      }
      state.anchor=null;
      move("select "+a+" "+i,i);
    }else if(gems){
      if(!adjacent(6,a,i)){state.anchor=i;mark([i]);return}
      if(!hints.some(pair=>pair.includes(a)&&pair.includes(i))){
        note("That swap won’t make a match");state.anchor=null;mark();return;
      }
      state.anchor=null;
      move("swap "+[...lineIndex(6,a),...lineIndex(6,i)].join(" "),i);
    }
  }
  const rows=hex?r.board:Array.from({length:n},(_,i)=>board.slice(i*n,(i+1)*n));
  for(const [y,row] of rows.entries()){
    const line=hex?make("div","deck-hex-row"):grid;
    if(hex)grid.append(line);
    for(const [x,c] of [...row].entries()){
      const i=nodes.length;
      const node=action("",()=>choose(i),line);
      node.className="puzzle-cell";node.dataset.cell=i;
      node.tabIndex=i===0?0:-1;
      let label=c;
      if(cars){
        const car=carList.find(a=>a.id===c);
        label=car?"Car "+c:"Lane";
        if(car){
          node.setAttribute("aria-pressed","false");
          const head=x===car.col&&y===car.row;
          node.style.setProperty("--ink",c==="X"?"#ff675f":shade(c));
          node.dataset.vehicle=car.horizontal?"across":"down";
          node.dataset.part=head?"front":x-car.col+y-car.row===car.length-1?"rear":"middle";
          if(head)node.textContent=c;
        }else if(y===r.exit_row && x===5)node.textContent="→";
      }else if(hex){
        label=c==="#"?"Covered":c==="F"?"Flagged":c==="X"||c==="*"?"Mine":c==="."?"Empty":c+" adjacent";
        node.dataset.hex=c;node.textContent=c==="#"||c==="."?"":c==="F"?"⚑":c==="*"?"✹":c;
        node.oncontextmenu=e=>{e.preventDefault();choose(i,true)};
      }else if(paths){
        if(/[A-Z]/.test(c)){
          node.style.setProperty("--ink",shade(c));
          node.append(make("b","deck-end",c));
        }
        label=c==="."?"Space":/[A-Z]/.test(c)?"Endpoint "+c:"Path "+c;
      }else if(words){
        node.textContent=c;
        if(visited.has(i))node.classList.add("target");
      }else if(gems){
        const gem=make("span","deck-gem",gemShapes[c]);
        gem.dataset.gem=c;node.append(gem);
        label=gemNames[c];
      }
      node.setAttribute("aria-label","Row "+(y+1)+", column "+(x+1)+" · "+label);
      nodes.push(node);
      coords.push([y+1,x+1]);
    }
  }
  if(paths){
    pathSets.filter(path=>path.length).forEach(decoratePath);
    if(state.path?.length)mark([state.path.at(-1)]);
  }else if(cars&&state.car&&!stopped)pickCar(state.car);
  else if(state.anchor!=null)mark([state.anchor]);
  else if(state.hint?.length)mark(state.hint);
  if(!hex && !stopped) {
    // Commit a swipe once on release. Touch capture lets a fast gesture span
    // several cells without re-rendering the board under the moving finger.
    let drag;
    const cellAt=e=>Number(document.elementFromPoint(e.clientX,e.clientY)?.closest("[data-cell]")?.dataset.cell);
    grid.onpointerdown=e=>{
      if(!e.isPrimary || e.button!==0)return;
      const start=cellAt(e);
      if(!nodes[start])return;
      try{grid.setPointerCapture?.(e.pointerId);}catch{}
      drag={start,at:start,id:e.pointerId,path:paths?startPath(start):null};
    };
    grid.onpointermove=e=>{
      if(!drag||drag.id!==e.pointerId)return;
      const i=cellAt(e);
      if(!nodes[i]||drag.at===i)return;
      drag.at=i;
      if(paths){
        drag.path=trace(drag.path,i);mark(drag.path);
      }else if(cars){
        if(board[drag.start]!==".")pickCar(board[drag.start]);
      }else mark(words?wordLine(drag.start,i):[drag.start,i]);
    };
    grid.onpointercancel=()=>{drag=null;mark()};
    grid.onpointerup=e=>{
      if(!drag||drag.id!==e.pointerId)return;
      const {start,path}=drag,i=cellAt(e);
      drag=null;
      if(!nodes[i]){mark();return}
      if(start===i)choose(i);
      else if(paths)commitPath(trace(path,i));
      else if(cars){
        const car=carList.find(c=>c.id===board[start]);
        if(!car)return;
        pickCar(car.id);
        const step=car.horizontal?i%n-start%n:Math.floor(i/n)-Math.floor(start/n);
        const moves=trafficMoves(r.rows,car);
        const stride=car.horizontal?1:n,first=car.row*n+car.col;
        for(let d=Math.abs(step);d;d--){
          const cmd=moves.get(first+(step<0?-d:car.length-1+d)*stride);
          if(cmd){move(cmd,i);break}
        }
      }else {state.anchor=start;choose(i)}
    };
    // Pointer capture retargets native clicks to the grid. Keep keyboard
    // activation and screen reader synthesized clicks on the buttons.
    grid.addEventListener("click",e=>{if(e.detail>0)e.stopPropagation()},true);
  }
  grid.onfocusin=e=>{
    if(!e.target.hasAttribute("data-cell"))return;
    for(const node of nodes)node.tabIndex=node===e.target?0:-1;
  };
  stage.onkeydown=e=>{
    if(e.ctrlKey||e.altKey||e.metaKey||e.isComposing)return;
    const i=e.target===root?0:Number(e.target.dataset.cell);
    if(!nodes[i])return;
    if(e.target===root && (e.key==="Enter"||e.key===" ")){
      e.preventDefault();
      nodes[i].focus({preventScroll:true});
      choose(i);
      return;
    }
    if(hex&&e.key.toLowerCase()==="f"){e.preventDefault();choose(i,true);return}
    const deltas={ArrowRight:[0,1],ArrowDown:[1,0],ArrowLeft:[0,-1],ArrowUp:[-1,0]};
    const delta=typeof e.key==="string"&&Object.hasOwn(deltas,e.key)?deltas[e.key]:undefined;
    if(!delta)return;
    e.preventDefault();
    const [y,x]=coords[i],row=y+delta[0],col=Math.min(rows[row-1]?.length??0,x+delta[1]);
    const next=coords.findIndex(([a,b])=>a===row&&b===col);
    nodes[next]?.focus({preventScroll:true});
  };
  root.replaceChildren(stage);
  return true;
}

// Gestures resolve to one command on release. Consume the compatibility
// click following a swipe so it cannot spend a second turn or move back.
export function abyssSwipe(dx,dy){
  if(Math.max(Math.abs(dx),Math.abs(dy))<22)return "";
  return Math.abs(dx)>Math.abs(dy)?(dx<0?"a":"d"):(dy<0?"w":"s");
}
function abyssGestures(canvas,send){
  let origin=null,swiped=false;
  canvas.addEventListener("pointerdown",e=>{
    if(e.button!==0||!e.isPrimary)return;
    swiped=false;
    origin={x:e.clientX,y:e.clientY,id:e.pointerId};
    try{canvas.setPointerCapture?.(e.pointerId);}catch{}
  });
  canvas.addEventListener("pointercancel",()=>{origin=null;swiped=false});
  canvas.addEventListener("pointerup",e=>{
    if(!origin||origin.id!==e.pointerId)return;
    const key=abyssSwipe(e.clientX-origin.x,e.clientY-origin.y);
    origin=null;
    swiped=!!key;
    if(key)send(key);
  });
  canvas.addEventListener("click",e=>{
    if(swiped&&e.detail){swiped=false;e.stopImmediatePropagation()}
  },true);
}

const abyssSkills={warden:"Aegis Bash",arcanist:"Void Bolt",scout:"Shadow Step",artificer:"Turret Pulse"};
const prettify=s=>s.replaceAll("_"," ").replace(/(^| )\w/g,c=>c.toUpperCase());
const slotKeys={Wpn:"weapon",Arm:"armor",Hlm:"helm",Rng:"ring",Trk:"trinket",Tol:"tool"};
function abyssNode(tag,cls,text=""){
  const el=document.createElement(tag);
  el.className=cls;el.textContent=text;
  return el;
}
function abyssHud(r,send,vitals){
  const hud=abyssNode("div","abyss-hud");
  const hero=abyssNode("div","abyss-hero");
  hero.append(abyssNode("strong","","F"+r.floor+" · "+prettify(r.biome)));
  const current=r.class.toLowerCase();
  if(r.turns===0 || r.phase!=="in_progress"){
    const pick=abyssNode("select","abyss-class");
    pick.setAttribute("aria-label","Choose class");
    for(const [id,skill] of Object.entries(abyssSkills)){
      const option=abyssNode("option","",prettify(id)+" · "+skill);
      option.value=id;option.selected=id===current;
      pick.append(option);
    }
    pick.onchange=()=>send("class "+pick.value);
    hero.append(pick);
  }else hero.append(abyssNode("span","",prettify(current)+" · Turn "+r.turns));
  const health=abyssNode("div","abyss-health");
  const bar=abyssNode("progress","");
  bar.max=r.max_hp;bar.value=r.hp;bar.setAttribute("aria-label","Health");
  health.append(bar,abyssNode("strong","",r.hp+" / "+r.max_hp+" HP"));
  const stats=abyssNode("div","abyss-stats");
  for(const text of [r.shield+" shield",r.mana+" mana",r.stamina+" stamina",r.gold+" gold"])stats.append(abyssNode("span","",text));
  const rating=abyssNode("small","abyss-rating",[vitals.match(/ATK \d+\s+DEF \d+/)?.[0],r.score+" pts","Heat "+r.heat].filter(Boolean).join(" · "));
  hud.append(hero,health,stats,rating);
  return hud;
}

export function abyssItems(text){
  const items=[];
  for(const [,index,name,count,weight] of text.matchAll(/^(\d+): (.+?) x(\d+) \(wt (\d+)\)$/gm)){
    const use=/tonic/i.test(name)?"tonic":/ether/i.test(name)?"ether":name==="Ward Scroll"?"ward":"";
    items.push({index,name,count,weight,command:use?"use "+use:"equip "+index});
  }
  return items;
}

// Guest panels carry stock and slot indices which can change after every
// action. Rebuild from the current frame instead of caching inventory.
export function abyssPanel(surface,text,r,send){
  if(!r?.class||!r.biome)return false;
  const lines=text.trim().split(/\r?\n/);
  const body=lines.slice(2,-2);
  const first=body[0]??"";
  const bag=first.startsWith("EQUIPPED:"),shop=first.startsWith("VESPERA"),
    quests=first.startsWith("QUESTS"),history=first.startsWith("RUN HISTORY:");
  if(!bag&&!shop&&!quests&&!history)return false;
  const panel=abyssNode("section","abyss-panel");
  const top=abyssNode("div","abyss-hero");
  top.append(abyssNode("strong","",bag?"Equipment & bag":shop?"Vespera · "+r.gold+" gold":quests?"Quests":"Run history"));
  const action=(parent,label,cmd,disabled=false)=>{
    const button=abyssNode("button","",label);
    button.type="button";button.dataset.action=cmd;
    button.disabled=disabled;
    button.onclick=()=>send(cmd);
    parent.append(button);
    return button;
  };
  action(top,"Return to map","map");
  const notice=abyssNode("p","abyss-notice",lines.at(-2));
  notice.setAttribute("role","status");
  panel.append(top,notice);
  function row(name,detail){
    const entry=abyssNode("div","abyss-entry");
    const title=abyssNode("div","");
    title.append(abyssNode("strong","",name),abyssNode("small","",detail));
    entry.append(title);panel.append(entry);
    return entry;
  }
  const ended=r.phase!=="in_progress";
  if(bag){
    for(const [,slot,name] of first.matchAll(/(Wpn|Arm|Hlm|Rng|Trk|Tol): ([^|]+)/g)){
      if(name.trim()==="-")continue;
      const entry=row(name.trim(),prettify(slotKeys[slot]));
      action(entry,"Remove","unequip "+slotKeys[slot],ended);
    }
    const items=abyssItems(text);
    panel.append(abyssNode("strong","abyss-section",items.length?"Bag · "+items.length+" / 12 slots":"Empty bag"));
    for(const {index,name,count,weight,command} of items){
      const entry=row(name+" ×"+count,weight+" wt each");
      action(entry,command.startsWith("use ")?"Use":"Equip",command,ended);
      const drop=action(entry,"Drop","drop "+index,ended);
      drop.onclick=()=>{
        if(drop.dataset.armed)return send("drop "+index);
        drop.dataset.armed="1";drop.textContent="Confirm";
      };
      drop.onblur=()=>{delete drop.dataset.armed;drop.textContent="Drop"};
    }
  }else if(shop){
    panel.append(abyssNode("small","",first.slice(8)));
    for(const line of body.slice(1)){
      const match=/^([a-z0-9_]+): (\d+)g \(stock (\d+)\)$/.exec(line);
      if(!match)continue;
      const [,name,price,count]=match;
      const entry=row(prettify(name),count+" left");
      action(entry,"Buy · "+price+"g","buy "+name,ended||!Number(count)||Number(price)>r.gold);
    }
    if(body.includes("(no stock)"))row("Sold out","Return later");
    action(panel,"Talk to Vespera","talk",ended);
  }else if(quests){
    const objectives=body.slice(1).map(line=>line.trim()).filter(Boolean);
    panel.append(abyssNode("small","",first.slice(7).trim()));
    for(const line of objectives){
      const match=/^\[(\w+)\]\s*(.+)/.exec(line);
      if(match)row(match[2],prettify(match[1]));
      else row(line,"");
    }
    if(!objectives.length){
      const entry=row("No quests available","Talk to Vespera or explore the next floor.");
      action(entry,"Talk","talk",ended);
    }
  }else{
    panel.append(abyssNode("p","",first.slice(13)),abyssNode("p","",body[1]));
    for(const [,perk,cost] of (body[2]??"").matchAll(/([a-z_]+)\((\d+)\)/g)){
      const unlocked=body[1].includes(perk);
      const entry=row(prettify(perk),unlocked?"Unlocked":cost+" shards");
      if(!unlocked)action(entry,"Unlock","unlock "+perk,Number(cost)>r.shards);
    }
    action(panel,"Fallen adventurers","ghosts");
  }
  surface.replaceChildren(panel);
  return true;
}

// Only render guest records. The player keeps a pending gesture or
// selection, and the guest validates and records every completed move.
const tabletopGuides=new Map([
  ["peg-solitaire","Jump over one peg into a hole to remove the middle peg. Leave one in the centre for a perfect finish."],
  ["hashi-bridges","Join islands horizontally or vertically. Repeat a link to double it, then remove it. Match every number in one connected network without crossing."],
  ["mahjong-solitaire","Pair uncovered tiles with a free side. Flowers match any flower and seasons match any season. The large tray mirrors the free tiles above."],
  ["mirror-lasers","Light every crystal. Tap a mirror to redirect light. A splitter sends one ray straight ahead and one around the corner in the arrow’s direction."],
  ["set-daily","Choose three cards. For each trait, all three must match or all must differ. Check shape, colour, fill and count separately."],
]);

export function pegJumps(rows) {
  const cells=rows.join(""),jumps=[];
  if(cells.length!==49)return jumps;
  for(let i=0;i<49;i++){
    if(!"o@".includes(cells[i]))continue;
    for(const d of [-7,7,-1,1]){
      const end=i+2*d;
      if(!bounded(7,end)||Math.abs(i%7-end%7)>2)continue;
      if("o@".includes(cells[i+d])&&".+".includes(cells[end]))jumps.push([i,end]);
    }
  }
  return jumps;
}

// Stored bridge counts belong to the left or upper island. Stop at the
// nearest island so an occupied link can never extend through a third one.
export function bridgeLayout(numbers,bridges) {
  const edges=[],degree=Array(49).fill(0);
  const counts=bridges.split("/");
  for(let start=0;start<49;start++){
    if(!Number(numbers[start]))continue;
    for(const step of [1,7]){
      for(let end=start+step;end<49;end+=step){
        if(step===1 && end%7===0)break;
        if(!Number(numbers[end]))continue;
        const count=Number(counts[step===1?0:1][start]);
        edges.push({start,end,count,step});
        degree[start]+=count;degree[end]+=count;
        break;
      }
    }
  }
  return {edges,degree};
}

// A beam cell alone doesn't say which edges carry light. Walk the public
// beam mask with direction, stopping repeated rays at splitters and loops.
export function laserEdges({cells,beams}) {
  const source=cells.indexOf(1),lit=new Set(beams),segments=new Set(),seen=new Set();
  const rays=source<0?[]:[[source,1]];
  for(const [i,d] of rays){
    if(seen.has(4*i+d))continue;
    seen.add(4*i+d);
    const next=i+[-5,1,5,-1][d];
    if(!lit.has(next)||!bounded(5,next)||!adjacent(5,i,next))continue;
    segments.add([Math.min(i,next),Math.max(i,next)].join(","));
    const tile=cells[next];
    const dir=tile===3?d^1:tile===4?3-d:d;
    rays.push([next,dir]);
    if(tile===5||tile===6)rays.push([next,(d+(tile===5?1:3))%4]);
  }
  return [...segments].map(pair=>pair.split(",").map(Number));
}

// Rotations toggle independent optics. A shortest route never repeats one,
// so a breadth-first search only needs the subsets of turnable tiles.
// Limit custom snapshots to prevent malformed levels blocking the player.
export function laserPlan(cells){
  if(cells?.length!==25)return null;
  const beams=cells.map((_,i)=>i);
  const targets=beams.filter(i=>cells[i]===2);
  const controls=beams.filter(i=>cells[i]>=3);
  if(!targets.length||controls.length>9)return null;
  const queue=[{board:cells,moves:[],start:0}];
  for(const {board,moves,start} of queue){
    const reached=new Set(laserEdges({cells:board,beams}).flat());
    if(targets.every(i=>reached.has(i)))return moves;
    for(let j=start;j<controls.length;j++){
      const i=controls[j],next=board.slice();
      next[i]+=next[i]%2===1?1:-1;
      queue.push({board:next,moves:[...moves,i],start:j+1});
    }
  }
  return null;
}

export function matchingTiles(a,b){
  if(!a?.free||!b?.free||a.id===b.id||a.face==="??"||b.face==="??")return false;
  return a.face===b.face||(/^[FS][1-4]$/.test(a.face)&&a.face[0]===b.face[0]);
}

export function setCards(lines){
  return lines.map(line=>{
    const match=/^([A-L]): ([123]) (red|green|purple) (solid|striped|open) (diamond|oval|squiggle)s?$/.exec(line);
    if(!match)return null;
    const [,label,count,colour,fill,shape]=match;
    return {label,count:Number(count),colour,fill,shape};
  });
}

export function mixedTrait(cards){
  return ["count","colour","fill","shape"].find(key=>new Set(cards.map(c=>c[key])).size===2);
}

export function bridgesCross(a,b){
  if(a.step===b.step)return false;
  const [h,v]=a.step===1?[a,b]:[b,a];
  const point=h.start-h.start%7+v.start%7;
  return h.start<point && point<h.end && v.start<point && point<v.end;
}

const islandName=i=>String.fromCharCode(65+Math.floor(i/7))+(1+i%7);
const faceNames={p:"Circles",s:"Bamboo",m:"Characters",W:"Wind",D:"Dragon",F:"Flower",S:"Season"};
const suitIcons={p:"●",s:"Ⅱ",m:"✳",W:"✧",D:"◆",F:"✿",S:"❄"};
const faceLabels={We:"East",Ws:"South",Ww:"West",Wn:"North",Dr:"Red",Dg:"Green",Dw:"White"};
const displayTile=face=>face==="??"||typeof face!=="string"||face.length<2?"":(Object.hasOwn(suitIcons,face[0])?suitIcons[face[0]]:"")+face[1].toUpperCase();
const tileName=face=>face==="??"||typeof face!=="string"||face.length<2?"Covered tile":(Object.hasOwn(faceNames,face[0])?faceNames[face[0]]:"")+" "+(Object.hasOwn(faceLabels,face)?faceLabels[face]:face[1]);

function drawTabletop(root,id,r,send,state){
  const pegs=id==="peg-solitaire",hashi=id==="hashi-bridges",lasers=id==="mirror-lasers",
    mahjong=id==="mahjong-solitaire",sets=id==="set-daily";
  if((r?.app_id||r?.app_result?.app_id)!==id)return false;
  const cards=sets&&Array.isArray(r.cards)?setCards(r.cards):[];
  if(pegs&&r.board?.join("").length!==49 || hashi&&(!/^\d{49}$/.test(r.numbers)||!/^[012]{49}\/[012]{49}$/.test(r.bridges))
    || lasers&&r.cells?.length!==25 || mahjong&&!Array.isArray(r.tiles)
    || sets&&(cards.length!==12||cards.some(c=>!c)))return false;
  const key=JSON.stringify([r.seed,r.puzzle,r.moves,r.tick,r.steps,r.bridges,r.board,r.selected]);
  if(state.frame!==key){
    state.frame=key;
    state.selected=[];
    state.hints=[];
  }
  const make=(tag,cls,text="")=>{
    const node=document.createElement(tag);
    node.className=cls;
    node.textContent=text;
    return node;
  };
  const stage=make("div","touch-puzzle puzzle-deck puzzle-table");
  stage.dataset.puzzle=id;
  const board=make("div","puzzle-grid deck-grid table-board");
  const tools=make("div",lasers?"puzzle-deck-tools":"deck-tools");
  const status=make("strong","puzzle-status");
  const note=make("div","deck-note");
  note.setAttribute("role","status");
  const actions=make("div","puzzle-actions");
  tools.append(status,note,actions,make("p","puzzle-guide",tabletopGuides.get(id)));
  stage.append(board,tools);
  const n=lasers?5:sets?3:7;
  board.style.setProperty("--side",n);
  const nodes=new Map();
  const button=(parent,label,title,fn)=>{
    const el=make("button","",label);
    el.type="button";el.setAttribute("aria-label",title);
    el.onclick=fn;parent.append(el);
    return el;
  };
  function move(command,focus){
    state.frame=null;
    send(command);
    const after=root.querySelector(".puzzle-table");
    const cell=after?.querySelector('[data-cell="'+focus+'"]');
    (cell||after?.querySelector('[data-cell][tabindex="0"]')||root).focus({preventScroll:true});
  }
  function action(label,callback,disabled=false){
    const handler=typeof callback==="string"?()=>move(callback):callback;
    const el=button(actions,label,label,handler);
    el.disabled=disabled;
    // A drag can suppress the next synthesized click. Only the two
    // draggable boards need direct touch release. Stop synthesis at the
    // touch source, before the guest replaces the entire button row.
    if((pegs||hashi)&&window.PointerEvent){
      el.addEventListener("touchstart",e=>{
        if(e.cancelable)e.preventDefault();
      },{passive:false});
      el.onpointerup=e=>{
        if(e.pointerType!=="touch"||!e.isPrimary||el.disabled)return;
        const rect=el.getBoundingClientRect();
        if(e.clientX<rect.left||e.clientX>rect.right||e.clientY<rect.top||e.clientY>rect.bottom)return;
        el.click();
      };
    }
  }
  function cell(i,label,parent=board){
    const el=button(parent,"",label,()=>choose(i));
    el.className="puzzle-cell";
    el.dataset.cell=i;
    el.tabIndex=nodes.size?-1:0;
    nodes.set(i,el);
    return el;
  }
  let markPile;
  function highlight(){
    markPile?.();
    for(const [i,el] of nodes){
      el.classList.toggle("table-hint",state.hints.includes(i));
      el.classList.toggle("deck-picked",state.selected.includes(i));
      if(!lasers)el.setAttribute("aria-pressed",String(state.selected.includes(i)));
    }
  }
  // The SVG and cells share coordinates. Scaling the board never changes
  // which two islands a bridge reaches or which mirror catches a ray.
  function trace(lines){
    const svg=document.createElementNS("http://www.w3.org/2000/svg","svg");
    svg.setAttribute("viewBox","0 0 "+n+" "+n);
    svg.setAttribute("aria-hidden","true");
    svg.setAttribute("class","table-lines");
    for(const [a,b,count=1] of lines){
      for(const shift of count===2?[-0.085,0.085]:[0]){
        const path=document.createElementNS(svg.namespaceURI,"line");
        for(const [i,k] of [[a,1],[b,2]]){
          path.setAttribute("x"+k,i%n+0.5+(a%n===b%n?shift:0));
          path.setAttribute("y"+k,Math.floor(i/n)+0.5+(a%n!==b%n?shift:0));
        }
        svg.append(path);
      }
    }
    board.append(svg);
  }
  const jumps=pegs?pegJumps(r.board):[];
  const links=hashi?bridgeLayout(r.numbers,r.bridges):null;
  const nextSeed=(r.seed%1000000)+1;
  const free=mahjong?r.tiles.filter(t=>t.free):[];
  const tile=i=>free.find(t=>t.id===i);
  const partner=i=>free.find(t=>matchingTiles(t,tile(i)));
  const already=sets?r.found.map(set=>set.replaceAll(" ","")):[];
  const bridge=(a,b)=>links.edges.find(e=>e.start===Math.min(a,b)&&e.end===Math.max(a,b));
  const playable=i=>pegs?jumps.some(([from])=>from===i):nodes.has(i);

  function select(i){
    state.selected=[i];
    if(pegs){
      state.hints=jumps.filter(([from])=>from===i).map(([,to])=>to);
      note.textContent=state.hints.length?"Choose a glowing hole":"That peg has no jump";
    }else if(hashi){
      state.hints=links.edges.filter(e=>e.start===i||e.end===i).map(e=>e.start===i?e.end:e.start);
      note.textContent="Link "+islandName(i)+" to a neighbouring island";
    }else if(mahjong){
      note.textContent="Find a match for "+tileName(tile(i).face);
    }
    highlight();
  }
  function choose(i){
    if(!nodes.has(i)||r.over||r.lost||r.won||sets&&r.solved)return;
    state.hints=[];
    if(lasers){move("rotate:"+i,i);return}
    if(sets){
      if(state.selected.includes(i))state.selected=state.selected.filter(k=>k!==i);
      else state.selected.push(i);
      if(state.selected.length===3){
        const triple=state.selected.map(k=>cards[k]).sort((a,b)=>a.label.localeCompare(b.label));
        const key=triple.map(c=>c.label).join("");
        const wrong=mixedTrait(triple);
        state.selected=[];
        if(wrong)note.textContent="Two share the same "+wrong+". Pick three alike or three different.";
        else if(already.includes(key))note.textContent=key+" already found. Try another trio.";
        else {move("set "+key,i);return}
      }else note.textContent=state.selected.length+" / 3 picked";
      highlight();return;
    }
    const first=state.selected[0];
    if(i===first){
      state.selected=[];highlight();
      note.textContent="Selection cleared";return;
    }
    if(first!=null){
      if(pegs&&jumps.some(([from,to])=>from===first&&to===i)){
        move("jump "+position(7,first)+" "+position(7,i),i);return;
      }
      if(hashi){
        const edge=bridge(first,i);
        if(edge){
          const occupied=links.edges.some(other=>other.count&&bridgesCross(edge,other));
          if(occupied){note.textContent="Bridges cannot cross";return}
          move("bridge "+islandName(first)+" "+islandName(i)+" "+(edge.count+1)%3,i);return;
        }
      }
      if(mahjong&&matchingTiles(tile(first),tile(i))){
        move("match "+first+" "+i);return;
      }
    }
    if(pegs&&!playable(i)){
      note.textContent="Select a peg with a free landing hole";
      state.hints=first==null?[]:jumps.filter(([a])=>a===first).map(([,b])=>b);
      highlight();return;
    }
    select(i);
  }

  if(pegs){
    board.classList.add("peg-field");
    status.textContent=r.pegs+" pegs · "+r.moves+" jumps";
    note.textContent=r.over?r.tier:r.jumps+" jumps available";
    for(const [i,c] of [...r.board.join("")].entries()){
      if(c===" "){board.append(make("span",""));continue}
      const full="o@".includes(c);
      const el=cell(i,(full?"Peg ":"Hole ")+position(7,i));
      el.dataset.pegState=full?"full":"empty";
      if(playable(i))el.classList.add("can-jump");
      if(i===24)el.classList.add("peg-centre");
    }
    action("Hint",()=>select(jumps[0][0]),!jumps.length);
    action("Undo","undo",!r.moves);
    action("Restart","reset");
    action("Centre start","new 0");action("New board","new "+nextSeed);
  }else if(hashi){
    board.classList.add("island-field");
    status.textContent=r.islands_done+" / "+r.islands+" islands · "+r.pieces+" groups";
    note.textContent=r.won?"All islands connected!":r.moves?r.message:"Tap two aligned islands or drag a bridge";
    for(const [i,c] of [...r.numbers].entries()){
      if(c==="0"){board.append(make("span","island-sea"));continue}
      const count=links.degree[i];
      const el=cell(i,islandName(i)+" · "+count+" of "+c+" bridges");
      el.textContent=c;
      el.dataset.degree=count===Number(c)?"full":count>Number(c)?"over":"open";
    }
    trace(links.edges.filter(e=>e.count).map(e=>[e.start,e.end,e.count]));
    action("Undo","undo",!r.moves||r.won);
    action("Restart","reset");action("New islands","new");
  }else if(lasers){
    board.classList.add("laser-field");
    const total=r.cells.filter(t=>t===2).length;
    const stages=Number.isInteger(r.stage_count)&&r.stage_count>1;
    status.textContent=stages?r.stage+" / "+r.stage_count+" · "+r.stage_name:"Mirror Lasers";
    const progress=make("div","laser-progress");
    progress.append(make("strong","",r.lit.length+" / "+total+" lit"),make("span","",r.tick+(r.tick===1?" rotation":" rotations")));
    tools.insertBefore(progress,note);
    note.textContent=r.solved?"All crystals lit!":r.tick?"Turn another mirror or splitter.":"Follow the beam from the emitter.";
    const labels=["","Source","Crystal","Rising mirror","Falling mirror","Clockwise splitter","Counterclockwise splitter"];
    const icons=["","➤","◆","╱","╲","↻","↺"];
    const opticName=i=>{
      const [row,column]=lineIndex(5,i);
      return labels[r.cells[i]]+" at row "+(row+1)+", column "+(column+1);
    };
    for(const [i,t] of r.cells.entries()){
      const el=t>=3?cell(i,opticName(i)):make("span","laser-space");
      if(t===1||t===2){
        el.setAttribute("role","img");
        el.setAttribute("aria-label",opticName(i)+", "+(t===1?"pointing right":r.lit.includes(i)?"lit":"unlit"));
      }
      if(t<3)board.append(el);
      el.dataset.optic=t;
      if(t)el.append(make("span","optic",icons[t]));
      if(r.lit.includes(i))el.classList.add("crystal-lit");
      if(t>=3&&r.beams.includes(i))el.classList.add("beam-hit");
    }
    trace(laserEdges(r));
    if(stages)action("Previous","previous");
    if(!r.solved)action("Hint",()=>{
      const route=laserPlan(r.cells);
      if(!route?.length){note.textContent="Restart for a fresh route.";return}
      state.hints=[route[0]];
      highlight();
      const target=opticName(route[0]);
      nodes.get(route[0]).setAttribute("aria-label",target+", hinted turn");
      note.textContent="Turn the "+target.toLowerCase()+" · "+route.length+(route.length===1?" turn left":" turns left");
    });
    action("Restart","reset");
    if(stages){
      const label=r.stage===r.stage_count?"First stage":"Next stage";
      action(label,"next");
      if(r.solved)actions.lastElementChild.classList.add("primary");
    }
  }else if(mahjong){
    board.classList.add("tile-field");
    status.textContent=r.left+" tiles left · "+r.shuffles+" shuffles";
    note.textContent=r.won?"Table cleared!":r.lost?"No more moves":r.has_pair?"Choose two matching free tiles":"No matches. Shuffle the remaining tiles.";
    const pile=make("div","tile-pile");
    const tray=make("div","tile-tray");
    tray.setAttribute("aria-label","Free tiles");
    board.append(pile,make("strong","tray-title","Free tiles · "+free.length),tray);
    for(const t of r.tiles){
      const small=button(pile,displayTile(t.face),tileName(t.face)+" · layer "+(t.z+1),()=>choose(t.id));
      small.style.left=(t.x/30*100)+"%";
      small.style.top=(t.y/16*100)+"%";
      small.style.zIndex=1+t.z;
      small.style.transform="translateY("+(-1.5*t.z)+"%)";
      small.tabIndex=-1;
      small.disabled=!t.free;
      small.dataset.mini=t.id;
      small.dataset.suit=t.face[0];
      if(!t.free)continue;
      const el=cell(t.id,tileName(t.face)+" · tile "+t.id,tray);
      el.dataset.suit=t.face[0];
      el.textContent=displayTile(t.face);
    }
    function syncPile(){
      for(const el of pile.children){
        const i=Number(el.dataset.mini);
        el.classList.toggle("tile-mark",state.selected.includes(i)||state.hints.includes(i));
      }
    }
    markPile=syncPile;
    action("Hint",()=>{
      const first=free.find(t=>partner(t.id));
      if(!first)return;
      const second=partner(first.id);
      state.selected=[];
      state.hints=[first.id,second.id];
      highlight();
      nodes.get(first.id).scrollIntoView({block:"nearest"});
      note.textContent="Match "+tileName(first.face)+" and "+tileName(second.face);
    },!r.has_pair);
    action("Undo","undo",!r.can_undo||r.lost||r.won);
    if(!r.has_pair&&!r.lost&&!r.won)action("Shuffle","shuffle");
    action("Restart","reset");action("New deal","new "+nextSeed);
  }else if(sets){
    board.classList.add("trio-field");
    status.textContent=r.found.length+" / "+r.sets_total+" trios · "+r.hints+" hints";
    const hint=r.last_msg.match(/^HINT card ([A-L])/);
    if(hint)state.hints=[cards.findIndex(c=>c.label===hint[1])];
    note.textContent=r.solved?"All six trios found!":hint?"Try a trio with "+hint[1]:already.length?"Found "+already.at(-1)+"!":"Tap three cards or press A to L";
    const shapes={
      diamond:"M2 14 L24 2 L46 14 L24 26 Z",
      oval:"M14 2 H34 A12 12 0 0 1 34 26 H14 A12 12 0 0 1 14 2 Z",
      squiggle:"M2 21 C6 2 13 0 24 6 Q36 13 45 3 C42 23 35 27 24 22 Q13 16 2 25 Z"
    };
    const svg=name=>document.createElementNS("http://www.w3.org/2000/svg",name);
    for(const [i,c] of cards.entries()){
      const el=cell(i,r.cards[i]);
      el.dataset.colour=c.colour;
      el.append(make("small","card-letter",c.label));
      const image=svg("svg");
      image.setAttribute("viewBox","0 0 52 94");
      image.setAttribute("aria-hidden","true");
      const pattern=svg("pattern");
      pattern.id="stripe-"+c.label;
      pattern.setAttribute("patternUnits","userSpaceOnUse");
      pattern.setAttribute("width",5);pattern.setAttribute("height",5);
      const stripe=svg("path");
      stripe.setAttribute("d","M2 0 V5");stripe.setAttribute("stroke","currentColor");stripe.setAttribute("stroke-width",2);
      pattern.append(stripe);image.append(pattern);
      for(let k=0;k<c.count;k++){
        const path=svg("path");
        path.setAttribute("d",typeof c.shape==="string"&&Object.hasOwn(shapes,c.shape)?shapes[c.shape]:"");
        path.setAttribute("transform","translate(2 "+(33+(k-(c.count-1)/2)*31)+")");
        path.setAttribute("stroke","currentColor");path.setAttribute("stroke-width",2.8);
        path.setAttribute("fill",c.fill==="striped"?"url(#"+pattern.id+")":c.fill==="solid"?"currentColor":"none");
        image.append(path);
      }
      el.append(image);
    }
    const found=make("div","deck-targets");
    for(const trio of already)found.append(make("span","",trio));
    tools.insertBefore(found,actions);
    action("Hint","hint",r.solved);action("Restart","restart");action("New cards","new");
  }
  highlight();

  // Hold capture while dragging. Finalize one turn on release, even when
  // large pointer samples skip the squares between the two ends.
  if(pegs||hashi){
    let drag=null;
    const at=e=>{
      const hit=document.elementFromPoint(e.clientX,e.clientY)?.closest("[data-cell]");
      return board.contains(hit)?Number(hit.dataset.cell):NaN;
    };
    board.onpointerdown=e=>{
      if(e.button!==0||!e.isPrimary||r.won||r.over)return;
      const start=at(e);
      if(!nodes.has(start))return;
      try{board.setPointerCapture?.(e.pointerId);}catch{}
      drag={start,pointer:e.pointerId,moved:false};
    };
    board.onpointermove=e=>{
      if(!drag||drag.pointer!==e.pointerId)return;
      if(!drag.moved&&at(e)!==drag.start&&playable(drag.start)){
        drag.moved=true;select(drag.start);
      }
    };
    board.onpointercancel=()=>{drag=null;state.selected=[];state.hints=[];highlight()};
    board.onpointerup=e=>{
      if(!drag||drag.pointer!==e.pointerId)return;
      const {start}=drag,end=at(e);
      drag=null;
      if(!nodes.has(end))return;
      if(start!==end){
        if(!playable(start))return;
        select(start);
      }
      choose(end);
    };
    board.addEventListener("click",e=>{if(e.detail)e.stopPropagation()},true);
  }
  board.addEventListener("focusin",e=>{
    if(!e.target.hasAttribute("data-cell"))return;
    for(const el of nodes.values())el.tabIndex=el===e.target?0:-1;
  });
  stage.onkeydown=e=>{
    if(e.ctrlKey||e.metaKey||e.altKey||e.isComposing)return;
    const current=e.target===root?nodes.values().next().value:e.target;
    if(!current?.hasAttribute("data-cell"))return;
    if(sets&&/^[a-l]$/i.test(e.key)){
      e.preventDefault();
      const i=cards.findIndex(c=>c.label===e.key.toUpperCase());
      nodes.get(i)?.focus({preventScroll:true});
      choose(i);return;
    }
    if(e.key==="Enter"||e.key===" "){
      e.preventDefault();current.focus({preventScroll:true});current.click();return;
    }
    const vectors={ArrowLeft:[-1,0],ArrowRight:[1,0],ArrowUp:[0,-1],ArrowDown:[0,1]};
    const vector=typeof e.key==="string"&&Object.hasOwn(vectors,e.key)?vectors[e.key]:undefined;
    if(!vector)return;
    e.preventDefault();
    const [vx,vy]=vector,origin=current.getBoundingClientRect();
    let best=Infinity,next=current;
    for(const el of nodes.values()){
      const box=el.getBoundingClientRect(),dx=box.left-origin.left,dy=box.top-origin.top;
      const forward=vx*dx+vy*dy,side=Math.abs(vx*dy-vy*dx);
      if(forward<=1)continue;
      const cost=forward+side*6;
      if(cost<best){best=cost;next=el}
    }
    next.focus({preventScroll:true});
    if(mahjong)next.scrollIntoView({block:"nearest"});
  };
  root.replaceChildren(stage);
  return true;
}

export { resolveCliRenderTier, resolveCliAssetSource };

const DEFAULT_DOS_ACTION_BAR = Object.freeze([
  Object.freeze({ key: "w", label: "↑ W" }),
  Object.freeze({ key: "a", label: "← A" }),
  Object.freeze({ key: "s", label: "↓ S" }),
  Object.freeze({ key: "d", label: "→ D" }),
  Object.freeze({ key: " ", label: "Act" }),
  Object.freeze({ key: "r", label: "Reset" }),
]);

/**
 * Render a 2D game grid as either Dwarf Fortress-style Unicode tiles (with optional
 * ANSI 256-color) or pure ASCII universal compatibility text inside DOS box chrome.
 */
export function renderDosTextGrid(rows, options = {}) {
  const safeRows = Array.isArray(rows)
    ? rows.map(row => Array.isArray(row) ? row : [...String(row ?? "")])
    : [];
  const tier = options.tier === "ascii" ? "ascii" : "unicode-tiles";
  const ansi = tier === "unicode-tiles" && Boolean(options.ansi);
  const gameType = options.gameType || "roguelike";
  const title = typeof options.title === "string" ? options.title.trim() : "";
  const width = safeRows.reduce((max, row) => Math.max(max, row.length), 0);
  if (width === 0) return "";

  const border = tier === "ascii"
    ? { tl: "+", tr: "+", bl: "+", br: "+", h: "-", v: "|" }
    : { tl: "╔", tr: "╗", bl: "╚", br: "╝", h: "═", v: "║" };

  const headerLabel = title ? ` ${title.slice(0, Math.max(0, width - 2))} ` : "";
  const padTotal = Math.max(0, width - headerLabel.length);
  const padLeft = Math.floor(padTotal / 2);
  const padRight = padTotal - padLeft;
  const top = `${border.tl}${border.h.repeat(padLeft)}${headerLabel}${border.h.repeat(padRight)}${border.tr}`;
  const bottom = `${border.bl}${border.h.repeat(width)}${border.br}`;

  const body = safeRows.map(row => {
    const padded = row.slice();
    while (padded.length < width) padded.push(" ");
    const cells = padded.map(token => {
      const tile = resolveCliUnicodeTile(token, gameType);
      if (tier === "ascii") return tile.ascii;
      if (ansi && tile.fg > 0) return `\x1b[38;5;${tile.fg}m${tile.glyph}\x1b[0m`;
      return tile.glyph;
    }).join("");
    return `${border.v}${cells}${border.v}`;
  });

  return [top, ...body, bottom].join("\n");
}

/**
 * Build a unified DOS-like interactive frame specification shared between webview
 * (`dos-canvas`) and terminal/SSH hosts (`kitty`, `unicode-tiles`, `ascii`).
 */
export function buildDosFrameSpec(id, rows, options = {}) {
  const safeId = typeof id === "string" ? id : "";
  const safeRows = Array.isArray(rows)
    ? rows.map(row => Array.isArray(row) ? row : [...String(row ?? "")])
    : [];
  const gameType = options.gameType || resolveCliGameType(safeId, safeRows, options.meta);
  const asset = resolveCliAssetSource({
    env: options.env ?? options,
    id: safeId,
    rows: safeRows,
    meta: options.meta,
    gameType,
    graphAssetUrl: options.graphAssetUrl,
    hasSpriteBank: options.hasSpriteBank,
  });
  const textTier = asset.tier === "ascii" ? "ascii" : "unicode-tiles";
  const textFrame = renderDosTextGrid(safeRows, {
    tier: textTier,
    ansi: asset.tier !== "ascii" && Boolean(options.ansi ?? (options.env?.ansi256 || options.tier === "unicode-tiles")),
    gameType,
    title: options.title || safeId,
  });
  const actionBar = Array.isArray(options.actionBar) && options.actionBar.length
    ? options.actionBar
    : DEFAULT_DOS_ACTION_BAR;

  return {
    id: safeId,
    tier: asset.tier,
    gameType,
    assetSource: asset.source,
    fallbackChain: asset.fallbackChain,
    graphAssetUrl: asset.graphAssetUrl,
    chrome: asset.tier === "ascii" ? "ascii-box" : "dos-bevel",
    actionBar,
    commandInput: true,
    rows: safeRows,
    textFrame,
  };
}

/**
 * Mount a DOS-like interactive surface into `surface` combining `buildDosFrameSpec`,
 * `renderDosTextGrid`, `resolveCliAssetSource`, pixel sprites, and optional graph media.
 */
export function mountDosSurface(
  surface,
  { id = "", rows = [], title = "", mode = "", graphAssetUrl = "", onKey = null, actionBar = null, env = null } = {},
) {
  const doc = surface?.ownerDocument ?? (typeof document !== "undefined" ? document : null);
  const baseEnv = { platform: "web", canvas: true, ...(env && typeof env === "object" ? env : {}) };
  let currentOpts = { id, title, mode, graphAssetUrl, onKey, actionBar, env: baseEnv };
  let currentSpec = buildDosFrameSpec(id, rows, {
    env: { ...baseEnv, ...(mode ? { preferredTier: mode } : {}) },
    title: title || id,
    graphAssetUrl,
    actionBar,
  });

  if (!doc || typeof doc.createElement !== "function") {
    return {
      element: null,
      get spec() { return currentSpec; },
      update(nextRows, nextOpts = {}) {
        currentOpts = { ...currentOpts, ...nextOpts };
        currentSpec = buildDosFrameSpec(currentOpts.id, nextRows, {
          env: { ...currentOpts.env, ...(currentOpts.mode ? { preferredTier: currentOpts.mode } : {}) },
          title: currentOpts.title || currentOpts.id,
          graphAssetUrl: currentOpts.graphAssetUrl,
          actionBar: currentOpts.actionBar,
        });
        return currentSpec;
      },
      destroy() {},
    };
  }

  const root = doc.createElement("div");
  root.className = "dos-surface";
  const header = doc.createElement("div");
  header.className = "dos-surface-header";
  const stage = doc.createElement("div");
  stage.className = "dos-surface-stage";
  const bar = doc.createElement("div");
  bar.className = "dos-action-bar";
  bar.setAttribute?.("role", "toolbar");
  bar.setAttribute?.("aria-label", `${title || id || "DOS"} controls`);

  root.append?.(header, stage, bar);
  if (surface) {
    if (typeof surface.replaceChildren === "function") surface.replaceChildren(root);
    else if (typeof surface.append === "function") surface.append(root);
    else if (typeof surface.appendChild === "function") surface.appendChild(root);
  }

  function renderSpec(spec) {
    if (root.dataset) {
      root.dataset.dosTier = spec.tier;
      root.dataset.dosChrome = spec.chrome;
      root.dataset.dosSource = spec.assetSource;
    } else {
      root.setAttribute?.("data-dos-tier", spec.tier);
      root.setAttribute?.("data-dos-chrome", spec.chrome);
      root.setAttribute?.("data-dos-source", spec.assetSource);
    }
    header.textContent = `${currentOpts.title || spec.id || "DOS"} [${spec.tier}]`;

    const children = [];
    if (spec.assetSource === "graph-asset" && spec.graphAssetUrl) {
      const img = doc.createElement("img");
      img.className = "dos-graph-asset";
      img.alt = `${currentOpts.title || spec.id || "App"} sprite`;
      img.src = spec.graphAssetUrl;
      children.push(img);
    }

    let drewCanvas = false;
    if (spec.tier === "dos-canvas" && spec.rows.length > 0) {
      const cols = spec.rows.reduce((m, r) => Math.max(m, r.length), 0);
      if (cols > 0) {
        const canvas = doc.createElement("canvas");
        canvas.className = "dos-canvas";
        const cell = 16;
        canvas.width = cols * cell;
        canvas.height = spec.rows.length * cell;
        const ctx = typeof canvas.getContext === "function" ? canvas.getContext("2d") : null;
        if (ctx) {
          ctx.fillStyle = INK;
          ctx.fillRect(0, 0, canvas.width, canvas.height);
          for (let y = 0; y < spec.rows.length; y++) {
            const row = spec.rows[y];
            for (let x = 0; x < row.length; x++) {
              const token = row[x];
              const sprite = resolveCliSprite(spec.gameType, token);
              if (sprite) {
                drawPixelSprite(ctx, sprite, x * cell, y * cell, cell, cell);
              } else if (token && token !== " ") {
                const tile = resolveCliUnicodeTile(token, spec.gameType);
                ctx.fillStyle = IVORY;
                ctx.font = `${Math.floor(cell * 0.8)}px monospace`;
                ctx.textAlign = "center";
                ctx.textBaseline = "middle";
                ctx.fillText(tile.glyph, x * cell + cell / 2, y * cell + cell / 2);
              }
            }
          }
          children.push(canvas);
          drewCanvas = true;
        }
      }
    }

    if (!drewCanvas) {
      const pre = doc.createElement("pre");
      pre.className = "dos-text-grid";
      pre.textContent = spec.textFrame;
      children.push(pre);
    }

    if (typeof stage.replaceChildren === "function") stage.replaceChildren(...children);
    else {
      stage.textContent = "";
      for (const ch of children) stage.append?.(ch);
    }

    const buttons = [];
    for (const action of spec.actionBar) {
      const btn = doc.createElement("button");
      btn.type = "button";
      btn.className = "dos-action-btn";
      btn.textContent = action.label;
      if (btn.dataset) btn.dataset.key = action.key;
      else btn.setAttribute?.("data-key", action.key);
      btn.addEventListener?.("click", () => {
        if (typeof currentOpts.onKey === "function") currentOpts.onKey(action.key);
      });
      buttons.push(btn);
    }
    if (typeof bar.replaceChildren === "function") bar.replaceChildren(...buttons);
    else {
      bar.textContent = "";
      for (const btn of buttons) bar.append?.(btn);
    }
  }

  renderSpec(currentSpec);

  return {
    element: root,
    get spec() { return currentSpec; },
    update(nextRows, nextOpts = {}) {
      currentOpts = { ...currentOpts, ...nextOpts };
      currentSpec = buildDosFrameSpec(currentOpts.id, nextRows, {
        env: { ...currentOpts.env, ...(currentOpts.mode ? { preferredTier: currentOpts.mode } : {}) },
        title: currentOpts.title || currentOpts.id,
        graphAssetUrl: currentOpts.graphAssetUrl,
        actionBar: currentOpts.actionBar,
      });
      renderSpec(currentSpec);
      return currentSpec;
    },
    destroy() {
      root.remove?.();
    },
  };
}


