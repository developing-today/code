// Universal HiDPI 2D canvas renderer for grid/track games not covered by clubBoard or tiles.
// Handles `slipstream-sleds` with a bespoke track canvas and extracts rectangular ASCII/JSON grids
// for other playable puzzle/strategy boards while preserving accessible text fallback.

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
  "unit-price", "obsidian", "notebook", "checklist", "cloud", "vault", "irc", "phpbb",
  "launchpad", "chip8", "calendar", "timer", "pomodoro", "countdown", "stopwatch",
  "rhythm-lanes", "metronome-tap-tempo",
]);

function roundRect(ctx, x, y, w, h, r) {
  ctx.beginPath();
  if (typeof ctx.roundRect === "function") {
    ctx.roundRect(x, y, w, h, r);
  } else {
    ctx.moveTo(x + r, y);
    ctx.lineTo(x + w - r, y);
    ctx.quadraticCurveTo(x + w, y, x + w, y + r);
    ctx.lineTo(x + w, y + h - r);
    ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
    ctx.lineTo(x + r, y + h);
    ctx.quadraticCurveTo(x, y + h, x, y + h - r);
    ctx.lineTo(x, y + r);
    ctx.quadraticCurveTo(x, y, x + r, y);
    ctx.closePath();
  }
}

export function extractTextGrid(text, records) {
  const lines = String(text || "").replace(/\r/g, "").split("\n");
  if (records && typeof records === "object") {
    const rawGrid = Array.isArray(records.grid) ? records.grid
      : Array.isArray(records.cells) ? records.cells
      : null;
    if (rawGrid && rawGrid.length >= 4 && Array.isArray(rawGrid[0]) && rawGrid[0].length >= 4) {
      const cols = rawGrid[0].length;
      if (rawGrid.every(r => Array.isArray(r) && r.length === cols)) {
        return {
          startLine: -1,
          endLine: -1,
          rows: rawGrid.map(r => r.map(v => String(v))),
          cursor: Array.isArray(records.cursor) ? records.cursor : null,
        };
      }
    }
    if (Array.isArray(records.rows) && records.rows.length >= 3 &&
        records.rows.every(r => typeof r === "string" && r.length >= 4)) {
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

  if (lines.length < 4) return null;

  // Detect contiguous fixed-width grid blocks (avoid prose or key-value tables with colons).
  let bestStart = -1;
  let bestLen = 0;
  let curStart = -1;
  let curLen = 0;
  let curWidth = 0;

  const isCandidateRow = line => {
    const trimmed = line.trimEnd();
    if (trimmed.length < 4 || trimmed.length > 64) return false;
    // Prose / metadata lines commonly contain ': ' or 3+ letter words.
    if (/^[A-Za-z][A-Za-z0-9 _-]{1,24}:\s/.test(trimmed)) return false;
    if (/[a-z]{3,}/i.test(trimmed)) return false;
    const distinct = new Set(trimmed.replace(/\s+/g, "")).size;
    return distinct >= 1 && (trimmed.includes("#") || trimmed.includes(".") || trimmed.includes("|") ||
      trimmed.includes("+") || trimmed.includes("@") || /\[.\]/.test(trimmed) ||
      /^[0-9.*#@XO+\-_|[\] <>^v]+$/i.test(trimmed));
  };

  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i].trimEnd();
    const ok = isCandidateRow(raw);
    if (ok && (curLen === 0 || Math.abs(raw.length - curWidth) <= 1)) {
      if (curLen === 0) {
        curStart = i;
        curWidth = raw.length;
      }
      curLen += 1;
    } else {
      if (curLen >= 4 && curLen > bestLen) {
        bestStart = curStart;
        bestLen = curLen;
      }
      curStart = ok ? i : -1;
      curLen = ok ? 1 : 0;
      curWidth = ok ? raw.length : 0;
    }
  }
  if (curLen >= 4 && curLen > bestLen) {
    bestStart = curStart;
    bestLen = curLen;
  }
  if (bestStart < 0 || bestLen < 4) return null;

  const slice = lines.slice(bestStart, bestStart + bestLen);
  // Strip outer +---+ border frame lines if present.
  const framed = slice.filter(l => !/^\s*[+-]{4,}\s*$/.test(l));
  if (framed.length < 4) return null;

  const rows = framed.map(line => {
    const stripped = line.replace(/^\s*\|/, "").replace(/\|\s*$/, "");
    if (stripped.includes("|")) {
      return stripped.split("|").map(c => c.trim() || " ");
    }
    const spaced = stripped.trim().split(/\s+/);
    if (spaced.length >= 4 && spaced.every(t => t.length <= 3)) {
      return spaced;
    }
    return [...stripped];
  });

  const cols = rows[0]?.length ?? 0;
  if (cols < 4 || !rows.every(r => r.length === cols)) return null;

  // Reject uniform noise with only one repeated symbol.
  const tokenSet = new Set(rows.flat().map(t => t.trim()));
  if (tokenSet.size < 2) return null;

  return {
    startLine: bestStart,
    endLine: bestStart + bestLen - 1,
    rows,
    cursor: null,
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

function tilePalette(token, id) {
  const t = token.trim();
  if (id === "sokoban") {
    if (!t) return { bg: "#132245", fg: MUTED, glyph: "" };
    if (t === "#") return { bg: "#2b3f6c", fg: MUTED, glyph: "" };
    if (t === ".") return { bg: "#1a2f52", fg: MINT, glyph: "·" };
    if (t === "$") return { bg: GOLD, fg: INK, glyph: "$" };
    if (t === "*") return { bg: MINT, fg: INK, glyph: "*" };
    if (t === "@") return { bg: SKY, fg: INK, glyph: "@" };
    if (t === "+") return { bg: SKY, fg: GOLD, glyph: "+" };
  }
  if (!t || t === "." || t === " ") return { bg: "#132245", fg: MUTED, glyph: "" };
  if (t === "#" || t === "█" || t === "+") return { bg: "#263a66", fg: MUTED, glyph: "" };
  if (t === "@" || t === "P" || t === "S") return { bg: SKY, fg: INK, glyph: t };
  if (t === "*" || t === "$" || t === "G" || t === "H" || t === "E") return { bg: GOLD, fg: INK, glyph: t };
  if (t === "!" || t === "M" || t === "F") return { bg: CORAL, fg: INK, glyph: t };
  if (t === "O" || t === "o") return { bg: LILAC, fg: INK, glyph: t };
  if (t === "X" || t === "x") return { bg: MINT, fg: INK, glyph: t };
  if (/^\d+$/.test(t)) {
    const val = Number(t);
    const bg = val >= 64 ? GOLD : val >= 16 ? LILAC : val >= 4 ? MINT : val >= 1 ? "#24497a" : "#132245";
    const fg = val >= 4 ? INK : IVORY;
    return { bg, fg, glyph: t === "0" ? "" : t };
  }
  return { bg: "#1c3363", fg: IVORY, glyph: t.slice(0, 2) };
}

function drawExtractedGrid(ctx, id, grid, zones) {
  ctx.fillStyle = INK;
  ctx.fillRect(0, 0, 480, 288);

  const rowCount = grid.rows.length;
  const colCount = grid.rows[0].length;
  const maxW = 448;
  const maxH = 236;
  const cell = Math.max(8, Math.min(Math.floor(maxW / colCount), Math.floor(maxH / rowCount)));
  const boardW = cell * colCount;
  const boardH = cell * rowCount;
  const left = Math.round((480 - boardW) / 2);
  const top = Math.round((288 - boardH) / 2) + 8;

  ctx.fillStyle = SURFACE;
  roundRect(ctx, left - 8, top - 24, boardW + 16, boardH + 32, 10);
  ctx.fill();
  ctx.strokeStyle = BORDER;
  ctx.stroke();

  ctx.fillStyle = MUTED;
  ctx.font = "600 11px ui-monospace, monospace";
  ctx.textAlign = "left";
  ctx.textBaseline = "middle";
  ctx.fillText(id.replaceAll("-", " ").toUpperCase(), left, top - 12);
  ctx.textAlign = "right";
  ctx.fillText(`${colCount}×${rowCount}`, left + boardW, top - 12);

  for (let r = 0; r < rowCount; r++) {
    for (let c = 0; c < colCount; c++) {
      const token = grid.rows[r][c];
      const pal = tilePalette(token, id);
      const x = left + c * cell;
      const y = top + r * cell;
      const pad = cell >= 16 ? 1.5 : 0.75;
      ctx.fillStyle = pal.bg;
      roundRect(ctx, x + pad, y + pad, cell - pad * 2, cell - pad * 2, Math.min(4, cell * 0.2));
      ctx.fill();
      if (id === "sokoban" && (token === "." || token === "*")) {
        ctx.strokeStyle = token === "*" ? GOLD : MINT;
        ctx.lineWidth = Math.max(1, Math.min(2, cell * 0.08));
        ctx.strokeRect(x + pad + 2, y + pad + 2, cell - pad * 2 - 4, cell - pad * 2 - 4);
      }
      if (pal.glyph) {
        ctx.fillStyle = pal.fg;
        ctx.font = `700 ${Math.max(8, Math.round(cell * 0.48))}px ui-monospace, monospace`;
        ctx.textAlign = "center";
        ctx.textBaseline = "middle";
        ctx.fillText(pal.glyph, x + cell / 2, y + cell / 2 + 0.5);
      }
      if (grid.cursor && grid.cursor[0] === c && grid.cursor[1] === r) {
        ctx.strokeStyle = GOLD;
        ctx.lineWidth = 2;
        ctx.strokeRect(x + 1, y + 1, cell - 2, cell - 2);
      }
      zones.push([
        x, y, cell, cell,
        () => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x: c, y: r }),
      ]);
    }
  }
}

export function createGridCanvas(id, send) {
  if (SKIP_APPS.has(id)) return null;

  const canvas = typeof document !== "undefined" ? document.createElement("canvas") : null;
  let zones = [];
  if (canvas) {
    canvas.width = 480;
    canvas.height = 288;
    canvas.className = "midway-scene grid-canvas-art selectable";
    canvas.setAttribute("aria-hidden", "true");
    if (canvas.style) {
      canvas.style.display = "block";
      canvas.style.width = "100%";
      canvas.style.maxWidth = "480px";
      canvas.style.height = "auto";
      canvas.style.margin = "0.5rem auto";
      canvas.style.objectFit = "contain";
      canvas.style.boxSizing = "border-box";
    }
    if (send) {
      canvas.addEventListener("click", event => {
        const rect = canvas.getBoundingClientRect();
        if (!rect.width || !rect.height) return;
        const scale = Math.min(rect.width / 480, rect.height / 288);
        const x = (event.clientX - rect.left - rect.width / 2) / scale + 240;
        const y = (event.clientY - rect.top - rect.height / 2) / scale + 144;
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

  return function draw(pre, text, records, enabled = true) {
    if (!pre || !canvas) return false;
    const isSlipstream = id === "slipstream-sleds";
    const grid = isSlipstream ? null : extractTextGrid(text, records);
    if (!isSlipstream && !grid) return false;
    if (!enabled) return true;

    const density = pre.isConnected
      ? Math.max(1, Math.min(3, (typeof window !== "undefined" ? window.devicePixelRatio : 1) || 1))
      : Number(pre.dataset?.scale || 1);
    if (canvas.width !== Math.round(480 * density)) {
      canvas.width = Math.round(480 * density);
      canvas.height = Math.round(288 * density);
    }
    const ctx = canvas.getContext("2d", { alpha: false });
    if (!ctx) return false;

    zones = [];
    ctx.save();
    try {
      ctx.setTransform(canvas.width / 480, 0, 0, canvas.height / 288, 0, 0);
      if (isSlipstream) {
        drawSlipstreamSleds(ctx, parseSlipstreamState(text, records), zones);
      } else {
        drawExtractedGrid(ctx, id, grid, zones);
      }
    } catch {
      return false;
    } finally {
      ctx.restore();
    }

    const lines = String(text || "").replace(/\r/g, "").split("\n");
    const start = isSlipstream ? 1 : grid.startLine;
    const end = isSlipstream ? Math.max(1, lines.length - 1) : grid.endLine;
    const title = document.createElement("span");
    title.className = "midway-title";
    title.textContent = lines[0] || id;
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
    pre.replaceChildren(title, heading, hidden, canvas, footer);
    return true;
  };
}
