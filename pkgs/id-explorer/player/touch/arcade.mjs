// Action, physics and tactics games. Boards come from the guest's own rows.
import { clamp, find, group, key, keys, message, nextSeed, pad, plain, plural, stepper, title } from "./parts.mjs";

const range = (n, from = 0) => Array.from({ length: n }, (_, i) => from + i);
const again = (label = "Play again", act = "reset") => key(label, act, { tone: "primary" });
const hidden = { fill: "#070d18" };
const wall = { fill: "#3d5a80" };

/** Lines of the text that match, each as its first capture. */
const rowsOf = (text, pattern) => text.split("\n").map(line => pattern.exec(line)?.[1]).filter(row => row !== undefined);
/** Rows drawn with a space between squares: "# . . Q". */
const spaced = row => [...row].filter((_, x) => x % 2 === 0).join("");
const choices = (label, names, act, chosen) => group(label, names.map(name => key(title(name), act(name), { on: chosen === undefined ? undefined : name === chosen })));

// Echo Spire, Vaultbreak and Horde Vanguard keep ghosts of earlier runs.
const ghost = { icon: "👻" };

export const arcade = {
  "sundial-sprint"({ r, text }) {
    const lines = text.split("\n"), dial = lines.slice(2, 9);
    const hasDial = dial.length === 7 && dial[3].includes("+");
    const playing = r.app_result?.outcome === "in_progress";
    return {
      arcade: true,
      status: `${r.ticks} of 24 beats · Heat ${r.heat}/3 · ${r.score} pts`,
      tiles: hasDial ? { rows: dial, look: {
        ".": { icon: "•", color: "#ffbf69" },
        "=": { icon: "=", fill: "#154b57", color: "#80ffdf" },
      } } : undefined,
      shown: hasDial ? undefined : text.split("\nButtons:")[0],
      notes: hasDial ? [lines[1], ...lines.slice(9, 12)] : [],
      groups: [
        playing && group("Steer", [key("CCW", "a"), key("Hold", "s"), key("CW", "d")], "row"),
        keys(playing ? key("Dash", "x", { tone: "primary" }) : key("Next", "next", { tone: "primary" }), key("Help", "help"), key("Reset", "reset")),
      ].filter(Boolean),
      guide: "Stay in the shade. A turns counterclockwise, S holds, D turns clockwise and X dashes.",
    };
  },
  "canopy-courier"({ r, text }) {
    const lines = text.split("\n"), beat = lines.findIndex(line => line.startsWith("Beats:"));
    const rows = rowsOf(text, /^\|(.+)\|$/).map(row => row.split(" ").join(""));
    const playing = r.app_result?.outcome === "in_progress";
    return {
      arcade: true,
      status: `Pod ${r.pod + 1} of 3 · ${r.ticks} of 48 beats · ${r.score} pts`,
      tiles: rows.length ? { rows } : undefined,
      shown: rows.length ? undefined : text,
      notes: [lines[1], lines.find(line => line.startsWith("Queued:")), beat < 0 ? "" : lines[beat + 1]].filter(Boolean),
      groups: [
        playing && group("Swing", [key("Pump", "w"), key("Brake", "s"), key("Release", "x", { tone: "primary" })], "row"),
        playing && group("Steer", [key("Left", "a"), key("Right", "d")], "row"),
        keys(!playing && key("Next", "next", { tone: "primary" }), key("Help", "help"), key("Reset", "reset")),
      ].filter(Boolean),
      guide: "Pump the vine, release at the forward apex, and steer toward the next pod. Keyboard: W, S, A, D, X.",
    };
  },
  "horde-survival"({ r }) {
    const over = r.phase !== "in_progress", perks = { wand: "Nearest foe", whip: "Both sides", garlic: "All around", heart: "More health", magnet: "Pull gems" };
    return {
      arcade: true,
      status: over ? (r.phase === "won" ? "You survived!" : "The horde got you") + ` · ${plural(r.kills, "kill")}` : `Beat ${r.beat} of 480 · level ${r.level} · ${plural(r.kills, "kill")}`,
      tiles: { rows: r.board, look: { "@": { icon: "🧙", fill: "#0f6b66" }, b: { icon: "🦇" }, z: { icon: "🧟" }, B: { icon: "👹" }, "*": { icon: "💎" } } },
      notes: [`Health ${r.hp}/${r.max_hp} · XP ${r.xp} · wand ${r.wand} · whip ${r.whip} · garlic ${r.garlic} · magnet ${r.magnet}`],
      groups: [r.offer.length > 0 && group("Level up: choose one", r.offer.map((name, i) => key(title(name), String(i + 1), { sub: perks[name], tone: "primary" }))),
        !over && pad(["w", "a", "s", "d"], { repeat: 150, stick: "4way", mid: key("Stop", "x") }), over && keys(again())].filter(Boolean),
      guide: "You attack by yourself. Keep walking, gather gems to level up, and last 480 beats.",
    };
  },
  "joust-flap"({ r, text }) {
    const lines = text.split("\n"), end = lines.findIndex(line => line.startsWith("Riders")), over = r.phase !== "in_progress";
    return {
      arcade: true,
      status: over ? `${r.phase === "won" ? "All waves cleared!" : "Unseated"} · ${plural(r.score, "point")}` : `Wave ${r.wave} of 3 · ${plural(r.lives, "life", "lives")} · ${plural(r.score, "point")}`,
      tiles: { rows: lines.slice(1, end), look: { P: { icon: "🐦", fill: "#0f6b66" }, X: { icon: "💥" }, E: { icon: "🦅", fill: "#5c2430" }, o: { icon: "🥚" }, "=": wall, "~": { fill: "#c2410c" }, "^": { icon: "✋", fill: "#c2410c" } } },
      notes: [lines[end + 1]],
      groups: [over ? keys(again()) : group(undefined, [key("◀", "a", { tone: "arrow", name: "Left", repeat: 150 }), key("Flap", "f", { tone: "primary" }), key("▶", "d", { tone: "arrow", name: "Right", repeat: 150 })], "row")],
      guide: "Flap to rise. Hit a rider from above to unseat it, then collect the egg.",
    };
  },
  "gauntlet-crawl"({ r, text }) {
    const lines = text.split("\n"), over = r.phase !== "in_progress", [hero] = r.party;
    return {
      arcade: true,
      status: over ? `${r.phase === "won" ? "You escaped!" : "The dungeon wins"} · ${plural(r.score, "point")}` : `Floor ${r.floor} of 3 · health ${hero.hp} · ${plural(r.keys, "key")} · ${plural(hero.potions, "potion")}`,
      tiles: { rows: lines.slice(1, 13), look: { "#": wall, W: { icon: "🛡", fill: "#0f6b66" }, V: { icon: "⚔", fill: "#0f6b66" }, Z: { icon: "🧙", fill: "#0f6b66" }, E: { icon: "🧝", fill: "#0f6b66" },
        g: { icon: "👻" }, r: { icon: "👺" }, G: { icon: "🕳", fill: "#4b2a5c" }, D: { icon: "🚪" }, k: { icon: "🔑" }, "%": { icon: "🍗" }, "!": { icon: "🧪" }, ">": { icon: "🏁" } } },
      notes: [plain(lines.find((line, i) => i > 13 && /[.!]$/.test(line)) ?? ""), `${r.monsters} monsters · ${r.generators} nests · ${plural(r.score, "point")}`],
      groups: [r.beat === 0 && !over && group("Hero", ["Warrior", "Valkyrie", "Wizard", "Elf"].map((name, i) => key(name, String(i + 1), { on: hero.hero === name }))),
        !over && pad(["w", "a", "s", "d"], { repeat: 190, stick: "4way", mid: key("Fire", "f", { tone: "primary", repeat: 260 }) }),
        !over && keys(key("Drink potion", "g", { off: !hero.potions })), over && keys(again())].filter(Boolean),
      guide: "Find the exit on each floor. Health always runs down: food restores it, keys open doors, and shooting a nest stops its monsters.",
    };
  },
  "missile-command"({ r, text }) {
    const over = r.phase !== "in_progress", from = r.board.findIndex(row => row.includes("+")), column = r.board[from]?.indexOf("+") ?? 12;
    const aim = (x, y) => over || from < 0 ? null : [...Array(Math.abs(x - column)).fill(x < column ? "a" : "d"), ...Array(Math.abs(Math.min(y, 12) - from)).fill(y < from ? "w" : "s"), "f"];
    return {
      arcade: true,
      status: over ? `${r.phase === "won" ? "The cities stand!" : "All cities lost"} · ${plural(r.score, "point")}` : `Wave ${r.wave} of 5 · ${plural(r.cities.filter(Boolean).length, "city", "cities")} · ${plural(r.score, "point")}`,
      tiles: { rows: r.board, tap: aim, look: { ".": { fill: "#0c1629" }, "+": { icon: "✛", color: "#74f7d5" }, v: { icon: "▼", color: "#ff6b5e" }, V: { icon: "▼", color: "#ffb14d" }, "^": { icon: "▲", color: "#9fe8ff" }, "*": { fill: "#ffb14d" },
        A: { icon: "▲", fill: "#0f6b66" }, a: { icon: "△", fill: "#2a3a55" }, x: { fill: "#5c2430" }, C: { icon: "🏙", fill: "#1d3a66" }, _: { fill: "#5c2430" }, "=": { fill: "#4a3a2a" } } },
      notes: [text.split("\n").at(-2)],
      groups: [over ? keys(again()) : group("Fire from", ["Left", "Middle", "Right"].map((name, i) => key(name, "jkl"[i], { sub: `${r.ammo[i]} left`, off: !r.silos[i] || !r.ammo[i] })), "row"),
        !over && pad(["w", "a", "s", "d"], { repeat: 90, stick: "4way", mid: key("Fire", "f", { tone: "primary" }) })].filter(Boolean),
      guide: "Tap the sky to fire there from the nearest silo. Aim ahead of a warhead: the blast takes a moment to arrive.",
    };
  },
  "stunt-bike-trials"({ r, text }) {
    const lines = text.split("\n"), done = r.state === "finished", down = r.state === "crashed";
    return {
      arcade: true,
      status: `${["Meadow", "Quarry", "Ridge"][r.course - 1]} · ${r.time / 10}s · ${r.progress}%${done ? " · Finished!" : down ? " · Crashed" : r.running ? "" : " · paused"}`,
      tiles: { rows: lines.slice(1, 15), look: { "#": { fill: "#4b6b3a" }, "@": { icon: "●", color: "#ffd86b" }, X: { icon: "✖", color: "#ff6b7d" }, o: { icon: "●", color: "#e8f4ff" }, P: { icon: "🚩" }, F: { icon: "🏁" }, g: { icon: "●", color: "#6d86a8" } } },
      notes: [lines[15]],
      groups: [!done && !down && group("Throttle", ["gas", "coast", "brake"].map(name => key(title(name), r.running ? name : [name, "run"], { on: r.throttle === name && r.running })), "row"),
        !done && !down && group("Lean", ["back", "center", "forward"].map(name => key(title(name), `lean ${name}`, { on: r.lean === name })), "row"),
        keys(down && key("Back to the last flag", ["restart", "run"], { tone: "primary" }), !done && !down && key(r.running ? "Pause" : "Ride", r.running ? "pause" : "run"),
          key("Start again", "retry", { tone: done ? "primary" : "" })),
        choices("Course", ["1", "2", "3"], n => `course ${n}`, String(r.course))].filter(Boolean),
      guide: "Give it gas and lean to keep both wheels down. Your head must not touch the ground.",
    };
  },
  "arc-sling"({ r, text }) {
    const rows = rowsOf(text, /^ ?\d+\|(.{64})\|$/), playing = r.phase === "in_progress", won = r.phase === "won" || /next/i.test(message(text)) && r.targets_left === 0;
    const aim = (x, y) => playing && x > 3 ? `angle ${clamp(Math.round(Math.atan2(rows.length - 3 - y, x - 3) * 180 / Math.PI), 5, 85)}` : null;
    return {
      arcade: true,
      status: `Stage ${r.stage} of ${r.total_stages} · ${plural(r.shots_left, "shot")} left · ${plural(r.score, "point")}`,
      tiles: rows.length && { rows, tap: aim, look: { Y: { fill: "#a8703a" }, "|": { fill: "#a8703a" }, G: { fill: "#7fd4e8" }, W: { fill: "#a8703a" }, w: { fill: "#7a5230" }, "#": { fill: "#6d7f99" }, S: { fill: "#8a99b0" }, s: { fill: "#5a687d" }, T: { fill: "#ff5d73" },
        ".": { icon: "·", color: "#ffd86b" }, ":": { icon: "·", color: "#6d86a8" }, x: { icon: "✖", color: "#6d86a8" }, "*": { icon: "●", color: "#ffd86b" }, "^": wall } },
      shown: rows.length ? undefined : text,
      notes: [message(text), `Wind ${r.wind > 0 ? "→" : r.wind < 0 ? "←" : ""} ${Math.abs(r.wind)}`],
      groups: [stepper("Angle", r.angle, { min: 5, max: 85, by: 5, set: v => `angle ${v}`, unit: "°" }), stepper("Power", r.power, { min: 10, max: 100, by: 5, set: v => `power ${v}`, unit: "%" }),
        choices("Shot", ["stone", "heavy", "split"], name => name, r.ammo),
        keys(key("Fire", "fire", { tone: "primary", off: !playing }), key("Show the path", "preview", { on: rows.some(row => row.includes(".")) }), key("Next stage", "next", { off: !won, tone: won ? "primary" : "" }), key("Retry stage", "retry"), key("Start over", "reset"))],
      guide: "Tap where the sling should point, set the power and fire. Knock down or hit every red target.",
    };
  },
  "orb-merge"({ r, text }) {
    const rows = rowsOf(text, /^\|(.{40})\|/), over = r.over || r.phase !== "playing";
    const orbs = ["", "#9fb4cc", "#6fa8ff", "#4fc3c7", "#f0a35e", "#7ed99a", "#ff8ab5", "#c38bff", "#ffd86b"], names = ["", "Pebble", "Drop", "Bead", "Amber", "Jade", "Rose", "Violet", "Sun"];
    return {
      arcade: true,
      status: over ? `${r.phase === "won" ? "You made the sun!" : "Over the line"} · ${plural(r.score, "point")}` : `${plural(r.score, "point")} · goal: ${text.match(/Target: (T\d \w+)/)?.[1] ?? "T" + r.target_tier}`,
      tiles: { rows, aspect: 0.5, tap: x => over ? null : [`col ${clamp(Math.round(x / 2), 0, 20)}`, "drop"], look: { ".": { fill: "#0f1a2c" }, "-": { fill: "#8a3a48" }, " ": { fill: "#0f1a2c" }, v: { icon: "▼", color: "#ffd86b" },
        ...Object.fromEntries(orbs.map((fill, i) => [String(i), { fill }]).slice(1)) } },
      notes: [message(text), r.next.length ? `Now ${names[r.next[0]] ?? "orb " + r.next[0]}, then ${r.next.slice(1).map(n => names[n] ?? n).join(", ")}` : ""],
      groups: [group(undefined, [key("◀", "a", { tone: "arrow", name: "Left", repeat: 110, off: over }), key("Drop", "drop", { tone: "primary", off: over }), key("▶", "d", { tone: "arrow", name: "Right", repeat: 110, off: over })], "row"), keys(key("Where will it land?", "scout", { off: over }), key("New game", "reset", { tone: over ? "primary" : "" }))],
      guide: "Tap above the bin to drop there. Two of the same orb merge into a bigger one. Do not let the pile cross the red line.",
    };
  },
  "chain-blobs"({ r, text }) {
    const lines = rowsOf(text, /^\|((?:[^|]{2}){6})\|?/), over = r.phase !== "in_progress", marks = [];
    const rows = lines.map((line, y) => range(6).map(x => { const [ch, extra] = line.slice(x * 2, x * 2 + 2); if (/[rgby]/.test(ch)) marks.push([x, y, extra === "*" ? "aim" : ""]); return ch.toUpperCase(); }).join(""));
    const blob = { R: { icon: "●", color: "#ff6b7d" }, G: { icon: "●", color: "#7ed99a" }, B: { icon: "●", color: "#6fa8ff" }, Y: { icon: "●", color: "#ffd86b" }, "#": { icon: "●", color: "#8a99b0" } };
    const next = [...text.matchAll(/\[([RGBY])\]/g)].map(([, ch]) => ({ R: "red", G: "green", B: "blue", Y: "yellow" }[ch]));
    return {
      arcade: true,
      status: `${title(r.mode)}${r.mode === "stage" ? ` ${r.stage}` : ""} · ${find(text, /Score: (\d+(?:\/\d+)?)/)} points${over ? (r.phase === "won" || r.phase === "cleared" ? " · Cleared!" : " · Topped out") : ""}`,
      tiles: rows.length && { rows, marks, look: blob },
      shown: rows.length ? undefined : text,
      notes: [message(text), next.length ? `Next: ${next.join(" over ")}` : "", `Best chain ${r.max_chain}`].filter(Boolean),
      groups: [!over && pad(["w", "a", "s", "d"], { stick: "4way", repeat: 170, mid: key("Drop", "drop", { tone: "primary" }) }),
        keys(key("Turn left", "q", { off: over }), key("Hint", "hint", { off: over }), over && r.mode === "stage" && r.stage < 5 && key("Next stage", `stage ${r.stage + 1}`, { tone: "primary" }), key("Start over", "reset")),
        choices("Stage", ["1", "2", "3", "4", "5"], n => `stage ${n}`, r.mode === "stage" ? String(r.stage) : ""), choices("Mode", ["stage", "endless", "fever"], name => `mode ${name}`, r.mode)].filter(Boolean),
      guide: "Four touching blobs of one colour pop, and what falls can pop again. ▲ turns the pair.",
    };
  },
  "tetromino-well"({ r, text }) {
    const rows = rowsOf(text, /^ ?\d+\|([^|]{10})\|/), over = r.topped_out || r.phase !== "in_progress";
    // Match the ordinary hold deck's horizontal DAS/ARR. Rotation and
    // hard drop are one command per press, not repeated cursor travel.
    const directions = pad(["q", "a", "drop", "d"], { stick: "2way-x", repeat: 160, mid: key("↺", "z", { name: "Turn the other way" }) });
    directions.items = directions.items.map(item => ["a", "d"].includes(item.do)
      ? { ...item, repeat: 160, repeatStart: 210 }
      : { ...item, repeat: 0 });
    return {
      arcade: true,
      status: `${over ? "Game over · " : ""}${plural(r.score, "point")} · ${plural(r.lines, "line")}`,
      tiles: rows.length && { rows, look: { "@": { fill: "#74f7d5" }, ":": { fill: "#1f5a58" }, "#": { fill: "#5d7fb0" }, ".": { fill: "#111d31" } } },
      shown: rows.length ? undefined : text,
      notes: [`Now ${r.current_piece}, then ${r.next_three.join(", ")}`],
      groups: [over ? keys(again("Try again", "retry"), key("Start over", "reset"))
        : r.paused ? keys(key("Resume", "resume")) : directions,
        !over && !r.paused && keys(key("Pause", "pause"), key("Restart", "retry"))].filter(Boolean),
      guide: "▲ turns the piece, ▼ drops it. Fill whole rows to clear them.",
    };
  },
  "bastion-turn"({ r, text, state }) {
    const lines = text.split("\n"), over = r.phase !== "in_progress";
    const grid = lines.filter(line => /^\d  /.test(line)).map(line => range(6).map(x => line.slice(3 + x * 3, 6 + x * 3).trim()));
    if (grid.length !== 6) return { status: `Sector ${r.sector} of 4`, shown: text, groups: [keys(key("Back to the board", find(text, /(help|legend|history)/i, "help").toLowerCase()))] };
    const squad = [...text.matchAll(/^ +(\*?)(\d) (\w+) \((\d),(\d)\) HP (\d+\/\d+) MV (\d) DMG (\d) \[(\w+)\]/gm)].map(([, on, n, name, x, y, hp, mv, dmg, state]) => ({ on: !!on, n, name, x: +x, y: +y, hp, mv: +mv, dmg, state }));
    const active = squad.find(mech => mech.on), foe = { E: "👹", V: "🦂", T: "🐗", D: "🐲" }, arrow = { "<": "←", ">": "→", "^": "↑", v: "↓" };
    const look = token => {
      const ch = token[0] ?? ".", mark = token.slice(1), aimed = mark.includes("!") || ch === "!";
      const t = /[123]/.test(ch) ? "🤖" : foe[ch] ?? { "#": "", B: "🏢", b: "🏚", C: "⚡", c: "💥", "~": "🌊", "^": "🕳", "+": "🔧", G: "👻" }[ch] ?? "";
      return { t, sub: /[123]/.test(ch) ? ch : foe[ch] ? arrow[mark[0]] : undefined, tone: [ch === "#" && "wall", aimed && "danger", ch === "~" && "blue"].filter(Boolean).join(" ") };
    };
    const aim = state.aim ?? "fire", ways = [["n", "▲"], ["w", "◀"], ["s", "▼"], ["e", "▶"]];
    const shards = Number(find(text, /Shards: (\d+)/, "0"));
    return {
      status: over ? (r.phase === "won" ? "Sector held!" : "The grid has fallen") : `Sector ${r.sector} of 4 · turn ${r.turn} · grid ${r.grid_power} of ${r.max_grid_power}`,
      compact: true,
      cells: { columns: 6, look: "arena", items: grid.flatMap((row, y) => row.map((token, x) => {
        const mech = squad.find(m => m.x === x && m.y === y), reach = active && active.state === "ready" && !mech && /^[.+^~!]/.test(token || ".") && Math.abs(active.x - x) + Math.abs(active.y - y) <= active.mv;
        const spot = look(token || ".");
        return { ...spot, tone: [spot.tone, reach && "target"].filter(Boolean).join(" "), on: mech ? mech.on : undefined, off: over || !mech && !reach,
          do: mech ? `select ${mech.n}` : reach ? `move ${x} ${y}` : undefined, name: `${mech ? mech.name : token || "empty"} at ${x}, ${y}` };
      })) },
      notes: [...squad.map(m => `${m.n} ${m.name}: health ${m.hp}, moves ${m.mv}, hits for ${m.dmg}, ${m.state}`), find(text, /^Notice: (.+)$/m)],
      groups: [!over && pad(ways.map(([way]) => `${aim} ${way}`), { stick: "4way", mid: key(title(aim), { aim: aim === "fire" ? "push" : "fire" }, { tone: "primary", sub: aim === "fire" ? "or push" : "or fire", name: `Arrows ${aim}. Tap to change.` }) }),
        keys(!over && key("End turn", "end", { tone: "primary" }), !over && key("Hold", "wait"), !over && key("Seal valve", "seal"), !over && key("Undo turn", "undo"), !over && key("Show a route", "route"),
          over && r.phase === "won" && key("Next sector", "next", { tone: "primary" }), key("New run", "retry", { tone: over && r.phase !== "won" ? "primary" : "" })),
        shards > 0 && choices(`Upgrades · ${plural(shards, "shard")}`, ["armor", "boost", "railgun", "capacitor"], name => `unlock ${name}`)].filter(Boolean),
      guide: "Every enemy shows where it will strike (red). Tap a mech, then a lit square to move. The arrows fire or push, which turns blows away from the buildings. Then end the turn.",
    };
  },
  "bloodline-ascent"({ r, text }) {
    const rows = rowsOf(text, /^\| ((?:. ){5})\|/).map(spaced), fight = /--- COMBAT: (.+?) ---/.exec(text)?.[1], over = r.phase !== "in_progress";
    const y0 = rows.findIndex(row => row.includes("@")), x0 = rows[y0]?.indexOf("@") ?? -1, here = rows.join("");
    const step = (x, y) => Math.abs(x - x0) + Math.abs(y - y0) === 1 && !over ? x > x0 ? "e" : x < x0 ? "w" : y > y0 ? "s" : "n" : null;
    const words = { HP: "Health", SHD: "shield", MP: "magic", LVL: "level", XP: "XP", ATK: "attack", DEF: "defence", Anc: "ancestors" };
    const facts = text.split("\n").slice(1, 3).join(" · ").replaceAll(" | ", " · ").replace(/\b(?:HP|SHD|MP|LVL|ATK|DEF|Anc)\b/g, word => words[word]);
    return {
      compact: true,
      status: over ? (r.won ? "The spire is yours!" : `Generation ${r.generation} has fallen`) : fight ? `Fighting ${fight}` : `Generation ${r.generation} · floor ${r.floor} of 6`,
      tiles: rows.length && !over && { rows, tap: step, look: { "@": { icon: "🧝", fill: "#0f6b66" }, ">": { icon: "🪜" }, E: { icon: "👹" }, X: { icon: "👺" }, B: { icon: "🐲" }, S: { icon: "⛩" }, $: { icon: "💰" }, G: { icon: "👻" } } },
      shown: rows.length || fight || over ? undefined : text,
      notes: [facts, fight && find(text, /^(Foe HP.+)$/m), message(text)].filter(Boolean),
      groups: over ? [group("Choose the heir", ["warden", "duelist", "mystic", "firstborn", "ember"].map(name => key(title(name), `heir ${name}`))), keys(again("Next generation", "retry"), key("Family tree", "lineage"))]
        : fight ? [keys(key("Attack", "attack", { tone: "primary" }), key("Guard", "guard"), key("Skill", "skill", { sub: "10 magic" }))]
          : rows.length ? [pad(["n", "w", "s", "e"], { repeat: 220, stick: "4way" }), keys(key("Search here", "loot"), key("Climb", "ascend", { tone: here.includes(">") ? "" : "primary" }), key("Ask for a blessing", "bless"), key("Duel the ghost", "duel", { off: !here.includes("G") && !/Echo|ghost/i.test(message(text)) }), key("Belongings", "inv"), key("Family tree", "lineage"))]
            : [keys(key("Back", find(text, /--- (LINEAGE)/) ? "lineage" : "inv"), key("New family", "reset"))],
      guide: "Walk into a foe to fight it, search caches and shrines where you stand, and climb the stairs. When a hero falls, an heir carries on.",
    };
  },
  "core-arena"({ r, text, state }) {
    const lines = text.split("\n"), rows = lines.filter(line => /^#.{11}#$/.test(line)), script = r.program ? r.program.split(";") : [], done = !["ready", "running"].includes(r.phase) && r.ticks > 0 && /won|lost|draw/.test(r.phase);
    const wrap = op => state.seen ? `IF_SEEN ${op}` : op, full = script.length >= 16;
    const word = op => op.replace("IF_SEEN ", "if seen: ").replace(/\b([NESW])$/, way => ({ N: "↑", E: "→", S: "↓", W: "←" }[way])).toLowerCase();
    const add = (t, op) => key(t, `prog add ${wrap(op)}`, { off: full, name: word(wrap(op)) });
    return {
      status: `${done ? { won: "You won!", lost: "You lost", draw: "Draw" }[r.phase] : `Tick ${r.ticks} of 40`} · control ${r.p1_control} to ${r.rival_control}`,
      tiles: rows.length && { rows, look: { "#": wall, "@": { icon: "🤖", fill: "#0f6b66" }, O: { icon: "🛡", fill: "#0f6b66" }, R: { icon: "👾" }, 1: { icon: "👾" }, 2: { icon: "👾" }, 3: { icon: "👾" }, s: { icon: "👾", fill: "#5c2430" }, "*": { icon: "◆", color: "#ffd86b" }, "+": { icon: "◆", color: "#74f7d5" }, "<": { icon: "◀", color: "#ff9d8a" }, ">": { icon: "▶", color: "#74f7d5" }, "^": { icon: "▲" }, v: { icon: "▼" } } },
      shown: rows.length ? undefined : text,
      notes: [lines[1]?.replaceAll("|", "·").replace(/ {2,}/g, " ").replace("P1 HP", "You: health").replace("Rival HP", "Rival: health").replaceAll("Ctrl", "control").replace("Score", "score"), rows.length ? lines[lines.findIndex(line => line.startsWith("LEDGER")) + 1] : ""].filter(Boolean),
      groups: [keys(key("Run", "run", { tone: "primary", off: done || !script.length }), key("One tick", "step", { off: done || !script.length, repeat: 220 }), key("Start again", "reset")),
        group(`Your robot's program · ${script.length} of 16 · tap a step to remove it`, script.map((op, i) => key(word(op), script.length > 1 ? `prog load ${script.filter((_, j) => j !== i).join(";")}` : "prog clear", { sub: i + 1 }))),
        group("Add a step", [key("Only if it sees a foe", { seen: !state.seen }, { on: !!state.seen }), add("Look around", "SCAN"), add("Shield", "SHIELD"), add("Hack", "HACK"), add("Wait", "NOP")]),
        group("Move", [["↑", "N"], ["←", "W"], ["↓", "S"], ["→", "E"]].map(([t, way]) => add(t, `MOVE ${way}`)), "row"), group("Fire", [["↑", "N"], ["←", "W"], ["↓", "S"], ["→", "E"]].map(([t, way]) => add(t, `FIRE ${way}`)), "row"),
        choices("Ready-made programs", ["hunter", "fortress", "hacker", "swarmer"], name => `prog preset ${name}`), choices("Rival", ["1", "2", "3", "4", "5"], n => `rival ${n}`, String(r.rival_tier))],
      guide: "You write the program; the robot repeats it one step per tick. Knock out the rival, or hold the relays (◆) until you reach 25 control.",
    };
  },
  "echo-spire"({ r, text }) {
    const lines = text.split("\n"), rows = lines.filter(line => /^#.{15}#$/.test(line)), cleared = r.clearedRooms.includes(r.room), here = rows.some(row => row.includes("E"));
    return {
      arcade: true,
      status: `Room ${r.room} of 12: ${r.roomName} · ${plural(r.deaths, "fall")}${cleared ? " · cleared" : ""}`,
      tiles: rows.length && { rows, look: { "#": wall, "@": { icon: "🧗", fill: "#0f6b66" }, E: { icon: "🚪", fill: "#2a5c3a" }, "^": { icon: "▲", color: "#ff8d7a" }, S: { icon: "⚙", color: "#ffb14d" }, "|": { fill: "#c23a4c" }, ":": { fill: "#3a2632" }, B: { icon: "🟨" }, "*": { icon: "◆", color: "#74f7d5" }, G: ghost, W: ghost, C: ghost, X: { icon: "✖", color: "#ff6b7d" }, ".": { fill: "#101b2e" } } },
      shown: rows.length ? undefined : text,
      notes: [find(text, /(Dash:\w+)/).replace("Dash:", "Dash ").toLowerCase(), lines.at(-2)],
      groups: [pad(["up", "left", "down", "right"], { repeat: 170, stick: "4way", mid: key("Dash", "dash", { tone: "primary" }) }), keys(key("Wait", "wait"), key("Retry", "retry"), key("Next room", "next", { tone: cleared || !here ? "primary" : "" }), key("Show ghosts", "overlay", { on: /[GWCX]/.test(rows.slice(1, -1).join("")) || undefined })),
        choices("Room", range(12, 1).map(String), n => `room ${n}`, String(r.room))],
      guide: "Reach the door. Each move is one tick, so watch the saws and lasers. A dash crosses gaps, and ◆ gives it back.",
    };
  },
  "ghost-armada"({ r, text }) {
    const rows = rowsOf(text, /^\d\|((?:.{2}){15}.)\|$/).map(row => spaced(row + " ")), done = ["win", "loss", "draw"].includes(r.phase);
    const ship = (icon, fill) => ({ icon, fill }), ours = "#0f4f6b", theirs = "#5c2430", building = /FLEET BUILDER/.test(text);
    return {
      status: done ? { win: "Victory!", loss: "Defeat", draw: "Draw" }[r.phase] + ` · ${plural(r.score, "point")}` : `Fleet worth ${r.fleet_cost} of 100 · won ${r.wins}, lost ${r.losses}`,
      tiles: rows.length && { rows, look: { " ": hidden, ".": { fill: "#14233a" }, ":": { fill: "#1c2f4b" }, "#": { icon: "☄", fill: "#33404f" }, "~": { fill: "#4b2a6b" }, x: { icon: "✖", color: "#ff6b7d" }, D: ship("🚢", ours), C: ship("⛴", ours), F: ship("🛥", ours), V: ship("🚤", ours), d: ship("🚢", theirs), c: ship("⛴", theirs), f: ship("🛥", theirs), v: ship("🚤", theirs) } },
      shown: rows.length ? undefined : text,
      notes: [message(text)].filter(Boolean),
      groups: [keys(!building && key("Battle", "engage", { tone: "primary", off: !r.budget_valid }), !building && key("One tick", "step", { off: !r.budget_valid }), key(building ? "Back to the map" : "Build a fleet", "fleet")),
        building && group("Add a ship", ["dreadnought", "cruiser", "frigate", "corvette"].map((name, i) => key(title(name), `add ${name}`, { sub: `${[40, 25, 15, 10][i]} points` }))),
        building && group("Remove a ship", ["dreadnought", "cruiser", "frigate", "corvette"].map(name => key(title(name), `remove ${name}`))),
        choices("Ready-made fleets", ["balanced", "swarm", "brawler", "lancer"], name => `preset ${name}`), choices("Formation", ["wedge", "line", "flank", "turtle"], name => `stance ${name}`, r.stance), choices("Orders", ["focus", "kite", "rush", "screen"], name => `order ${name}`, r.order),
        choices("Rival", ["1", "2", "3", "4", "self"], name => `rival ${name}`, String(r.active_rival))].filter(Boolean),
      guide: "Choose ships, a formation and orders, then watch the battle. Your ships are blue. Asteroids block fire and nebulas hide ships.",
    };
  },
  "horde-vanguard"({ r, text }) {
    const lines = text.split("\n"), rows = lines.filter(line => /^#.{19}#$/.test(line)), over = ["dead", "victory"].includes(r.phase);
    const picks = [...text.matchAll(/^ *\[(\d)\] (.+?)(?: [—-] (.+))?$/gm)], shop = [...text.matchAll(/(\w+)\((\d+)sh\)/g)], shards = r.meta.currency;
    return {
      arcade: true,
      status: over ? (r.phase === "victory" ? "Ten waves survived!" : `You fell on wave ${r.wave}`) + ` · ${plural(r.score, "point")}` : `Wave ${r.wave} of 10 · health ${r.hp}/${r.max_hp} · level ${r.level}`,
      tiles: rows.length && { rows, look: { "#": wall, "@": { icon: "🧙", fill: "#0f6b66" }, s: { icon: "🧟" }, r: { icon: "🐺" }, c: { icon: "🐂" }, x: { icon: "🏹" }, w: { icon: "🐝" }, E: { icon: "👹" }, B: { icon: "🐲" }, ":": { icon: "●", color: "#ff8d7a" }, X: ghost, o: { icon: "◆", color: "#6fa8ff" }, O: { icon: "◆", color: "#c38bff" }, "+": { icon: "❤" }, "*": { icon: "🧲" }, $: { icon: "🎁" }, "/": { icon: "╱", color: "#ffd86b" }, "\\": { icon: "╲", color: "#ffd86b" }, "-": { icon: "—", color: "#ffd86b" }, "|": { icon: "|", color: "#ffd86b" }, ".": { fill: "#101b2e" } } },
      shown: rows.length ? undefined : text,
      notes: [find(text, /^(W: .+)$/m).replace("W:", "Weapons:").replace(/ +\| +P:/, " · perks:"), r.phase === "draft" ? "" : lines[lines.findIndex(line => line.startsWith("W: ")) + 1]].filter(Boolean),
      groups: [r.phase === "draft" && group("Level up: choose one", picks.map(([, n, name, what]) => key(name, `pick ${n}`, { sub: what, tone: "primary" })), "list"),
        !over && r.phase !== "draft" && pad(["w", "a", "s", "d"], { repeat: 150, stick: "4way", mid: key("Dash", "dash", { tone: "primary", sub: /cd [1-9]/.test(text) ? "resting" : undefined }) }),
        !over && r.phase !== "draft" && keys(key("Wait", ".", { repeat: 170 }), key("Wait 5", "step 5")), over && keys(again(), r.phase === "victory" && key("Keep going", "endless")),
        r.ticks === 0 && choices("Hero", ["vanguard", "arcanist", "bulwark"], name => `char ${name}`, r.char),
        r.ticks === 0 && keys(key(`Perk shop · ${plural(shards, "shard")}`, "shop")),
        shop.length > 0 && group("Buy a lasting perk", shop.map(([, id, cost]) => key(title(id), `buy ${id}`, { sub: `${cost} shards`, off: shards < Number(cost) })))].filter(Boolean),
      guide: "Every step is one tick and your weapons fire by themselves. Gather ◆ to level up and choose upgrades that work together.",
    };
  },
  "pinball-table"({ r, state }) {
    const over = r.phase === "over", rolling = r.balls.length > 0, power = state.power ?? 7;
    return {
      arcade: true,
      status: `${plural(r.score, "point")} · ${plural(r.balls_left, "ball")} left${r.mult > 1 ? ` · ×${r.mult}` : ""}${over ? " · game over" : ""}`,
      tiles: { rows: r.rows, look: { "#": wall, ".": { fill: "#101b2e" }, "^": { icon: "▲", color: "#6d86a8" }, "*": { icon: "▲", color: "#ffd86b" }, O: { icon: "●", fill: "#c23a4c", color: "#ffd8a8" }, R: { fill: "#7a5cc2" }, U: { icon: "◎", color: "#ffd86b" }, o: { icon: "●", color: "#ffffff" }, "\\": { fill: "#74f7d5" }, "/": { fill: "#74f7d5" }, "-": { fill: "#74f7d5" } } },
      groups: [over ? keys(again("Play again", "restart")) : rolling ? group(undefined, [key("Left", "l", { tone: "arrow", repeat: 140 }), key("Both", "b", { repeat: 140 }), key("Right", "r", { tone: "arrow", repeat: 140 })], "row")
        : group(undefined, [key("−", { power: power - 1 }, { off: power <= 1, name: "Less power" }), key(`Launch at ${power}`, `launch ${power}`, { tone: "primary" }), key("+", { power: power + 1 }, { off: power >= 9, name: "More power" })], "row"),
      !over && keys(key("Restart", "restart"))].filter(Boolean),
      guide: "Flip as the ball reaches the flippers. Light all three lanes at the top to raise the multiplier.",
    };
  },
  "sand-factory"({ r, text, state }) {
    const lines = text.split("\n"), rows = lines.filter(line => /^#.{22}#$/.test(line)), phase = r.app_result?.outcome;
    const free = r.mode === "sandbox" || (r.mode === "contract" && ["won", "lost"].includes(phase));
    const paid = r.mode === "contract" && phase === "in_progress" && Number.isInteger(r.budget_left);
    const available = free || (paid && r.budget_left >= 3);
    const hint = free ? "Hint · free" : !paid ? "Hint unavailable" : !available ? "Hint needs 3 budget"
      : r.hints ? "Repeat same hint · 3 budget" : "Hint · 3 budget";
    // The guest includes both a notice and a footer. Only the notice contains a free tip.
    const tip = lines.find(line => /^(Purchased tip: |HINT \(-3 budget, |HINT: (?!free |type hint)|Hint costs 3 budget)/.test(line));
    const kinds = { s: "Sand", "~": "Water", "#": "Stone", ">": "Belt →", "<": "Belt ←", F: "Furnace", C: "Hopper", E: "Emitter", L: "Lava", "^": "Fire", S: "Steam", a: "Acid", w: "Wood", o: "Oil", g: "Glass", i: "Iron", "*": "Ice", p: "Plant", G: "Gold" };
    const tool = state.tool ?? "s", from = state.from ?? 0;
    return {
      status: `${r.mode === "contract" ? `Contract ${r.contract}` : "Sandbox"} · tick ${r.tick} · budget ${r.budget_left}${tip ? ` · ${tip}` : ""}`,
      tiles: rows.length && { rows, drag: true, tap: (x, y) => tool === "erase" ? `paint . ${x} ${y}` : rows[y]?.[x] === tool ? null : `paint ${tool} ${x} ${y}`,
        look: { ".": { fill: "#101b2e" }, "#": { fill: "#56657d" }, s: { fill: "#e0b45c" }, "~": { fill: "#2f7fd0" }, "^": { fill: "#ff7a2e" }, S: { fill: "#b9c9dd" }, a: { fill: "#7ed957" }, w: { fill: "#8a5a33" }, o: { fill: "#3b2f26" }, g: { fill: "#a9ecff" }, i: { fill: "#8a99b0" }, L: { fill: "#e2411e" }, "*": { fill: "#cdeeff" }, p: { fill: "#3f9d4f" }, G: { fill: "#ffd700" }, ">": { icon: "→", fill: "#33404f" }, "<": { icon: "←", fill: "#33404f" }, E: { icon: "⏬", fill: "#33404f" }, C: { icon: "📥", fill: "#1d4a3a" }, F: { icon: "🔥", fill: "#5c2430" }, "@": { icon: "+", color: "#fff" } } },
      shown: rows.length ? undefined : text,
      notes: [find(text, /^(GOAL: .+)$/m).replace("GOAL:", "Goal:"), paid && `${r.hints} used · Hints lower your grade.`].filter(Boolean),
      groups: [keys({ t: "Run", do: "step 1", loop: 160 }, key("Step 10", "step 10"), key("Undo", "undo"), key("Start again", "clear")),
        keys(key(hint, "hint", { off: !available })),
        group("Draw with", [...Object.entries(kinds).map(([id, name]) => key(name, { tool: id }, { on: tool === id })), key("Eraser", { tool: "erase" }, { on: tool === "erase" })]),
        choices("Brush", ["1", "2", "3"], n => `brush ${n}`, find(text, /Brush (\d)/)), choices("Contract", ["1", "2", "3", "4"], n => `contract ${n}`, r.mode === "contract" ? String(r.contract) : ""), choices("Mode", ["contract", "sandbox"], name => `mode ${name}`, r.mode)],
      guide: "Drag to draw machines and materials, then press Run. Lava turns sand into glass; belts carry it to the hopper.",
    };
  },
  "stix-slice"({ r, text }) {
    const lines = text.split("\n"), rows = rowsOf(text, /^\| ((?:. ){24})\|$/).map(spaced), over = r.phase !== "in_progress";
    const y0 = rows.findIndex(row => row.includes("@")), x0 = rows[y0]?.indexOf("@") ?? 0;
    const go = (x, y) => { const dx = x - x0, dy = y - y0; return over || !dx && !dy || y0 < 0 ? null : Math.abs(dx) >= Math.abs(dy) ? `${dx > 0 ? "r" : "l"} ${Math.abs(dx)}` : `${dy > 0 ? "d" : "u"} ${Math.abs(dy)}`; };
    return {
      arcade: true,
      status: `Stage ${r.stage} of 5 · ${r.claimed_pct}% of 75% · ${plural(r.lives, "life", "lives")}${over ? (r.phase === "won" ? " · You won!" : " · Game over") : ""}`,
      tiles: rows.length && { rows, tap: go, look: { "#": { fill: "#2f7f78" }, ".": { fill: "#101b2e" }, "+": { fill: "#ffd86b" }, "@": { icon: "●", color: "#fff", fill: "#2f7f78" }, Q: { icon: "✺", color: "#ff6bd0" }, "*": { icon: "✹", color: "#ffb14d", fill: "#2f7f78" }, x: { icon: "✖", color: "#ff6b7d" } } },
      shown: rows.length ? undefined : text,
      notes: [message(text)].filter(Boolean),
      groups: over ? [keys(again())] : [pad(["u", "l", "d", "r"], { repeat: 90, stick: "4way", mid: key("Wait", "wait") }), group("Drawing speed", ["fast", "slow"].map(name => key(title(name), name, { on: r.draw_mode === name, sub: name === "slow" ? "double points" : undefined }))), keys(key("Start over", "reset"))],
      guide: "Draw a line from the edge and back to claim ground. The spinner must not touch an unfinished line. Tap ahead of you to go that far.",
    };
  },
  "street-brawler"({ r, text }) {
    const lines = text.split("\n"), rows = lines.filter(line => /^L\d\|/.test(line)).map(line => range(14).map(x => line.slice(3 + x * 3, 6 + x * 3))), over = r.phase !== "in_progress";
    const who = { b: "🥷", n: "🔪", s: "🛡", g: "🤼", r: "🏍", M: "👹", K: "🥊", B: "🦍", V: "🦊", "|": "🔧", "/": "🏏", "+": "🍗", $: "💰", x: "👻" };
    const cell = token => {
      const ch = token[1] ?? " ", mine = /^>.>$|^<.<$/.test(token), hurt = token[0] === "!" ? "danger" : token[0] === "[" ? "blue" : token[0] === "*" ? "gold" : "";
      return { t: ch === "." || ch === " " ? "" : who[ch] ?? ch, tone: mine ? "mine" : hurt, name: ch };
    };
    return {
      arcade: true,
      status: over ? (r.phase === "won" ? "Streets cleared!" : "Knocked out") + ` · ${plural(r.score, "point")}` : `Stage ${r.stage} of 3 · health ${r.hp} · combo ${r.combo} · rank ${r.rank}`,
      cells: rows.length && { columns: 14, look: "arena tight", items: rows.flat().map(cell) },
      shown: rows.length ? undefined : text,
      notes: [[...find(text, /^FOES: (.+)$/m).matchAll(/([bnsgrM]):(\d+\/\d+)/g)].map(([, ch, health]) => `${{ b: "Brawler", n: "Knife", s: "Shield", g: "Grappler", r: "Biker", M: "Boss" }[ch]} ${health}`).join(" · "),
        `Stamina ${find(text, /STM (\d+)/)} · weapon: ${find(text, /WEP (.+)$/m).toLowerCase()}`, rows.length ? lines[lines.findIndex(line => line.startsWith("FOES")) + 1] : ""].filter(Boolean),
      groups: [!over && pad(["w", "a", "s", "d"], { repeat: 170, stick: "4way", mid: key("Wait", "p") }), !over && group("Fight", [key("Jab", "j", { tone: "primary" }), key("Hook", "k"), key("Special", "u", { sub: `${r.meter} of 100` }), key("Parry", "b"), key("Roll", "r"), key("Throw", "t"), key("Pick up", "e")]),
        over && keys(again()), (r.ticks === 0 || over) && choices("Fighter", ["kira", "brutus", "vex"], name => `char ${name}`, r.fighter), (r.ticks === 0 || over) && choices("Mode", ["arcade", "duel"], name => `mode ${name}`, r.mode)].filter(Boolean),
      guide: "Red means a blow is coming: parry or roll. Throw a guarding foe (blue). Jab, jab, hook, special is the big combo.",
    };
  },
  "twinstick-arena"({ r, text }) {
    const rows = text.split("\n").filter(line => /^[#+].{18}[#+]$/.test(line)), over = r.phase !== "playing";
    const stick = (word, mid) => pad([`${word} n`, `${word} w`, `${word} s`, `${word} e`], { stick: "8way", stickRelease: true, mid: key(mid, `${word} stop`), corners: { nw: key("◤", `${word} nw`, { name: "Up left" }), ne: key("◥", `${word} ne`, { name: "Up right" }), sw: key("◣", `${word} sw`, { name: "Down left" }), se: key("◢", `${word} se`, { name: "Down right" }) } });
    return {
      arcade: true,
      status: over ? `${r.phase === "won" ? "Arena cleared!" : "Overrun"} · ${plural(r.score, "point")}` : `Wave ${r.wave} of ${r.waves} · ${plural(r.lives, "life", "lives")} · ${plural(r.score, "point")}${r.multiplier > 1 ? ` · ×${r.multiplier}` : ""}`,
      tiles: rows.length && { rows, look: { "#": wall, "+": { fill: "#8a5a2a" }, "@": { icon: "🤖", fill: "#0f6b66" }, c: { icon: "👾" }, s: { icon: "🐍" }, S: { icon: "👹" }, o: { icon: "●", color: "#ffd86b" }, H: { icon: "🧍" }, ".": { fill: "#101b2e" } } },
      notes: [`${plural(r.enemies, "foe")} here, ${r.queued} coming · rescued ${r.rescued} of ${r.rescued + r.hostages + r.lost}`],
      groups: over ? [keys(again())] : [{ ...stick("move", "Stop"), label: "Move" }, { ...stick("fire", "Hold"), label: "Fire" }],
      guide: "You keep walking and firing the way you last pointed. Clear five waves and pick up the hostages.",
    };
  },
  vaultbreak({ r, text }) {
    const lines = text.split("\n"), rows = rowsOf(text, /^\d ([#.?@CEVSsIRrgX]{11})$/), over = r.phase !== "in_progress";
    const foe = { "#": wall, "?": hidden, ".": { fill: "#1b2d49" }, "@": { icon: "🥷", fill: "#0f6b66" }, C: { icon: "🥷", fill: "#3a2a5c" }, E: { icon: "🚪" }, V: { icon: "💾", fill: "#5c4a1a" }, S: { icon: "👁", color: "#ff8d7a", fill: "#5c2430" }, s: { icon: "👁", color: "#6d86a8" }, I: { icon: "🤖", fill: "#5c2430" }, R: { icon: "🔌", fill: "#1d4a3a" }, r: { icon: "🔌" }, g: ghost, X: { icon: "✖", color: "#ff6b7d" } };
    const y0 = rows.findIndex(row => /[@C]/.test(row)), x0 = rows[y0]?.search(/[@C]/) ?? -1;
    const step = (x, y) => over || Math.abs(x - x0) + Math.abs(y - y0) !== 1 ? null : x > x0 ? "d" : x < x0 ? "a" : y > y0 ? "s" : "w";
    const done = r.phase === "cleared" || r.phase === "won";
    return {
      status: over ? (done ? "Vault cracked!" : "Caught") + ` · ${plural(r.score, "point")}` : `${r.vault_name} · ${plural(r.trace_left, "step")} before you are traced`,
      tiles: rows.length && { rows, tap: step, look: foe },
      shown: rows.length ? undefined : text,
      notes: [plain(find(text, /^Msg: (.+)$/m)), r.cloak_turns ? `Cloaked for ${plural(r.cloak_turns, "turn")}` : ""].filter(Boolean),
      groups: [!over && pad(["w", "a", "s", "d"], { repeat: 190, stick: "4way", mid: key("Hack", "hack", { tone: "primary" }) }), keys(!over && key("Scan wide", "pulse"), !over && key("Cloak", "cloak", { sub: find(text, /Cloak:\d+\((\d)\)/) + " left" }), !over && key("Wait", "wait"), key("Try again", "retry", { tone: over && !done ? "primary" : "" }), over && key("Next vault", "next", { tone: done ? "primary" : "" }), key("Ghosts", "overlay")),
        choices("Vault", ["1", "2", "3", "4"], n => `vault ${n}`, String(r.vault_index + 1))].filter(Boolean),
      guide: "Reach the core 💾 and hack it from the next square. Sensors cost three steps unless you are cloaked or hack them; relays 🔌 give steps back.",
    };
  },
  "vector-tank"({ r }) {
    const over = r.phase !== "play", foes = Object.fromEntries(["1", "2", "3"].map(n => [n, { icon: n, fill: "#c23a4c", color: "#fff" }]));
    return {
      arcade: true,
      status: over ? `${r.phase === "won" ? "Arena cleared!" : "Tank destroyed"} · ${plural(r.score, "point")}` : `${plural(r.enemies.length, "enemy tank")} · ${plural(r.score, "point")}`,
      tiles: [{ rows: r.screen, aspect: 0.6, look: { " ": { fill: "#081018" }, "|": { fill: "#74f7d5" }, "-": { fill: "#1d4a46" }, ":": { fill: "#3d7f78" }, "*": { fill: "#ffd86b" }, "+": { fill: "#74f7d5" }, ...foes } },
        { rows: r.radar, small: true, look: { ".": { fill: "#0f1a2c" }, "#": wall, "@": { icon: "●", color: "#74f7d5" }, "*": { icon: "●", color: "#ffd86b" }, ...foes } }],
      groups: over ? [keys(again("Fight again", "restart"))] : [pad(["w", "a", "s", "d"], { repeat: 200, stick: "4way", mid: key("Fire", "x", { tone: "primary", repeat: 260 }) })],
      guide: "The top view is what you see; the small map shows the arena, with you in green. ◀ and ▶ turn. Fire when an enemy is in the middle.",
    };
  },
  "ant-colony-sim"({ r, text }) {
    const rows = rowsOf(text, /^\|(.{24})\|$/), done = r.stored >= r.food_total;
    return {
      status: `${r.stored} of ${r.food_total} food stored · tick ${r.tick}`,
      tiles: { rows, look: { " ": { fill: "#101b2e" }, N: { icon: "🏠", fill: "#4a3a2a" }, "*": { icon: "🍎" }, a: { icon: "🐜" }, A: { icon: "🐜", fill: "#5c4a1a" }, ":": { fill: "#2a5c3a" }, ".": { fill: "#1d3a66" } } },
      groups: [keys(key("Skip 50 ticks", "step 50", { off: done }), key("Skip 500 ticks", "step 500", { off: done }), key("Start over", "reset", { tone: done ? "primary" : "" }))],
      guide: "Nobody is in charge. Ants with food mark a green trail, others follow it, and busy trails grow stronger. Blue marks the way home.",
    };
  },
  "atc-sequencing"({ r, text }) {
    const planes = [...text.matchAll(/^([abc]) +ARRIVES (\d+) +(.+)$/gm)], over = /reset/i.test(text), free = /Runway available/.test(text);
    return {
      status: `Tick ${r.ticks} · ${r.landed} of 3 landed · ${plural(r.score, "point")}`,
      groups: [group("Clear to land", planes.map(([, id, arrives, fuel]) => { const landed = /LANDED/.test(fuel), here = r.ticks >= Number(arrives); return key(`Plane ${id.toUpperCase()}`, id, { off: over || landed || !here || !free, tone: here && !landed ? "primary" : "", sub: landed ? "landed" : here ? fuel.toLowerCase().replace("fuel ", "fuel for ") : `arrives at tick ${arrives}` }); }), "list"),
        keys(key("Wait one tick", "tick", { off: over }), key("New shift", "reset", { tone: over ? "primary" : "" }))],
      notes: [over ? text.split("\n").find(line => /reset/i.test(line)) : free ? "The runway is free." : "The runway is busy."],
      guide: "One runway, three planes. Each landing keeps it busy for two ticks. Bring everyone down before their fuel runs out; more fuel left means more points.",
    };
  },
  "galley-rush"({ r, text }) {
    const cooks = text.split("\n").find(line => line.startsWith("Cook A:")) ?? "";
    return {
      status: r.done ? `Shift over · ${r.score} matched, ${r.burnt} burned` : `Round ${r.round} of 8 · ticket: ${r.ticket}`,
      notes: [cooks.replace(/ {2,}/g, " · "), `Matched ${r.score} · burned ${r.burnt} · baked ${r.baked}`],
      groups: [group(`Cook ${r.active_cook}: choose a dish`, ["🍲 Soup", "🥘 Stew", "🥧 Tart"].map((dish, i) => key(dish, String(i), { off: r.done })), "row"), keys(key("Next round", "next", { off: r.done }), key("New shift", "reset", { tone: r.done ? "primary" : "" }))],
      guide: "Two cooks, one oven. Each picks a dish in secret and only one dish bakes per round. Make sure somebody makes the ticket.",
    };
  },
  "copper-current"({ r, text }) {
    const north = r.polarity === "north", done = r.position >= 4;
    return {
      status: done ? (r.bonus ? "You took the bonus route!" : "You arrived") : `Step ${r.position} of 4 · ${north ? "north (+)" : "south (−)"}`,
      tiles: { rows: [..."01234"].map((_, x) => x === r.position ? "@" : x === 2 ? "Y" : x === 4 ? "F" : "=").join("").split("\n"), look: { "=": { icon: "═", fill: "#2a3a55", color: "#d98a4a" }, "@": { icon: "🚋", fill: north ? "#5c2430" : "#1d3a66" }, Y: { icon: "⑂", fill: "#2a3a55", color: "#ffd86b" }, F: { icon: "🏁", fill: "#2a3a55" } } },
      notes: [text.split("\n")[2]],
      groups: [keys(key("Switch polarity", "p", { off: done }), key("Go one step", "step", { off: done, tone: "primary" }), key("Undo", "u"), key("Start over", "r", { tone: done ? "primary" : "" }))],
      guide: "The cart runs on magnets. Switch its polarity before the fork at step 2 to be pulled onto the bonus route.",
    };
  },
  "sky-courier"({ r, text }) {
    const ports = ["Fern", "Ember", "Halo"], goods = ["Food", "Ore", "Prism"];
    const outcome = r.app_result?.outcome ?? (r.won ? "delivered" : "in_progress");
    const over = outcome !== "in_progress";
    const portName = ports[r.port] ?? `Port ${r.port ?? 0}`;
    const held = Array.isArray(r.cargo) ? r.cargo.reduce((a, b) => a + b, 0) : 0;
    const delivered = Array.isArray(r.delivered) ? r.delivered.reduce((a, b) => a + b, 0) : 0;
    const required = Array.isArray(r.required) ? r.required.reduce((a, b) => a + b, 0) : 0;
    return {
      arcade: true,
      status: over
        ? `${outcome === "delivered" ? "Voyage complete!" : "Voyage lost"} · Grade ${r.grade ?? "-"} · ${r.credits ?? 0} cr`
        : `${portName} · Voyage ${r.voyage ?? 1} · ${r.flights ?? 0} flights · ${r.credits ?? 0}/${r.goal ?? 0} cr`,
      shown: text.split("\nButtons:")[0],
      notes: [`Cargo ${held}/${r.capacity ?? 4} · Delivered ${delivered}/${required} · Hints ${r.hints ?? 0}`],
      groups: [
        !over && group("Buy cargo", goods.map((g, i) => key(g, `buy ${g.toLowerCase()}`, { sub: Array.isArray(r.prices) ? `${r.prices[i]} cr` : undefined })), "row"),
        !over && group("Sell cargo", goods.map((g, i) => key(g, `sell ${g.toLowerCase()}`, { off: Array.isArray(r.cargo) && !r.cargo[i] })), "row"),
        !over && group("Fly to", ports.map((p, i) => key(p, `fly ${p.toLowerCase()}`, { off: i === r.port })), "row"),
        !over && r.flights === 0 && group("Companion", ["First", "Second", "Third"].map((name, i) => key(name, `pet ${i}`, { on: i === r.pet })), "row"),
        keys(
          !over && key("Hint", "hint"),
          over && key("Next voyage", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Buy low at each port's export price, fly to the contract buyer, and sell to hit the credit goal before flights run out.",
    };
  },
  "drift-salvage"({ r, text }) {
    const outcome = r.app_result?.outcome ?? "in_progress";
    const over = outcome !== "in_progress";
    return {
      arcade: true,
      status: over
        ? `${outcome === "won" ? "Docked!" : "Lost in drift"} · Grade ${r.grade ?? "-"} · ${r.cargo ?? 0}/4 crates`
        : `Sector ${r.sector ?? 1} · Crates ${r.cargo ?? 0}/4 · Fuel ${r.fuel ?? 0} · Ticks ${r.ticks ?? 0}`,
      shown: text.split("\nButtons:")[0],
      groups: [
        !over && pad(["w", "a", "s", "d"], { stick: "4way", stickRelease: true, mid: key("Stop", "x", { tone: "primary" }) }),
        keys(
          !over && key("Coast", "coast"),
          !over && key("Tick", "tick"),
          !over && key("Hint", "hint"),
          outcome === "won" && key("Next sector", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Thrust with W/A/S/D to collect all 4 crates (*), then return to dock (H) and Stop (X). Watch fuel and rock paths (+).",
    };
  },
  "chomper-maze"({ r, text }) {
    const phase = r.phase ?? "in_progress";
    const over = phase === "won" || phase === "lost";
    const clear = phase === "stage_clear";
    return {
      arcade: true,
      status: over
        ? `${phase === "won" ? "You won!" : "Game over"} · ${r.score ?? 0} pts · Grade ${r.grade ?? "-"}`
        : `Stage ${r.stage ?? 1}/${r.stage_count ?? 5} · ${r.pellets_left ?? 0} pellets · ${r.lives ?? 0} lives · ${r.score ?? 0} pts`,
      shown: text.split("\nButtons:")[0],
      notes: [r.stage_name ? `${r.stage_name} · Best ${r.best_score ?? 0}${r.power ? ` · Power ${r.power}` : ""}` : `Best ${r.best_score ?? 0}`],
      groups: [
        !over && !clear && pad(["w", "a", "s", "d"], { repeat: 160, stick: "4way", mid: key("Wait", ".") }),
        keys(
          clear && key("Next stage", "next", { tone: "primary" }),
          !over && !clear && key("Hint", "hint"),
          key("Retry", "retry", { tone: over ? "primary" : "" }),
          key("Reset", "reset"),
          key("Trace", "trace"),
          key("Legend", "legend"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Eat every pellet while dodging ghosts. Power pellets (O) let you catch frightened ghosts (g) for bonus points.",
    };
  },
  "tunnel-digger"({ r, text }) {
    const phase = r.phase ?? "in_progress";
    const over = phase === "won" || phase === "lost";
    return {
      arcade: true,
      status: over
        ? `${phase === "won" ? "Cleared!" : "Game over"} · ${r.score ?? 0} pts`
        : `Level ${r.level ?? 1} · Lives ${r.lives ?? 0} · Tick ${r.tick ?? 0} · ${r.score ?? 0} pts`,
      shown: text.split("\nButtons:")[0],
      groups: [
        !over && pad(["w", "a", "s", "d"], { repeat: 160, stick: "4way", mid: key("Pump", "pump", { tone: "primary" }) }),
        keys(
          !over && key("Pump", "pump", { tone: "primary" }),
          !over && key("Wait", "."),
          !over && key("Hint", "hint"),
          !over && key("Undo", "undo"),
          !over && key("Quit", "quit"),
          over && key("Next", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Dig through soil, pump burrowers four times to pop them, or drop apples from above for big bonuses.",
    };
  },
  "bubble-keep"({ r, text }) {
    const outcome = r?.app_result?.outcome ?? r?.phase ?? "in_progress";
    const over = outcome !== "in_progress" && outcome !== "playing" && outcome !== "active" && outcome !== "paused";
    const score = r?.score ?? 0;
    const status = over ? `${outcome === "won" ? "Stage cleared" : "Game over"} · ${plural(score, "point")}` : `Score ${score}${r?.stage ? ` · Stage ${r.stage}` : ""}${r?.lives !== undefined ? ` · ${plural(r.lives, "life", "lives")}` : ""}`;
    return {
      arcade: true,
      status,
      shown: text,
      groups: [
        !over && pad(["up", "left", "down", "right"], { repeat: 140, stick: "4way", mid: key("Bubble", "fire", { tone: "primary" }) }),
        keys(
          !over && key("Tick", "tick"),
          !over && key("Pause", "pause"),
          !over && key("Hint", "hint"),
          over && key("Next", "next", { tone: "primary" }),
          key("Reset", "reset", { tone: over ? "primary" : "" }),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Move left/right, jump with up, trap foes in bubbles with fire, and pop them to clear the stage.",
    };
  },
  burrow({ r, text }) {
    const outcome = r?.app_result?.outcome ?? r?.phase ?? "in_progress";
    const over = outcome !== "in_progress" && outcome !== "playing";
    const score = r?.score ?? 0;
    const status = over ? `${outcome === "won" ? "Tunnel cleared!" : "Out of air"} · ${plural(score, "point")}` : `Burrow · ${plural(score, "point")}${r?.depth !== undefined ? ` · Depth ${r.depth}` : ""}`;
    return {
      arcade: true,
      status,
      shown: text,
      groups: [
        !over && pad(["up", "left", "down", "right"], { repeat: 150, stick: "4way", mid: key("Pump", "pump", { tone: "primary" }) }),
        keys(
          !over && key("Dig", "dig"),
          !over && key("Wait", "wait"),
          !over && key("Hint", "hint"),
          key("Deep", "deep"),
          over && key("Next", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Tunnel underground, dig past rock, and pump foes to clear the cavern before your air runs out.",
    };
  },
  "cloud-cobbler"({ r, text }) {
    const lines = text.split("\n");
    const buttonsLine = lines.find(line => /^Buttons:\s*/i.test(line)) ?? "";
    const live = new Set(buttonsLine.replace(/^Buttons:\s*/i, "").trim().split(/\s+/).filter(Boolean).map(tok => tok.toLowerCase()));
    const can = tok => live.size === 0 || live.has(tok);
    const score = r?.score ?? 0;
    const status = r?.stage !== undefined ? `Sky ${r.stage} · ${plural(score, "point")}` : `Cloud Cobbler · ${plural(score, "point")}`;
    return {
      arcade: true,
      status,
      shown: lines.filter(line => !/^Buttons:\s*/i.test(line)).join("\n"),
      groups: [
        group("Move", [
          can("stitch") && key("Stitch", "stitch", { tone: "primary" }),
          can("east") && key("East ▶", "east", { tone: "primary" }),
          can("shift") && key("Shift", "shift"),
          can("wait") && key("Wait", "wait"),
        ], "row"),
        keys(
          can("hint") && key("Hint", "hint"),
          can("undo") && key("Undo", "undo"),
          can("next") && key("Next sky", "next", { tone: "primary" }),
          can("forfeit") && key("Forfeit", "forfeit"),
          can("reset") && key("Reset", "reset"),
        ),
      ].filter(Boolean),
      guide: "Stitch bridges across gaps and cross east to the perch before nightfall.",
    };
  },
  orbit({ r, text }) {
    const lines = text.split("\n");
    const buttonsLine = lines.find(line => /^Buttons:\s*/i.test(line)) ?? "";
    const lower = buttonsLine.toLowerCase();
    const hasRow = buttonsLine.length > 0;
    const can = tok => !hasRow || lower.includes(`[${tok}]`);
    const score = r?.score ?? 0;
    const status = r?.wave !== undefined ? `Wave ${r.wave} · ${plural(score, "point")}` : `Orbit · ${plural(score, "point")}`;
    return {
      arcade: true,
      status,
      shown: lines.filter(line => !/^Buttons:\s*/i.test(line)).join("\n"),
      groups: [
        (can("left") || can("right") || can("fire")) && group("Ship", [
          can("left") && key("◀ Left", "left", { tone: "arrow", repeat: 140 }),
          can("fire") && key("Fire", "fire", { tone: "primary", repeat: 180 }),
          can("right") && key("Right ▶", "right", { tone: "arrow", repeat: 140 }),
        ], "row"),
        (can("left fire") || can("right fire")) && group("Strafe fire", [
          can("left fire") && key("◀ + Fire", "left fire"),
          can("right fire") && key("Fire + ▶", "right fire"),
        ], "row"),
        keys(
          can("step") && key("Step", "step"),
          can("hint") && key("Hint", "hint"),
          can("next") && key("Next wave", "next", { tone: "primary" }),
          can("reset") && key("Reset", "reset"),
          can("help") && key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Steer left or right around the orbit and fire to clear incoming waves.",
    };
  },
  chip8({ r, text }) {
    const running = Boolean(r?.running);
    const hexPad = ["1", "2", "3", "C", "4", "5", "6", "D", "7", "8", "9", "E", "A", "0", "B", "F"];
    return {
      arcade: true,
      status: `CHIP-8 VM · ${running ? "Running" : "Paused"}${r?.tickrate ? ` · ${r.tickrate} Hz` : ""}`,
      shown: text,
      groups: [
        group("Keypad", hexPad.map(hex => key(hex, `key ${hex.toLowerCase()}`, { name: `Key ${hex}` })), "digits"),
        keys(
          running ? key("Pause", "pause", { tone: "primary" }) : key("Run", "run", { tone: "primary" }),
          key("Step", "step"),
          key("Frame", "runframe"),
          key("Tick", "tick"),
          key("Reset", "reset"),
        ),
      ],
      guide: "Use the 16-key hex keypad or run/step/tick the CHIP-8 VM.",
    };
  },
  "echo-bats"({ r, text }) {
    const lines = text.split("\n");
    const playing = r?.app_result?.outcome === "in_progress" || r?.phase === "in_progress";
    const rows = lines.filter(line => /^\|.*\|$/.test(line)).map(line => line.slice(1, -1));
    const depth = r?.depth ?? 0;
    const pulses = r?.pulses ?? 0;
    const moths = r?.moths ?? 0;
    const score = r?.score ?? 0;
    return {
      arcade: true,
      status: `Depth ${depth} / 24 · ${pulses} pulse${pulses === 1 ? "" : "s"} · ${moths} moth${moths === 1 ? "" : "s"} · ${score} pts`,
      tiles: rows.length ? { rows, look: {
        "#": wall,
        ":": { fill: "#284060", color: "#9eb8d6" },
        "*": { icon: "✦", color: "#ffe066" },
      } } : undefined,
      shown: rows.length ? undefined : text.split("\nButtons:")[0],
      groups: [
        playing && group("Steer", [key("Left", "a"), key("Hold", "s"), key("Right", "d")], "row"),
        keys(
          playing && key("Pulse", "x", { tone: "primary" }),
          playing && key("Tick", "tick"),
          !playing && key("Next cave", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Fire a short sonar pulse (X) to reveal cave walls and moths, then steer (A/S/D) by fading echoes.",
    };
  },
  "gravity-flip"({ r, text }) {
    const outcome = r?.app_result?.outcome ?? r?.phase ?? "in_progress";
    const over = outcome !== "in_progress";
    return {
      arcade: true,
      status: over
        ? `${outcome === "won" ? "Course cleared!" : "Crashed"} · Room ${r?.room ?? 1} · ${r?.score ?? 0} pts`
        : `Room ${r?.room ?? 1} · Gravity ${r?.gravity ?? "down"} · ${r?.score ?? 0} pts`,
      shown: text.split("\nButtons:")[0],
      groups: [
        !over && pad(["flip", "left", "wait", "right"], { stick: "2way-x", repeat: 140, mid: key("Flip", "flip", { tone: "primary" }) }),
        keys(
          !over && key("Flip", "flip", { tone: "primary" }),
          !over && key("Wait", "wait"),
          key("Rooms", "rooms"),
          key("Trace", "trace"),
          key("Reset", "reset", { tone: over ? "primary" : "" }),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Run left/right and flip gravity to cross spikes and reach the room exit.",
    };
  },
  "hex-pulse"({ r, text }) {
    const outcome = r?.app_result?.outcome ?? r?.phase ?? "in_progress";
    const over = outcome !== "in_progress";
    return {
      arcade: true,
      status: over
        ? `${outcome === "won" ? "Cleared!" : "Overloaded"} · ${r?.score ?? 0} pts`
        : `Wave ${r?.wave ?? 1} · Beat ${r?.beat ?? 0} · ${r?.score ?? 0} pts`,
      shown: text.split("\nButtons:")[0],
      groups: [
        !over && pad(["flip", "left", "hold", "right"], { stick: "4way", repeat: 140, mid: key("Pulse", "pulse", { tone: "primary" }) }),
        keys(
          !over && key("Pulse", "pulse", { tone: "primary" }),
          !over && key("Flip", "flip"),
          !over && key("Hold", "hold"),
          key("Ghost", "ghost"),
          key("Reset", "reset", { tone: over ? "primary" : "" }),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Rotate around the hex ring, hold or flip lanes, and fire a Pulse on beat.",
    };
  },
  "mirror-vault"({ r, text }) {
    const outcome = r?.app_result?.outcome ?? r?.phase ?? "in_progress";
    const over = outcome !== "in_progress";
    return {
      arcade: true,
      status: over
        ? `${outcome === "won" ? "Vault unlocked!" : "Beam blocked"} · ${r?.score ?? 0} pts`
        : `Vault ${r?.stage ?? r?.level ?? 1} · Mirrors ${r?.mirrors ?? 0} · ${r?.score ?? 0} pts`,
      shown: text.split("\nButtons:")[0],
      groups: [
        !over && pad(["up", "left", "down", "right"], { stick: "4way", repeat: 150, mid: key("Fire", "fire", { tone: "primary" }) }),
        keys(
          !over && key("Mirror /", "slash"),
          !over && key("Mirror \\", "backslash"),
          !over && key("Rotate", "rotate"),
          !over && key("Fire beam", "fire", { tone: "primary" }),
          over && outcome === "won" && key("Next", "next", { tone: "primary" }),
          key("Legend", "legend"),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Move the cursor, place / or \\ mirrors (or Rotate), then Fire the beam to hit every target.",
    };
  },
  "signal-circuit"({ r, text }) {
    const outcome = r?.app_result?.outcome ?? r?.phase ?? "in_progress";
    const over = outcome !== "in_progress";
    return {
      arcade: true,
      status: over
        ? `${outcome === "won" ? "Circuit verified!" : "Mismatch"} · ${r?.score ?? 0} pts`
        : `Puzzle ${r?.puzzle ?? r?.stage ?? 1} · Gates ${r?.gates ?? 0}`,
      shown: text.split("\nButtons:")[0],
      groups: [
        !over && pad(["up", "left", "down", "right"], { stick: "4way", repeat: 150, mid: key("Run", "run", { tone: "primary" }) }),
        !over && group("Gates", [
          key("Wire", "wire"), key("NOT", "not"), key("AND", "and"), key("OR", "or"), key("XOR", "xor"),
          key("Split", "split"), key("Cross", "cross"), key("NAND", "nand"), key("Delay", "delay"),
        ], "row"),
        keys(
          !over && key("Rotate", "rot"),
          !over && key("Delete", "del"),
          !over && key("Run", "run", { tone: "primary" }),
          key("Truth", "truth"),
          over && key("Next", "next", { tone: "primary" }),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Move the cursor to place wires and logic gates, rotate or delete parts, then Run to test the truth table.",
    };
  },
  "well-plunge"({ r, text }) {
    const outcome = r?.app_result?.outcome ?? r?.phase ?? "in_progress";
    const over = outcome !== "in_progress";
    const inShop = r?.phase === "shop";
    return {
      arcade: true,
      status: over
        ? `${outcome === "won" ? "Bottom reached!" : "Fell in the well"} · Depth ${r?.depth ?? 0} · ${r?.score ?? 0} pts`
        : `Depth ${r?.depth ?? 0} · HP ${r?.hp ?? 0} · Ammo ${r?.ammo ?? 0} · Gems ${r?.gems ?? 0}`,
      shown: text.split("\nButtons:")[0],
      groups: [
        !over && !inShop && pad(["jump", "left", "fall", "right"], { stick: "2way-x", repeat: 130, mid: key("Shoot", "shoot", { tone: "primary" }) }),
        inShop && group("Shop", [
          key("HP", "buy hp"), key("Ammo", "buy ammo"), key("Shotgun", "buy shotgun"),
          key("Laser", "buy laser"), key("Magnet", "buy magnet"), key("Leave", "leave", { tone: "primary" }),
        ], "row"),
        keys(
          !over && !inShop && key("Shoot", "shoot", { tone: "primary" }),
          !over && !inShop && key("Jump", "jump"),
          !over && !inShop && key("Fall", "fall"),
          over && key("Next", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Descend the well with Left/Right, Jump or Fall, and Shoot downward to clear foes and slow your drop.",
    };
  },
};
