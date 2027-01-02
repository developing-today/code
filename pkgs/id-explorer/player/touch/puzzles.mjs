// Logic puzzles and board games: tap a square, then a number or a target.
import { edges, find, group, key, keys, message, nextSeed, numbers, pad, plural, repeats, spotIndex, spotName } from "./parts.mjs";

const range = (n, from = 0) => Array.from({ length: n }, (_, i) => from + i);
const pointer = (x, y) => JSON.stringify({ type: "pointer", event: "release", button: "primary", is_click: true, x, y });

// Kuromasu and Nurikabe cycle a square's mark on each tap.
function marks(r, { n, clue, look, status, guide }) {
  return {
    status, guide, notes: [r.message],
    cells: { columns: n, items: range(n * n).map(i => {
      const number = clue(i), mark = r.cells[i];
      return number ? { t: number, tone: "given", name: `${spotName(i, n)}: clue ${number}` }
        : { t: look[mark]?.[0] ?? "", tone: look[mark]?.[1], do: spotName(i, n).toLowerCase(), off: r.won,
          name: `${spotName(i, n)}: ${look[mark]?.[2] ?? "blank"}` };
    }) },
    groups: [keys(key("Undo", "undo", { off: !r.moves || r.won }), key("Start over", "reset", { off: !r.moves && !r.won }), key("New puzzle", "new"))],
  };
}

export const puzzles = {
  masyu({ r }) {
    if (!r.pearls || !r.lines) return null;
    const drawing = r.phase === "draw", watching = r.viewer === "spectator";
    const point = (row, col) => {
      const clue = r.pearls[row][col];
      const pearl = clue === "o" ? "white pearl" : clue === "*" ? "black pearl" : "";
      return { tone: pearl || "dot", name: `row ${row}, column ${col}${pearl && ", " + pearl}` };
    };
    // Interleave points with one button per shared edge. The guest stores
    // right (2) and down (4) in the hex digit at the starting point.
    const columns = r.cols * 2;
    const items = range(columns * r.rows * 2).map(i => {
      const y = Math.floor(i / columns), x = i % columns;
      const row = (y - 1) >> 1, col = (x - 1) >> 1;
      if (!y || !x) return { t: x % 2 ? col : y % 2 ? row : "" };
      if (x % 2 && y % 2) return point(row, col);
      if (!(x % 2 || y % 2)) return {};
      const down = !(y % 2), direction = down ? "down" : "right";
      const end = down ? point(row + 1, col) : point(row, col + 1);
      const on = !!(parseInt(r.lines[row][col], 16) & (down ? 4 : 2));
      return {
        tone: direction, do: `link ${row} ${col} ${direction}`, off: watching || !drawing,
        name: `${direction} edge from ${point(row, col).name} to ${end.name}, ${on ? "drawn" : "clear"}`,
        on,
      };
    });
    const progress = r.phase === "done" ? "Solved! Choose Next for another puzzle"
      : r.phase === "lost" ? "Lost. Choose Reset to retry or Next to skip"
      : plural(items.filter(item => item.on).length, "line");
    return {
      cells: { columns, items, look: "masyu" },
      status: `Puzzle ${r.puzzle} · ${progress} · Score ${r.score} · Strikes ${r.strikes}/${r.strike_limit} · Hints ${r.hints_puzzle}/${r.hint_limit}`,
      notes: [r.last_msg],
      guide: "Tap a gap to draw or erase a line. Make one loop. Go straight through white pearls and turn immediately before or after. Turn at black pearls and go straight on both sides.",
      groups: watching ? [] : [
        keys(key("Undo", "undo"), key("Check", "check"), key("Hint", "hint", { off: !drawing })),
        keys(key("Reset", "reset"), key("Next", "next", { off: drawing }), key("New", "new 1"), key("Help", "help")),
      ],
    };
  },

  kenken({ r, state }) {
    const n = 6, cage = [], goal = {}, values = [...r.values].map(v => v === "0" ? "" : v), bad = repeats(values, n);
    r.cages.forEach((line, k) => {
      const [spots, total] = line.split(": ");
      spots.split(" ").forEach((spot, j) => { const i = spotIndex(spot, n); cage[i] = k; if (!j) goal[i] = total; });
    });
    return numbers({
      state, n, won: r.won,
      squares: values.map((value, i) => ({ value, notes: r.notes[i], sub: goal[i], edges: edges(i, n, cage), bad: bad[i] })),
      place: (i, d) => `${spotName(i, n).toLowerCase()} ${d}`, note: (i, d) => `note ${spotName(i, n).toLowerCase()} ${d}`,
      erase: i => values[i] ? `clear ${spotName(i, n).toLowerCase()}` : `note ${spotName(i, n).toLowerCase()} ${r.notes[i]}`,
      more: [key("Undo", "undo", { off: !r.history_length || r.won }), key("Start over", "reset"), key("New puzzle", "new")],
      status: r.won ? "Solved!" : `${r.filled} of 36 filled${r.conflicts ? " · " + plural(r.conflicts, "clash", "clashes") : ""}`,
      guide: "Each row and column holds 1 to 6 once. Each outlined cage makes its number with its sign.",
    });
  },
  "skyscrapers-puzzle"({ r, state }) {
    const n = 5, values = [...r.values].map(v => v === "0" ? "" : v), bad = repeats(values, n);
    const clue = (t, name) => ({ t, tone: "clue", name });
    return numbers({
      state, n, won: r.won,
      squares: values.map((value, i) => ({ value, notes: r.notes[i], fixed: r.givens.includes(spotName(i, n)), bad: bad[i] })),
      place: (i, d) => `${spotName(i, n).toLowerCase()} ${d}`, note: (i, d) => `note ${spotName(i, n).toLowerCase()} ${d}`,
      erase: i => values[i] ? `clear ${spotName(i, n).toLowerCase()}` : `note ${spotName(i, n).toLowerCase()} ${r.notes[i]}`,
      more: [key("Undo", "undo", { off: !r.history_length || r.won }), key("Start over", "reset"), key("New puzzle", "new")],
      frame: items => [clue(""), ...[...r.top].map(t => clue(t)), clue(""),
        ...range(n).flatMap(y => [clue(r.left[y]), ...items.slice(y * n, y * n + n), clue(r.right[y])]),
        clue(""), ...[...r.bottom].map(t => clue(t)), clue("")],
      status: r.won ? "Solved!" : `${r.filled} of 25 filled${r.conflicts ? " · " + plural(r.conflicts, "clash", "clashes") : ""}${r.clues_off ? " · " + plural(r.clues_off, "clue") + " off" : ""}`,
      guide: "Heights 1 to 5 once in every row and column. Each number at the edge counts the towers you can see from there.",
    });
  },
  "killer-sudoku"({ r, state }) {
    const n = 9, first = {}, spot = i => `${Math.floor(i / n) + 1} ${i % n + 1}`;
    r.cage_of.forEach((cage, i) => { first[cage] ??= i; });
    return numbers({
      state, n, won: r.won,
      squares: range(81).map(i => {
        const value = r.cells[Math.floor(i / n)][i % n], given = r.givens[Math.floor(i / n)][i % n] !== ".";
        const cage = r.cage_of[i];
        return { value: value === "." ? "" : value, fixed: given, notes: r.notes[i], bad: r.conflicts.includes(i),
          sub: first[cage] === i ? r.cage_sums[cage] : undefined, edges: edges(i, n, r.cage_of) };
      }),
      place: (i, d) => `place ${spot(i)} ${d}`, note: (i, d) => `note ${spot(i)} ${d}`, erase: i => `clear ${spot(i)}`,
      more: [key("Start over", "reset"), ...["easy", "medium", "hard"].map(level => key(`New ${level}`, `new ${nextSeed(r)} ${level}`))],
      status: r.won ? "Solved!" : `${r.cells.join("").replaceAll(".", "").length} of 81 filled · ${plural(r.mistakes, "mistake")}`,
      guide: "Sudoku, and the digits in each outlined cage add up to its small number without repeating.",
    });
  },
  "cage-sudoku"({ r, text, state }) {
    const n = r.side, spot = i => `${Math.floor(i / n) + 1} ${i % n + 1}`, cage = [], goals = {}, won = r.phase !== "in_progress";
    const operations = { "+": "sum", "-": "difference", "*": "product", "/": "quotient", "=": "fixed value" };
    const constraints = r.cages.map(({ goal, cells }, k) => {
      for (const i of cells) cage[i] = k;
      goals[Math.min(...cells)] = goal;
      const members = cells.map(i => `row ${Math.floor(i / n) + 1} column ${i % n + 1}`);
      return `Cage ${operations[goal.at(-1)]} ${goal.slice(0, -1)}: ${members.join(", ")}`;
    });
    const values = [...r.cells].map(value => value === "0" ? "" : value);
    const board = numbers({
      state, n, won,
      squares: values.map((value, i) => ({ value, notes: r.notes[i], sub: goals[i], edges: edges(i, n, cage), bad: r.clashes.includes(i) })),
      place: (i, d) => `set ${spot(i)} ${d}`, note: (i, d) => `note ${spot(i)} ${d}`, erase: i => `clear ${spot(i)}`,
      more: [key("Undo", "undo", { off: !r.moves }), key("Hint", "hint", { off: won }), key("Check", "check"), key("Start over", "reset"),
        ...range(4, 1).map(p => key(`Puzzle ${p}`, `puzzle ${p}`, { on: r.puzzle === p }))],
      status: won ? "Solved!" : `${r.puzzle_name} · ${values.filter(Boolean).length} of ${n * n} filled${r.conflicts ? " · " + plural(r.conflicts, "clash", "clashes") : ""}`,
      notes: [message(text)],
      guide: "Each row and column holds every digit once. The digits in each outlined cage make its number with its sign.",
    });
    board.cells.items.forEach((item, i) => {
      item.name += `. ${constraints[cage[i]]}`;
    });
    return board;
  },
  fillomino({ r, state }) {
    const n = r.size, spot = i => `${Math.floor(i / n) + 1} ${i % n + 1}`;
    const value = i => { const y = Math.floor(i / n), x = i % n; return (r.clues[y][x] + r.cells[y][x]).replaceAll(".", "").slice(0, 1); };
    const values = range(n * n).map(value);
    return numbers({
      state, n, max: 9, won: r.won,
      squares: values.map((number, i) => ({ value: number, fixed: r.clues[Math.floor(i / n)][i % n] !== ".", edges: number ? edges(i, n, values) : "" })),
      place: (i, d) => `set ${spot(i)} ${d}`, erase: i => `clear ${spot(i)}`,
      more: [key("Start over", "reset", { off: !r.moves }), ...[5, 6, 7].map(size => key(`New ${size}×${size}`, `new ${nextSeed(r)} ${size}`))],
      status: r.won ? "Solved!" : `${values.filter(Boolean).length} of ${n * n} filled`,
      guide: "Fill every square so that each touching group of equal numbers has exactly that many squares.",
    });
  },
  kuromasu: ({ r }) => {
    const clues = r.clues.split(",");
    return marks(r, {
      n: 7, clue: i => clues[i] === "0" ? "" : clues[i], look: { "#": ["", "shade", "shaded"], o: ["•", "", "kept white"] },
      status: r.won ? "Solved!" : `${r.clues_off} of ${clues.filter(c => c !== "0").length} clues to go${r.touching ? " · shaded squares touch" : ""}${r.white_parts > 1 ? " · white is split" : ""}`,
      guide: "Tap to shade, tap again to keep white. Each number counts the white squares it sees along its row and column, itself included. Shaded squares never touch, and white stays in one piece.",
    });
  },
  nurikabe: ({ r }) => marks(r, {
    n: 7, clue: i => /\d/.test(r.cells[i]) ? r.cells[i] : "", look: { "#": ["≈", "shade", "sea"], "*": ["●", "", "island"] },
    status: r.won ? "Solved!" : `Sea ${r.sea}${r.sea_parts > 1 ? ` · in ${r.sea_parts} pieces` : ""}${r.pools ? " · " + plural(r.pools, "pool") : ""}`,
    guide: "Tap for sea (≈), again for island (●), and again to clear. Each number is an island of that many squares, the sea is one piece, and no 2×2 block is all sea.",
  }),
  slitherlink({ r }) {
    const next = { ".": "line", "#": "cross", x: "clear" };
    return {
      status: r.won ? "Solved! One closed loop." : `${plural([...r.h_edges, ...r.v_edges].join("").replace(/[^#]/g, "").length, "edge")} drawn`,
      loop: { n: r.size, clues: r.clues, h: r.h_edges, v: r.v_edges,
        tap: (kind, y, x) => r.won ? null : `${next[(kind === "h" ? r.h_edges : r.v_edges)[y][x]]} ${kind} ${y + 1} ${x + 1}` },
      groups: [keys(key("Start over", "reset", { off: !r.moves }), ...[5, 7, 10].map(size => key(`New ${size}×${size}`, `new ${nextSeed(r)} ${size}`)))],
      guide: "Tap between two dots to draw an edge, again to cross it out, again to clear it. Draw one closed loop; each number counts the loop's edges around it.",
    };
  },
  "letter-lattice"({ r }) {
    const n = 4, letters = r.grid.join(""), path = r.path_cells.map(cell => typeof cell === "string" ? spotIndex(cell, n) : cell);
    return {
      status: r.over ? `Time! ${plural(r.score, "point")}, ${plural(r.found.length, "word")}` : `${r.seconds_left}s · ${plural(r.score, "point")} · ${r.found.length} of ${r.words_total} words`,
      cells: { columns: n, look: "dice", items: range(n * n).map(i => ({ t: letters[i], do: spotName(i, n).toLowerCase(), off: r.over,
        on: path.includes(i), sub: path.includes(i) ? path.indexOf(i) + 1 : undefined, name: `${letters[i]} at ${spotName(i, n)}` })) },
      notes: [r.path || r.message, r.found.length ? "Found: " + r.found.join(", ") : "", r.over && r.missed_words.length ? "Missed: " + r.missed_words.slice(0, 40).join(", ") : ""].filter(Boolean),
      groups: [keys(key("Enter word", "enter", { off: r.path.length < 3 || r.over, tone: "primary" }), key("Back", "back", { off: !r.path }),
        key("Clear", "clear", { off: !r.path }), key("Finish round", "end", { off: r.over }), key("New board", "new"))],
      guide: "Tap touching letters in any direction to spell words of three letters or more, each die once per word.",
    };
  },
  hnefatafl({ r, state }) {
    const n = 11, at = i => r.board[i], over = r.phase !== "playing";
    const mine = piece => r.turn === "attackers" ? piece === "A" : piece === "D" || piece === "K";
    const name = i => "abcdefghijk"[i % n] + (n - Math.floor(i / n)), special = i => [0, 10, 60, 110, 120].includes(i);
    const from = !over && Number.isInteger(state.at) && mine(at(state.at)) ? state.at : null, reach = new Set();
    if (from !== null) for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]])
      for (let x = from % n + dx, y = Math.floor(from / n) + dy; x >= 0 && y >= 0 && x < n && y < n && at(y * n + x) === "."; x += dx, y += dy)
        if (at(from) === "K" || !special(y * n + x)) reach.add(y * n + x);
    const show = { A: ["⚔", "red"], D: ["🛡", "blue"], K: ["♚", "gold"], ".": ["", ""] };
    return {
      status: over ? `${r.winner === "attackers" ? "Attackers" : "Defenders"} win!` : `${r.turn === "attackers" ? "Attackers" : "Defenders"} to move`,
      cells: { columns: n, look: "plain", items: range(n * n).map(i => ({
        t: show[at(i)][0] || (special(i) ? "✕" : ""), tone: [show[at(i)][1], reach.has(i) && "target", special(i) && "special"].filter(Boolean).join(" "),
        do: reach.has(i) ? `${name(from)} ${name(i)}` : { at: mine(at(i)) ? i : null }, on: i === from || undefined, off: over, name: `${name(i)} ${{ A: "attacker", D: "defender", K: "king" }[at(i)] ?? "empty"}` })) },
      notes: [`${plural(r.attackers, "attacker")} · ${plural(r.defenders, "defender")}`],
      groups: [keys(key("New game", "reset", { off: !r.plies }))],
      guide: "Two players share the board. Pieces slide any distance in a straight line. Attackers surround the king; defenders bring him to a corner.",
    };
  },
  "harbor-hex"({ r, text, state }) {
    const rows = [[8, 13, 17], [4, 9, 14, 18], [1, 5, 10, 15, 19], [2, 6, 11, 16], [3, 7, 12]];
    const shown = text.split("\n").slice(1, 6).map(line => line.trim().split(/\s+/)), bars = { q: "─", r: "╲", s: "╱" };
    const open = n => { const y = rows.findIndex(row => row.includes(n)); return shown[y]?.[rows[y].indexOf(n)] === String(n).padStart(2, "0"); };
    const at = !r.result && open(state.at ?? 0) ? state.at : null;
    return {
      status: r.result ? (/draw/i.test(r.result) ? "Draw" : `${r.result} wins!`) : `${r.turn} to place`,
      hex: rows.map((row, y) => row.map((n, x) => {
        const mark = shown[y]?.[x] ?? "", placed = /^([XO])([qrs])$/.exec(mark);
        return placed ? { t: bars[placed[2]], sub: placed[1], tone: placed[1] === "X" ? "red" : "blue", off: true, name: `${n}: ${placed[1]} ${bars[placed[2]]}` }
          : { t: "", do: { at: n }, on: n === at, off: !!r.result, name: `Cell ${n}` };
      })),
      groups: [group("Lay the bridge", Object.entries(bars).map(([axis, bar]) => key(bar, at ? `${at} ${axis}` : undefined, { off: !at, then: { at: null },
        name: { q: "Across", r: "Down right", s: "Up right" }[axis] }))), keys(key("New game", "reset", { off: !r.moves }))],
      guide: "Two players share the board. Pick a cell, then a direction. X links west to east, O links north to south.",
    };
  },
  "hex-tactics"({ r, text, state }) {
    const over = r.outcome !== "in_progress", units = {}, ground = {}, order = { i: ["⚔", 1, 1], a: ["🏹", 1, 2], r: ["🐎", 2, 1] };
    const rows = [...text.matchAll(/^\s*r=(-?\d): +(.+)$/gm)].map(([, line, list]) => {
      const y = Number(line), start = Math.max(-3, -3 - y);
      return list.trim().split(/\s+/).map((mark, k) => { const spot = `${start + k},${y}`; if (/^[AB][iar]$/.test(mark)) units[spot] = mark; else ground[spot] = mark; return spot; });
    });
    const health = Object.fromEntries([...text.matchAll(/@(-?\d,-?\d):(\d+)hp/g)].map(([, spot, hp]) => [spot, hp]));
    const steps = (a, b) => { const [q, y] = a.split(",").map(Number), [u, v] = b.split(",").map(Number); return Math.max(Math.abs(q - u), Math.abs(y - v), Math.abs(q + y - u - v)); };
    const from = !over && units[state.at]?.[0] === r.turn ? state.at : null, kind = from && order[units[from][1]];
    const reach = spot => from && !units[spot] && steps(from, spot) <= kind[1];
    const strike = spot => from && units[spot] && units[spot][0] !== r.turn && steps(from, spot) <= kind[2] + 1;
    return {
      status: over ? (r.outcome === "draw" ? "Draw" : `Side ${r.outcome} wins!`) : `Round ${r.round} of 24 · Side ${r.turn} to act`,
      hex: rows.map(row => row.map(spot => {
        const unit = units[spot];
        return { t: unit ? order[unit[1]][0] : { S: "⛩", H: "⛰", F: "🌲" }[ground[spot]] ?? "", sub: unit ? health[spot] : undefined,
          tone: [unit && (unit[0] === "A" ? "red" : "blue"), reach(spot) && "target", strike(spot) && "danger"].filter(Boolean).join(" "),
          do: strike(spot) ? `attack ${from} ${spot}` : reach(spot) ? `move ${from} ${spot}` : { at: unit?.[0] === r.turn ? spot : null },
          then: { at: reach(spot) ? spot : from }, on: spot === from || undefined, off: over, name: `${unit ?? "hex"} at ${spot}` };
      })),
      notes: [r.shrine_holder ? `Side ${r.shrine_holder} holds the shrine: ${r.shrine_hold} of 3 rounds` : "Nobody holds the shrine",
        text.split("\n").at(-2)],
      groups: [keys(key("End turn", "end", { off: over, tone: "primary" }), key("Computer plays B", "bot", { on: r.bot_enabled, off: over }), key("New match", "reset"))],
      guide: "Tap a unit, then a lit hex to move or a red one to attack. Archers reach two hexes and riders move two. Hold the shrine for three rounds, or defeat the other squad.",
    };
  },
  "axiom-blocks"({ r, text, state }) {
    const lines = [...text.matchAll(/^(\d) ((?:\S ){6}\S)\s+\d (.{31,35})$/gm)];
    if (lines.length !== 5) return null;
    const words = lines.map(([, , , row]) => range(7).map(x => row.slice(x * 5, x * 5 + 5).trim())), n = 7;
    const word = i => words[Math.floor(i / n)][i % n], from = Number.isInteger(state.at) && word(state.at) !== "." ? state.at : null;
    const toward = i => from === null || word(i) !== "." ? "" : i === from + 1 && i % n ? "right" : i === from - 1 && from % n ? "left" : i === from + n ? "down" : i === from - n ? "up" : "";
    const won = r.phase !== "playing";
    return {
      status: `Room ${r.room} of 8: ${r.room_name}${won ? " · Cleared!" : ""} · ${plural(r.moves, "move")}, par ${r.par}`,
      tiles: { rows: lines.map(([, , row]) => row.replaceAll(" ", "")), look: { "@": { icon: "🙂", fill: "#0f6b66" }, O: { icon: "🪨" }, F: { icon: "🚩" }, "~": { fill: "#1f6fb2" }, K: { icon: "🔑" }, D: { icon: "🚪" }, X: { icon: "☠" } } },
      cells: { columns: n, look: "words", items: range(35).map(i => {
        const t = word(i), way = toward(i);
        return t === "." ? { t: way ? { right: "→", left: "←", up: "↑", down: "↓" }[way] : "", tone: way ? "target" : "empty", off: !way,
          do: way ? `shift ${from % n} ${Math.floor(from / n)} ${way}` : undefined, then: { at: i }, name: way ? `Move the word ${way}` : "Empty" }
          : { t, do: { at: from === i ? null : i }, on: from === i, tone: /^(IS|AND|NOT)$/.test(t) ? "verb" : "" };
      }) },
      notes: [r.active_rules.join(" · "), text.split("\n").at(-2)],
      groups: [pad(["w", "a", "s", "d"], { stick: "4way", repeat: 220 }), keys(key("Undo", "undo", { off: !r.moves }), key("Retry", "retry"),
        key(won ? "Next room" : "Skip room", "next", { tone: won ? "primary" : "" }))],
      guide: "The words are the rules. Tap a word, then an empty square beside it to slide it there. Make a sentence such as FLAG IS WIN, then walk to it.",
    };
  },
  "wireworld-lab"({ r, state }) {
    const n = r.width, tool = state.tool ?? "wire", board = r.board;
    return {
      status: `Step ${r.tick} · ${plural(r.heads, "spark")} on ${r.conductors} wires`,
      tiles: { rows: range(r.height).map(y => board.slice(y * n, y * n + n)), drag: true,
        look: { "#": { fill: "#b98422" }, H: { fill: "#4db8ff" }, t: { fill: "#e2574c" }, ".": {} },
        tap: (x, y) => ({ wire: "#", head: "H", tail: "t", erase: "." })[tool] === board[y * n + x] ? null : `${tool} ${x} ${y}` },
      groups: [group("Draw", ["wire", "head", "tail", "erase"].map(name => key({ wire: "Wire", head: "Spark", tail: "Tail", erase: "Erase" }[name], { tool: name }, { on: tool === name }))),
        keys({ t: "Run", do: "step", loop: 180 }, key("Step", "step", { repeat: 160 }), key("Step 10", "step 10")),
        group("Load", ["clock", "diode", "wire", "blank"].map(name => key(name === "blank" ? "Empty board" : name === "wire" ? "Plain wire" : name === "clock" ? "Clock" : "Diodes", `load ${name}`)))],
      guide: "Electricity from four rules. A spark runs along wire with its tail behind it. Draw wire, add a spark with a tail, and press Run.",
    };
  },
  "falling-sand-lab"({ r }) {
    const kinds = ["sand", "water", "oil", "fire", "wood", "acid", "wall", "erase"];
    return {
      status: `Painting ${r.element === "erase" ? "nothing (eraser)" : r.element}`,
      tiles: { rows: r.rows, drag: true, tap: (x, y) => `paint ${x} ${y}`, look: { ":": { fill: "#e0b45c" }, "~": { fill: "#2f7fd0" }, o: { fill: "#5a4632" },
        "^": { fill: "#ff7a2e" }, "#": { fill: "#8a5a33" }, "%": { fill: "#7ed957" }, X: { fill: "#6d7f99" }, "'": { fill: "#56657d" } } },
      groups: [group("Paint with", kinds.map(kind => key(kind[0].toUpperCase() + kind.slice(1), `pick ${kind}`, { on: r.element === kind }))),
        group("Brush", [1, 2, 3].map(size => key(["Small", "Medium", "Large"][size - 1], `brush ${size}`, { on: r.brush === size }))),
        keys(key("Clear", "clear"), key("New scene", `new ${nextSeed(r)}`))],
      guide: "Drag on the board to pour. Sand sinks in water, oil floats, fire burns wood and oil, acid eats almost anything.",
    };
  },
  "traffic-flow-sim"({ r, state }) {
    const spots = [[4, 4], [10, 4], [4, 10], [10, 10]], at = state.at ?? 0, [street, avenue, offset] = r.plans[at], done = r.tick >= r.horizon;
    const plan = (a, b, c) => `plan ${at} ${a} ${b} ${c % (a + b)}`, names = ["Top left", "Top right", "Bottom left", "Bottom right"];
    const dial = (label, value, min, max, set) => group(label, [key("−", set(value - 1), { off: value <= min || done, repeat: 200, name: label + " less" }),
      { t: String(value), tone: "value" }, key("+", set(value + 1), { off: value >= max || done, repeat: 200, name: label + " more" })], "stepper");
    return {
      status: `${done ? "Finished" : `Tick ${r.tick} of ${r.horizon}`} · ${r.through} cars through · average wait ${r.average_wait_tenths / 10}`,
      tiles: { rows: r.rows, tap: (x, y) => ({ at: spots.map(([a, b], k) => [Math.abs(a - x) + Math.abs(b - y), k]).sort((a, b) => a[0] - b[0])[0][1] }),
        marks: [[...spots[at], "aim"]], look: { "|": { icon: "↕", color: "#74f7d5" }, "-": { icon: "↔", color: "#ffd86b" }, " ": { fill: "#0f1a2c" }, ...Object.fromEntries(Object.entries({ ">": "▶", "<": "◀", "^": "▲", v: "▼" }).map(([ch, icon]) => [ch, { icon, color: "#ff9d8a", fill: "#22324c" }])) } },
      groups: [group("Junction", names.map((name, k) => key(name, { at: k }, { on: at === k }))),
        dial("Green for the street", street, 1, 30, v => plan(v, avenue, offset)), dial("Green for the avenue", avenue, 1, 30, v => plan(street, v, offset)),
        dial("Start delay", offset, 0, street + avenue - 1, v => plan(street, avenue, v)),
        keys(key("Run again", "reset", { tone: done ? "primary" : "" }), key("New city", `new ${nextSeed(r)}`))],
      guide: "Time the lights at four junctions to get as many cars through as you can in 400 ticks. Run again keeps your timings.",
    };
  },
  "boids-flock"({ r, text }) {
    const rows = text.split("\n").slice(1, 25);
    const dial = (label, word, value) => group(label, [key("−", `${word} ${value - 1}`, { off: value <= 0, name: label + " less" }), { t: String(value), tone: "value" },
      key("+", `${word} ${value + 1}`, { off: value >= 10, name: label + " more" })], "stepper");
    const bird = { fill: "#14233a", icon: "●", color: "#9fe8ff" };
    return {
      status: `${plural(r.boids, "bird")} · ${r.running ? "flying" : "paused"}`,
      tiles: { rows, tap: (x, y) => `goal ${x} ${y}`, look: { ...Object.fromEntries([..."<>^v/\\-|"].map(ch => [ch, bird])), P: { icon: "●", color: "#ff6b5e" }, O: { fill: "#56657d" }, G: { icon: "●", color: "#ffd86b" }, "+": { icon: "●", color: "#ffd86b" } } },
      groups: [keys(key(r.running ? "Pause" : "Fly", r.running ? "pause" : "run", { tone: "primary" }), key("Predator", r.predator ? "predator off" : "predator on", { on: r.predator }),
        key("Forget goal", "goal off", { off: !r.goal }), key("Start over", "reset")),
      dial("Keep apart", "sep", r.separation), dial("Fly the same way", "align", r.alignment), dial("Stay together", "cohere", r.cohesion),
      group("Flock size", [12, 24, 40].map(count => key(String(count), `boids ${count}`, { on: r.boids === count })))],
      guide: "Each bird follows three simple rules. Change them and watch the flock form or scatter. Tap the sky to send them there.",
    };
  },
  "gravity-slalom"({ r }) {
    const aiming = r.phase === "aiming", flying = r.phase === "flying";
    return {
      status: aiming ? `Course ${r.course + 1} · aim and launch` : flying ? `Gate ${r.gate} of ${r.gates.length} · ${plural(r.pulses, "boost")} left` : `${/won|clear|finish/.test(r.phase) ? "Course clear!" : "Lost in space"} · ${plural(r.score, "point")}`,
      tiles: { rows: r.rows, tap: (x, y) => aiming || flying ? pointer(x, y) : null, look: { S: { icon: "●", color: "#74f7d5" }, "@": { icon: "●", color: "#fff" }, "|": { fill: "#ffd86b" }, ":": { fill: "#6d5a2a" }, o: { fill: "#5b3f8f" }, O: { fill: "#a06bff" }, ".": { icon: "·", color: "#8fb3d9" } } },
      groups: [aiming && group("Turn", [key("↺", `aim ${(r.aim + 1) % 16}`, { name: "Turn left", repeat: 160 }), key("↻", `aim ${(r.aim + 15) % 16}`, { name: "Turn right", repeat: 160 })]),
        aiming && group("Power", [key("−", `power ${r.power - 1}`, { off: r.power <= 1, name: "Less power" }), { t: String(r.power), tone: "value" }, key("+", `power ${r.power + 1}`, { off: r.power >= 9, name: "More power" })], "stepper"),
        keys(aiming && key("Launch", "launch", { tone: "primary" }), key("New course", `new ${nextSeed(r)}`))].filter(Boolean),
      guide: "Bend the probe's path around the planets and through every gate in order. Tap the field to aim; in flight, tap to fire a short boost that way.",
    };
  },
  tangram({ r, state }) {
    const names = { L1: "Large 1", L2: "Large 2", M: "Medium", S1: "Small 1", S2: "Small 2", Q: "Square", P: "Slant" }, letter = { L: "L1", l: "L2", M: "M", S: "S1", s: "S2", Q: "Q", P: "P" };
    const rows = r.view_board.split("\n"), width = 80, piece = state.piece ?? "L1";
    const colors = { L: "#e4685d", l: "#f0a35e", M: "#f2d16b", S: "#7ed99a", s: "#4fc3c7", Q: "#6fa8ff", P: "#c38bff" };
    const go = (at, t, way) => ({ at, t, do: `${piece} ${way} 1`, repeat: 150, tone: "arrow", name: way, off: r.solved });
    return {
      status: r.solved ? "Solved!" : `${r.inside} of 7 inside the outline`,
      tiles: { rows: rows.map(row => row.padEnd(width).slice(0, width)), aspect: 0.5, tap: (x, y) => letter[rows[y]?.[x]] ? { piece: letter[rows[y][x]] } : null,
        look: { ".": { fill: "#33445f" }, " ": {}, "!": { fill: "#ff4d6d" }, "*": { fill: "#ff4d6d" }, ...Object.fromEntries(Object.entries(colors).map(([ch, fill]) => [ch, { fill: letter[ch] === piece ? "#ffffff" : fill }])) } },
      notes: [r.message],
      groups: [group("Piece", Object.entries(names).map(([id, name]) => key(name, { piece: id }, { on: piece === id }))),
        group(undefined, [go("nw", "◤", "nw"), go("up", "▲", "n"), go("ne", "◥", "ne"), go("left", "◀", "w"), { at: "mid", t: "Turn", do: `${piece} turn`, off: r.solved }, go("right", "▶", "e"), go("sw", "◣", "sw"), go("down", "▼", "s"), go("se", "◢", "se")], "pad"),
        keys(key("Flip", `${piece} flip`, { off: r.solved }), key("Place one for me", "hint", { off: r.solved }), key("Start over", "reset"), key("New puzzle", "new"))],
      guide: "Tap a piece to pick it up (it turns white), then slide and turn all seven to cover the outline without overlaps.",
    };
  },
  "loom-loop"({ r }) {
    const goal = "OUO", name = { "?": "Open", O: "Over", U: "Under" };
    return {
      status: r.solved ? "Woven!" : "Match the pattern",
      cells: { columns: 3, look: "wide", items: ["A over B", "A under C", "B over C"].map((want, i) => ({ t: name[r.loom[i]], sub: want, do: `tap:${i}`, on: r.loom[i] === goal[i], name: `${want}: ${name[r.loom[i]]}` })) },
      groups: [keys(key("Undo", "undo"), key("Start over", "reset"))],
      guide: "Three strands cross three times. Tap a crossing to weave it over, under or open again, until all three match the words beneath.",
    };
  },
  "quiet-march"({ r, state }) {
    const over = r.phase !== "in_progress", side = r.sealed ? "B" : "A", purse = r.sealed ? r.purse_b : r.purse_a;
    const picks = (state.turn === `${r.round}${side}` ? state.picks : null) ?? [], bid = Math.min(state.turn === `${r.round}${side}` ? state.bid ?? 0 : 0, purse), turn = `${r.round}${side}`;
    return {
      status: over ? (r.winner ? `Caravan ${r.winner} wins!` : "Draw") : `Round ${r.round} of 7 · Caravan ${side}'s secret plan`,
      cells: { columns: 7, items: range(7).map(i => ({ t: i === 3 ? "🌉" : i, on: picks.includes(i), off: over, do: { turn, bid, picks: picks.includes(i) ? picks.filter(p => p !== i) : [...picks, i].slice(-2) }, name: i === 3 ? "The bridge" : `Cell ${i}` })) },
      notes: [`A ${r.score_a} · B ${r.score_b}`, r.sealed ? "Caravan A is ready. Pass the screen to caravan B." : r.bridge ? `Caravan ${r.bridge} held the bridge.` : "Pick two cells and a bid."],
      groups: [group(`Bid from a purse of ${purse}`, [key("−", { turn, picks, bid: bid - 1 }, { off: bid <= 0 || over, name: "Bid less" }), { t: String(bid), tone: "value" }, key("+", { turn, picks, bid: bid + 1 }, { off: bid >= purse || over, name: "Bid more" })], "stepper"),
        keys(key("Seal the plan", picks.length === 2 ? `${picks.join(" ")} ${bid}` : undefined, { off: picks.length !== 2 || over, tone: "primary" }), key("New game", "reset"))],
      guide: "Two players, one screen. Plans that touch the bridge claim it, and the higher bid wins it. Every bid is spent. First to three points wins.",
    };
  },
  "cube-drills"({ r, text }) {
    const lines = text.split("\n"), done = r.finished, last = r.answered.at(-1);
    return {
      status: done ? `Finished: ${r.score} of ${r.length} right` : `Position ${r.current.number} of ${r.length} · ${plural(r.streak, "right answer")} in a row`,
      cells: done ? undefined : { columns: 6, look: "wide", items: [...range(6).map(i => ({ t: 6 - i, tone: "clue" })), ...[...r.current.opp].reverse().map(t => ({ t: t || "·", tone: "blue" })), ...[...r.current.me].reverse().map(t => ({ t: t || "·", tone: "red" }))] },
      notes: done ? [lines.find(line => line.startsWith("Last (")) ?? ""] : [`Them (blue): ${r.current.opp_pips} pips. You (red): ${r.current.me_pips} pips. You are on roll with the cube in the middle.`, lines.find(line => line.startsWith("Last (")) ?? ""].filter(Boolean),
      groups: [!done && keys(key("No double", "nd"), key("Double, they take", "dt"), key("Double, they pass", "dp")), keys(key("Repeat drill", "restart", { off: !last && !done }), key("New drill", `new ${nextSeed(r)}`, { tone: done ? "primary" : "" }))].filter(Boolean),
      guide: "Backgammon endings. Should you offer the doubling cube, and should they accept it?",
    };
  },
  "mini-crossword"({ r, text }) {
    const over = Boolean(r.solved || r.failed);
    const body = text.split("\nButtons:")[0];
    return {
      status: r.solved
        ? `Solved! Grade ${r.grade ?? "-"} · ${r.score ?? 0} pts`
        : r.failed
          ? `Grid failed · ${r.score ?? 0} pts`
          : `Grid ${r.puzzle_index ?? 1}/${r.puzzle_count ?? 16} · ${r.filled ?? 0}/${(r.filled ?? 0) + (r.open ?? 0)} filled · Strikes ${r.strikes ?? 0}/${r.strike_limit ?? 12}`,
      shown: body,
      notes: [`Round ${r.round ?? 1} · Streak ${r.streak ?? 0} · Hints ${r.hints ?? 0}/${r.hint_cap ?? 3} · Reveals ${r.reveals ?? 0}/${r.reveal_cap ?? 5}`],
      field: !over ? { label: "Word or command (e.g. across 1 CRAB, type HI)", go: "Enter", send: value => value } : undefined,
      groups: [
        !over && pad(["up", "left", "down", "right"], { stick: "4way", repeat: 160, mid: key("Turn", "turn") }),
        keys(
          !over && key("Hint", "hint"),
          !over && key("Check", "check", { tone: "primary" }),
          !over && key("Undo", "undo"),
          !over && key("Reveal", "reveal"),
          !over && key("Erase", "erase"),
          !over && key("Surrender", "surrender"),
          key("Next", "next", { tone: over ? "primary" : "" }),
          key("Restart", "restart"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Type `across 1 WORD`, `down 2 WORD`, or move the cursor and `type LETTERS`. Check marks wrong letters; budgets cap hints, reveals, and strikes.",
    };
  },
  "quarry-four"({ r, text }) {
    const outcome = r.outcome ?? r.app_result?.outcome ?? "in_progress";
    const over = outcome !== "in_progress";
    const seatLabel = `Seat ${["A", "B", "C", "D"][(r.seat ?? 1) - 1] ?? "A"}`;
    return {
      status: over
        ? `${outcome === "draw" ? "Draw" : `Winner: ${outcome}`} · ${r.turns ?? 0} moves`
        : `${seatLabel} to play${r.cpu ? " (CPU)" : ""} · ${r.moves_left ?? 0} left`,
      shown: text.split("\nButtons:")[0],
      notes: [`Scores: A ${r.p1 ?? 0} · B ${r.p2 ?? 0} · C ${r.p3 ?? 0} · D ${r.p4 ?? 0}${r.threat ? " · Threat!" : ""}`],
      groups: [
        !over && group("Column", [key("◀ Left", "a"), key("Drop", "x", { tone: "primary" }), key("Right ▶", "d")], "row"),
        keys(
          !over && r.cpu && key("CPU move", "c", { tone: "primary" }),
          !over && !r.cpu && key("Hint", "h"),
          !over && key("Auto", "b"),
          !over && key("Undo", "z"),
          r.turns === 0 && key(`Humans (${r.humans ?? 1})`, "u"),
          r.turns === 0 && key(`Level (${r.difficulty ?? 1})`, "v"),
          over && key("Next", "n", { tone: "primary" }),
          key("Reset", "reset"),
        ),
      ].filter(Boolean),
      guide: "Drop stones with A/D and X. First seat to connect four in a row, column, or diagonal wins.",
    };
  },
  "eight-queens"({ r, text }) {
    const outcome = r.app_result?.outcome ?? "in_progress";
    const solved = outcome === "solved";
    return {
      status: solved
        ? `Solved! ${r.found ?? 0}/92 found · ${r.score ?? 0} pts`
        : `Round ${r.round ?? 1} · ${r.queens ?? 0}/8 queens · ${r.conflicts ?? 0} conflicts`,
      shown: text.split("\nButtons:")[0],
      notes: [`Moves ${r.moves ?? 0} · Hints ${r.hints ?? 0} · Found ${r.found ?? 0}/92 · Banked ${r.banked ?? 0}`],
      groups: [
        !solved && pad(["w", "a", "s", "d"], { stick: "4way", repeat: 160, mid: key("Queen", "x", { tone: "primary" }) }),
        keys(
          !solved && key("Hint", "h"),
          !solved && key("Undo", "undo"),
          solved && key("Next", "next", { tone: "primary" }),
          key("Restart", "restart"),
        ),
      ].filter(Boolean),
      guide: "Move the cursor with W/A/S/D and press X to place or remove a queen. Keep all 8 queens safe from row, column, and diagonal attacks.",
    };
  },
  "twelve-bridges"({ r, text }) {
    const outcome = r.app_result?.outcome ?? "in_progress";
    const over = outcome !== "in_progress";
    return {
      status: over
        ? `${outcome === "draw" ? "Draw" : `${outcome} wins!`} · Grade ${r.grade ?? "-"}`
        : `${r.bridges ?? 12} bridges left · A ${r.score_a ?? 0} · B ${r.score_b ?? 0}`,
      shown: text.split("\nButtons:")[0],
      notes: [`Turns ${r.turns ?? 0} · Streak ${r.streak ?? 0}${r.cpu ? " · Solo vs CPU" : " · Hotseat"}`],
      groups: [
        !over && group("Bridge", [key("◀ Prev", "a"), key("Cross", "x", { tone: "primary" }), key("Next ▶", "d")], "row"),
        keys(
          (r.turns === 0 || over) && key(r.cpu ? "Hotseat" : "Solo vs CPU", "cpu"),
          over && key("Next", "next", { tone: "primary" }),
          r.turns > 0 && key("Reset", "reset"),
        ),
      ].filter(Boolean),
      guide: "Match the drawn colour card when a bridge of that colour is available. Crossed bridges burn behind you; trap your rival to win.",
    };
  },
  "river-crossing"({ r, text }) {
    const phase = r.phase ?? "in_progress";
    const over = phase === "won" || phase === "lost";
    const fieldVal = name => Array.isArray(r.fields) ? r.fields.find(f => f?.name === name)?.value : undefined;
    const homes = fieldVal("homes") ?? 0;
    const lives = fieldVal("lives") ?? 3;
    return {
      status: over
        ? `${phase === "won" ? "All bays filled!" : "Out of lives"} · ${r.score ?? 0} pts`
        : `Level ${r.level ?? 1} · Homes ${homes}/3 · Lives ${lives} · ${r.score ?? 0} pts`,
      shown: text.split("\nButtons:")[0],
      groups: [
        !over && pad(["up", "left", "down", "right"], { repeat: 180, stick: "4way", mid: key("Wait", "wait") }),
        keys(
          !over && key("Wait", "wait"),
          !over && key("Hint", "hint"),
          (phase === "lost" || r.score === 0) && key("Level", "level"),
          phase === "won" && key("Next", "next", { tone: "primary" }),
          key("Retry", "retry", { tone: phase === "lost" ? "primary" : "" }),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Dodge cars, ride logs and turtles, and fill all three bays (_) on the far bank before the clock runs out.",
    };
  },
  "basalt-borough"({ r, text }) {
    const lines = text.split("\n");
    const buttonsLine = lines.find(line => /^Buttons:\s*/i.test(line)) ?? "";
    const lower = buttonsLine.toLowerCase();
    const hasRow = buttonsLine.length > 0;
    const can = tok => !hasRow || lower.includes(`[${tok}]`);
    const over = /\b(LOSE|WIN):/i.test(text);
    const status = r?.day !== undefined ? `Day ${r.day} · Basalt Borough` : "Basalt Borough";
    return {
      status,
      shown: lines.filter(line => !/^Buttons:\s*/i.test(line)).join("\n"),
      groups: [
        !over && pad(["up", "left", "down", "right"], { repeat: 180, stick: "4way", mid: key("Mine", "mine", { tone: "primary" }) }),
        keys(
          !over && can("build") && key("Build", "build", { tone: "primary" }),
          !over && can("light") && key("Light", "light"),
          !over && can("stair01") && key("Stair 0-1", "stair01"),
          !over && can("stair12") && key("Stair 1-2", "stair12"),
          !over && can("step") && key("Step", "step"),
          can("undo") && key("Undo", "undo"),
          can("endless") && key("Endless", "endless", { tone: "primary" }),
          can("next") && key("Next", "next", { tone: "primary" }),
          can("retry") && key("Retry", "retry", { tone: over ? "primary" : "" }),
          can("help") && key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Mine basalt, place lights, link strata with stairs, and build your borough.",
    };
  },
  colony({ r, text }) {
    const lines = text.split("\n");
    const buttonRows = lines.filter(line => /^Buttons:\s*/i.test(line)).join(" ").toLowerCase();
    const hasRow = buttonRows.length > 0;
    const can = tok => !hasRow || buttonRows.includes(`[${tok}]`);
    const over = r?.phase === "won" || r?.phase === "lost";
    const status = r?.day !== undefined ? `Day ${r.day} · Colony` : "Colony";
    return {
      status,
      shown: lines.filter(line => !/^Buttons:\s*/i.test(line)).join("\n"),
      groups: [
        !over && pad(["w", "a", "s", "d"], { repeat: 180, stick: "4way", mid: key("Mine", "mine", { tone: "primary" }) }),
        !over && group("Actions", [
          can("harvest") && key("Harvest", "harvest"),
          can("build farm") && key("Build farm", "build farm"),
          can("build workshop") && key("Build workshop", "build workshop"),
          can("deposit") && key("Deposit", "deposit"),
          can("undo") && key("Undo", "undo"),
          can("hint") && key("Hint", "hint"),
        ], "row"),
        keys(
          can("next") && key("Next", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
          can("quit") && key("Quit", "quit"),
        ),
      ].filter(Boolean),
      guide: "Explore, mine and harvest resources, and build farms and workshops to grow the colony.",
    };
  },
  sokoban({ r, text }) {
    const lines = text.split("\n");
    const buttonsLine = lines.find(line => /^Buttons:\s*/i.test(line)) ?? "";
    const lower = buttonsLine.toLowerCase();
    const hasRow = buttonsLine.length > 0;
    const can = tok => !hasRow || lower.includes(`[${tok}]`);
    const won = Boolean(r?.won) || r?.phase === "won" || r?.phase === "cleared";
    const gaveUp = r?.phase === "gave_up" || r?.phase === "lost";
    const over = won || gaveUp;
    const status = won
      ? `Cleared!${r?.moves !== undefined ? ` · ${plural(r.moves, "move")}` : ""}`
      : `Episode ${r?.episode ?? 1}${r?.moves !== undefined ? ` · ${plural(r.moves, "move")}` : ""}${r?.pushes !== undefined ? ` · ${plural(r.pushes, "push", "pushes")}` : ""}`;
    return {
      status,
      shown: lines.filter(line => !/^Buttons:\s*/i.test(line)).join("\n"),
      groups: [
        !over && pad(["up", "left", "down", "right"], { repeat: 180, stick: "4way" }),
        keys(
          !over && can("undo") && key("Undo", "undo"),
          !over && can("hint") && key("Hint", "hint"),
          can("next") && key("Next", "next", { tone: "primary" }),
          key("Reset", "reset"),
          !over && can("give up") && key("Give up", "giveup"),
        ),
      ].filter(Boolean),
      guide: "Push every crate onto a goal. Crates can only be pushed, never pulled.",
    };
  },
  "mirror-market"({ r, text }) {
    const outcome = r?.app_result?.outcome ?? r?.phase ?? "in_progress";
    const over = outcome !== "in_progress";
    const trades = r?.trades ?? 0, par = r?.par ?? 0, score = r?.score ?? 0;
    const status = over ? `${outcome === "won" ? "Solved!" : "Finished"} · ${score} pts` : `Trades ${trades}${par ? ` / par ${par}` : ""} · ${score} pts`;
    return {
      status,
      shown: text.split("\nButtons:")[0],
      groups: [
        !over && group("Move", [key("Left", "a"), key("Swap / Flip", "x", { tone: "primary" }), key("Right", "d")], "row"),
        keys(
          !over && key("Undo", "u"),
          !over && key("Hint", "h"),
          over && key("Next", "n", { tone: "primary" }),
          key("Reset", "r"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Move between stalls (A/D) and trade or mirror (X) to align every stall under par.",
    };
  },
  cells({ r, text }) {
    const gen = r?.generation ?? 0, pop = r?.population ?? 0, score = r?.score ?? 0;
    const mode = r?.mode ?? "challenge", edits = r?.edits_left ?? 0;
    const status = `Gen ${gen} · Pop ${pop} · ${score} pts${mode === "challenge" ? ` · ${edits} edit${edits === 1 ? "" : "s"} left` : ""}`;
    const live = Array.isArray(r?.live) ? r.live : [];
    const w = Math.max(0, Number(r?.width ?? 0)), h = Math.max(0, Number(r?.height ?? 0));
    const showGrid = w > 0 && h > 0 && w * h <= 400;
    const liveSet = new Set(live.map(pt => `${pt[0]},${pt[1]}`));
    return {
      status,
      notes: [r?.goal ? `Goal: ${r.goal}` : ""].filter(Boolean),
      cells: showGrid ? {
        columns: w,
        items: range(w * h).map(i => {
          const x = i % w, y = Math.floor(i / w), alive = liveSet.has(`${x},${y}`);
          return { t: alive ? "■" : "", tone: alive ? "given" : "", do: `toggle ${x} ${y}`, name: `Cell ${x},${y}: ${alive ? "alive" : "dead"}` };
        }),
      } : undefined,
      shown: showGrid ? undefined : text.split("\nButtons:")[0],
      groups: [
        keys(
          key("Step", "step", { tone: "primary" }),
          key("Run", "run"),
          key("Hint", "hint"),
          key("Next", "next"),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ],
      guide: "Tap cells to toggle life, then Step or Run Conway's Game of Life to reach the goal.",
    };
  },
};
