// Card, tile and word games, and the text adventures and trading towns.
import { find, group, key, keys, message, nextSeed, plain, plural, stepper, title } from "./parts.mjs";

const list = text => text.trim().split(/\s+/).filter(Boolean);
const toggle = (picked, item) => picked.includes(item) ? picked.filter(other => other !== item) : [...picked, item];
const card = (code, act, more = {}) => ({ card: code, t: code, do: act, name: code, ...more });
const named = (names, act, more = () => ({})) => names.map(name => key(title(name), act(name), more(name)));
const strip = text => text.split("\n").filter(line => !/^\s*(Cmd|CMD|View|Keys|Commands?):?\b/.test(line)).join("\n");

const suitOrder = "SHCD", rankOrder = "23456789TJQKA";
const sorted = cards => cards.toSorted((a, b) => {
  const rank = code => rankOrder.indexOf(code.replace("10", "T")[0]);
  return suitOrder.indexOf(a.at(-1)) - suitOrder.indexOf(b.at(-1)) || rank(b) - rank(a);
});

const keyboard = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

export const tables = {
  eights({ r, text, state }) {
    const viewer = Number(r.viewer), mine = list(find(text, new RegExp(`^seat ${viewer} .* hand (.+)$`, "m")));
    const legal = list(find(text, /your turn: play ([^|]*)/)), over = r.phase !== "play", wild = mine.includes(state.wild) ? state.wild : null;
    return {
      status: over ? "Hand over" : r.turn === viewer ? `Player ${viewer}, your turn` : `Player ${r.turn}'s turn`,
      groups: [group(`Top card · suit ${{ S: "spades", H: "hearts", D: "diamonds", C: "clubs" }[r.suit]}`, [card(r.top, undefined, { tone: "still" })], "cards"),
        mine.length > 0 && group(`Your hand · ${plural(mine.length, "card")}`, sorted(mine).map(code => card(code, code[0] === "8" && legal.includes(code) ? { wild: code } : `play ${code}`, { off: !legal.includes(code), on: code === wild || undefined })), "cards"),
        wild && group("Name the next suit", ["S", "H", "D", "C"].map(suit => key({ S: "♠", H: "♥", D: "♦", C: "♣" }[suit], `play ${wild} ${suit}`, { then: { wild: null }, name: { S: "Spades", H: "Hearts", D: "Diamonds", C: "Clubs" }[suit], tone: suit === "H" || suit === "D" ? "red" : "" }))),
        keys(/\| draw/.test(text) && key("Draw a card", "draw"), /\| pass/.test(text) && key("Pass", "pass"), over && key("Deal the next hand", "next", { tone: "primary" }),
          !over && r.turn !== viewer && key(`Pass the phone to player ${r.turn}`, `as ${r.turn}`, { tone: "primary" })),
        group("New match", [2, 3, 4].map(seats => key(`${seats} players`, `new ${seats}`)))].filter(Boolean),
      notes: [r.cards.map((n, i) => `Player ${i + 1}: ${plural(n, "card")}, ${r.scores[i]} points`).join(" · "), `${plural(r.stock, "card")} in the stock`],
      guide: "Match the top card's suit or rank. An eight goes on anything and names the next suit. The first empty hand wins the round.",
    };
  },
  canasta({ r, text, state }) {
    const points = code => code === "JK" ? 50 : /^[2A]/.test(code) ? 20 : /^([89TJQK]|10)/.test(code) ? 10 : 5;
    const hand = list(find(text, /^Hand p\d: (.*)$/m)), picked = (state.hand === hand.join() ? state.picked : null) ?? [], cards = picked.map(i => hand[i]).filter(Boolean);
    const wild = code => code === "JK" || code[0] === "2", drawing = r.phase === "draw", over = ["over", "done"].includes(r.phase);
    const sets = {};
    for (const code of cards.filter(code => !wild(code))) (sets[code.slice(0, -1)] ??= []).push(code);
    const melds = Object.values(sets);
    for (const code of cards.filter(wild)) (melds.find(set => set.length < 3) ?? melds[0])?.push(code);
    const choose = i => ({ hand: hand.join(), picked: toggle(picked, i) }), side = Number(r.turn.slice(1)) % 2 ? 0 : 1, laid = r.melds[side], line = text.split("\n")[side + 1] ?? "";
    // A group needs three cards, or a meld of its rank already on the table.
    const have = new Set(laid.map(meld => String(meld.rank ?? meld).replace("10", "T")[0])), fits = melds.length > 0 && melds.every(set => set.length > 2 || have.has(set[0].replace("10", "T")[0]));
    const top = r.pile_top?.replace("10", "T")[0], alike = cards.filter(code => !wild(code) && code.replace("10", "T")[0] === top).length, locked = r.frozen || !laid.length;
    const takes = drawing && !!top && !wild(r.pile_top) && (cards.length ? cards.every(code => wild(code) || code.replace("10", "T")[0] === top) && cards.length > 1 && alike > (locked ? 1 : 0) : !locked && have.has(top));
    const worth = cards.reduce((sum, code) => sum + points(code), 0), need = laid.length ? 0 : Number(find(line, /need (\d+)/, "0"));
    return {
      status: r.winner ? `Team ${r.winner} wins the game!` : `Player ${r.turn.slice(1)}: ${drawing ? "draw" : "meld or discard"}`,
      groups: [group(`Discard pile · ${plural(r.pile_size, "card")}${r.frozen ? " · frozen" : ""}`, [r.pile_top && card(r.pile_top, undefined, { tone: "still" })], "cards"),
        hand.length > 0 && group("Hand: tap cards to choose them", hand.map((code, i) => card(code, choose(i), { on: picked.includes(i) })), "cards"),
        keys(key("Draw", "draw", { off: !drawing, tone: drawing ? "primary" : "" }), key("Take the pile", ["pickup", ...cards].join(" "), { off: !takes || need > 0 && worth + points(r.pile_top) < need, sub: drawing && !cards.length && locked ? "choose two that match" : undefined }),
          key("Meld", `meld ${melds.map(set => set.join(" ")).join(" / ")}`, { off: drawing || !fits || worth < need, sub: need && cards.length > 1 ? `${worth} of ${need} points` : undefined }), key("Discard", cards.length ? `discard ${cards[0]}` : undefined, { off: drawing || cards.length !== 1, tone: !drawing && cards.length === 1 ? "primary" : "" })),
        keys(over && key("Next hand", "next", { tone: "primary" }), key("New game", "new"))].filter(Boolean),
      notes: [text.split("\n").at(-2), ...text.split("\n").slice(1, 3)],
      guide: "Melds are three or more of a rank; twos and jokers are wild. Teams need a seven-card canasta to go out. The first melds must reach the count shown.",
    };
  },
  "riichi-mahjong"({ r, text, state }) {
    if (r.mode === "shanghai") {
      const free = [...text.matchAll(/(\[)?(\d\d):(\w\w)(\])?/g)].map(([, open, id, tile]) => ({ id, tile, free: !!open })), at = free.find(tile => tile.id === state.at && tile.free);
      return {
        status: r.shanghai_remaining ? `${plural(r.shanghai_remaining, "tile")} left` : "All cleared!",
        groups: [group("Tap two matching free tiles", free.map(({ id, tile, free: open }) => ({ ...face(tile), do: at && at.id !== id && open ? `pair ${Number(at.id)} ${Number(id)}` : { at: id === at?.id ? null : id }, then: { at: null }, off: !open, on: id === at?.id || undefined })), "tiles"),
          keys(key("Hint", "hint"), key("Undo", "undo"), key("Play riichi instead", "mode riichi"))],
        notes: [message(text)],
        guide: "Remove the tiles two at a time. A tile is free when nothing lies on it and one side is open.",
      };
    }
    const stage = find(text, /^Stage: (.+)$/m), hand = [...text.slice(text.indexOf("Hand:")).split("\n>")[0].matchAll(/\d+:(\w\w)/g)].map(([, tile]) => tile), offer = find(stage, /OFFER (\w\w)/);
    const may = word => stage.includes(word), discarding = may("discard"), over = !may("YOUR TURN") && !offer;
    return {
      status: over ? "Round over" : offer ? `${find(stage, /\((\w+)\)/)} discarded ${face(offer).name}` : discarding ? "Choose a tile to discard" : "Your turn: draw",
      groups: [offer && group("Offered", [{ ...face(offer), tone: face(offer).tone + " still" }], "tiles"),
        group("Your hand", hand.map(tile => ({ ...face(tile), do: `discard ${tile}`, off: !discarding })), "tiles"),
        keys(key("Draw", "draw", { off: !may("draw"), tone: may("draw") ? "primary" : "" }), ...["pon", "chi", "ron", "pass"].map(word => key(title(word), word, { off: !offer || !may(word) })), key("Riichi", "riichi", { off: !discarding }), key("Tsumo", "tsumo", { off: !discarding })),
        keys(over && key("Next round", "next", { tone: "primary" }), key("Tile solitaire", "mode shanghai"), key("New game", "reset"))].filter(Boolean),
      notes: [message(text), find(text, /^(Pts: .+?)(?: \[|$)/m).replace("Pts:", "Points:"), find(text, /Melds: (.+?) *\|/).replace(/^/, "Your melds: ")],
      guide: "Make four sets of three and a pair. Sets are runs in one suit or three alike. Call riichi when one tile short, and win by drawing it (tsumo) or taking a discard (ron).",
    };
  },
  "deck-delver"({ r, text, state }) {
    const lines = text.split("\n"), part = find(text, /=== ([A-Z]+)/), at = name => lines.findIndex(line => line.startsWith(name));
    const numbered = (from, to) => lines.slice(from + 1, to < 0 ? undefined : to).map(line => /^ {2}\[(\d+)\] (.+)$/.exec(line)).filter(Boolean).map(([, n, what]) => ({ n, what }));
    const cost = what => { const [, energy, name, effect] = /^\((\d+)E\) (.+?) - (.+)$/.exec(what) ?? []; return { energy, name: name ?? what, effect }; };
    const deck = (from, act, extra) => numbered(from, -1).map(({ n, what }) => { const one = cost(what); return key(one.name, act(n), { sub: one.effect, ...extra?.(one) }); });
    const status = `Floor ${r.floor} of 8 · health ${r.hp}/${r.max_hp} · ${r.gold} gold`, said = lines[1];
    if (part === "REWARD") return { status, notes: [said], groups: [group("Take a card", deck(at("==="), n => `pick ${n}`), "list"), keys(key("Skip", "skip"))] };
    if (part === "EVENT") return { status, notes: [find(text, /=== EVENT: (.+?) ===/)], groups: [keys(key("Take the risk", "event 1"), key("Take the safe gift", "event 2"), key("Leave", "leave"))] };
    if (part === "CAMPFIRE") return { status, notes: [said], groups: [keys(key("Rest", "rest", { sub: "+30% health", tone: "primary" }), key("Leave", "leave")), group("Or improve a card", deck(at("Deck:"), n => `smith ${n}`), "list")] };
    if (part === "MERCHANT") {
      const price = what => Number(find(what, /\[(\d+)G\]/, "0")), offer = (from, to, word) => numbered(from, to).map(({ n, what }) => key(what.replace(/ (?:- |\[\d+G\]).*/, "").replace(/ \(\dE\)/, "").replace(/:.*/, ""), `buy ${word} ${n}`, { sub: `${find(what, /(?:- |: )(.+?) \[/)} · ${price(what)} gold`, off: price(what) > r.gold }));
      return { status, notes: [said], groups: [group("Cards", offer(at("Cards:"), at("Relics:"), "card"), "list"), group("Relics", offer(at("Relics:"), at("Card Removal"), "relic"), "list"),
        stepper("Remove card number", state.drop ?? 1, { min: 1, max: r.deck_size, set: v => ({ drop: v }) }), keys(key("Remove it", `remove ${state.drop ?? 1}`, { off: r.gold < 50, sub: "50 gold" }), key("Show the deck", "deck"), key("Leave", "leave", { tone: "primary" }))] };
    }
    if (part === "SPIRE" && /Choose path/.test(said)) return { status, notes: [said.replace(/:.*/, ".")], shown: lines.slice(3, -1).join("\n"), groups: [keys(key("Take path 1", "go 1", { tone: "primary" }), key("Take path 2", "go 2", { tone: "primary" }))] };
    if (part) return { status, shown: lines.slice(2, -1).join("\n"), groups: [keys(key("Back", "status", { tone: "primary" }))] };
    const foes = numbered(at("Enemies:"), at("Turn ")), hand = at("Hand:") < 0 ? [] : numbered(at("Hand:"), -1), over = at("Hand:") < 0, energy = Number(find(text, /Energy (\d+)/, "0"));
    if (over) return { status, shown: lines.slice(1).join("\n"), groups: [keys(key("Climb again", "next", { tone: "primary" }), key("New spire", "reset"))] };
    const target = foes.some(foe => foe.n === state.foe) ? state.foe : foes[0]?.n;
    return {
      status, notes: [said, `Energy ${find(text, /Energy (\d+\/\d+)/)} · block ${find(text, /BLK (\d+)/)} · combo ${find(text, /Combo (\d+)/)}`],
      groups: [group("Aim at", foes.map(({ n, what }) => key(what.replace(/ {2}.*/, ""), { foe: n }, { on: n === target, sub: `${find(what, /HP (\d+\/\d+)/)} health · ${find(what, /Intent: (.+)$/).replace("ATK", "will hit for")}` })), "list"),
        group("Your hand", hand.map(({ n, what }) => { const one = cost(what); return key(one.name, target ? `play ${n} ${target}` : `play ${n}`, { sub: `${one.effect} · ${one.energy} energy`, off: Number(one.energy) > energy }); }), "list"),
        keys(key("End turn", "end", { tone: "primary" }), key("Deck", "deck"), key("Relics", "relics"), key("Map", "map"))],
      guide: "Cards cost energy, which returns each turn. Block soaks up the damage your foes announce.",
    };
  },
  "anagram-arena"({ r, state }) {
    const rack = [...r.rack], used = (state.rack === r.rack ? state.word : null) ?? [], word = used.map(i => rack[i]).join(""), clear = { word: [] };
    return {
      status: r.over ? `${r.won ? "You won" : "Round over"} · ${plural(r.score, "point")}` : `${r.score} of ${r.target} points · ${plural(r.turns_left, "turn")} left`,
      phrase: [word ? [...word].map(t => ({ t, tone: "gold" })) : [{ t: "·" }]],
      groups: [group(undefined, rack.map((t, i) => key(t, { rack: r.rack, word: [...used, i] }, { off: r.over || used.includes(i) })), "letters"),
        keys(key("Play word", word.toLowerCase(), { off: word.length < 3 || r.over, tone: "primary", then: clear }), key("Back", { word: used.slice(0, -1) }, { off: !word }), key("Shuffle", "shuffle", { off: r.over, then: clear }), !r.over && key("Give up", "giveup"), key("New rack", "reset", { tone: r.over ? "primary" : "" }))],
      notes: [r.found.length ? `Found: ${r.found.join(", ")}` : "", r.misses.length && !r.over ? `Not words: ${r.misses.slice(-6).join(", ")}` : "", r.over && r.missed_words.length ? `Missed: ${r.missed_words.slice(0, 30).join(", ")}` : ""].filter(Boolean),
      guide: `Make words from the letters. Longer words score more; reach ${r.target} points before the turns run out.`,
    };
  },
  "daily-lexicon"({ r, text, state }) {
    const rows = [...text.matchAll(/^ +\d\. +([A-Z-]{5}) +\[([.GY ]{5})\]/gm)].map(([, word, marks]) => [...word].map((ch, i) => ({ t: ch === "-" ? "" : ch, tone: { G: "right", Y: "near", ".": "miss" }[marks[i]] })));
    if (!rows.length) return { status: `Daily Lexicon · day ${r.day}`, shown: strip(text), groups: [keys(key("Back to the board", "stats", { tone: "primary" }))] };
    const word = state.round === r.round + r.mode + r.attempts ? state.word ?? "" : "", stamp = r.round + r.mode + r.attempts, over = r.status !== "playing", known = {};
    for (const row of rows) for (const { t, tone } of row) if (t && known[t] !== "right" && !(known[t] === "near" && tone === "miss")) known[t] = tone;
    const open = rows.findIndex(row => row.every(({ t }) => !t));
    if (!over && open >= 0) rows[open] = [...word.toUpperCase().padEnd(5)].map(t => ({ t: t.trim(), tone: "typing" }));
    const feedback = (t, tone) => {
      const status = { right: "correct", near: "present elsewhere", miss: "absent" }[tone];
      return status ? { tone: `lexicon ${tone}`, name: `${t}, ${status}` } : { tone };
    };
    const letter = ch => key(ch.toUpperCase(), { round: stamp, word: (word + ch).slice(0, 5) }, {
      ...feedback(ch.toUpperCase(), known[ch.toUpperCase()]), off: over || word.length > 4,
    });
    return {
      status: over ? r.won ? `Solved in ${r.attempts}!` : `The word was ${(r.answer ?? "").toUpperCase()}` : `Day ${r.day} · guess ${r.attempts + 1} of ${rows.length}`,
      cells: { columns: 5, look: "letters", items: rows.flat().map(({ t, tone }) => ({ t, ...feedback(t, tone) })) },
      groups: [...keyboard.map((row, i) => group(undefined, [i === 2 && key("Enter", word, { off: word.length !== 5 || over, tone: "primary wide-key", then: { word: "" } }), ...[...row].map(letter),
        i === 2 && key("⌫", { round: stamp, word: word.slice(0, -1) }, { off: !word, tone: "wide-key", name: "Delete" })], "keys")),
        keys(key("Clue", "clue", { off: r.clue_revealed || over }), key("Hard mode", "hard", { on: r.hard_mode }), key("Next day", `day ${r.day % 365 + 1}`, { tone: over ? "primary" : "" }), key("Sprint", "sprint"), key("My results", "stats"))],
      notes: [message(text), r.clue_revealed ? find(text, /^(Clue: .+)$/m) : ""].filter(Boolean),
      guide: "Guess the five-letter word. Double underline means correct, dotted means present elsewhere, and a strike means absent.",
    };
  },
  "lexicon-ledger"({ r, text, state }) {
    const glyphs = [...text.matchAll(/^ {2}\[(.{2})\] (\d):(\w+) (\S+) -> (.+)$/gm)].map(([, mark, n, id, sign, word]) => ({ mark: mark.trim(), n, id, sign, word: /^_+$/.test(word.trim()) ? "" : word.trim() }));
    const words = list(find(text, /^Words: (.+)$/m).replaceAll(",", " ")), chapters = group("Chapter", ["1", "2", "3"].map(n => key(n, `chapter ${n}`, { on: String(r.active_chapter) === n })));
    if (!glyphs.length) return { status: `Chapter ${r.active_chapter} of 3`, shown: strip(text), groups: [keys(key("Back to the glyphs", "look", { tone: "primary" }))] };
    const solved = glyph => /OK|\*|✓|=/.test(glyph.mark), at = glyphs.find(glyph => glyph.n === state.at && !solved(glyph)) ?? glyphs.find(glyph => !solved(glyph) && !glyph.word), done = glyphs.every(solved);
    const clues = find(text, /--- CLUES[^\n]*\n([\s\S]*?)\n-{10}/).split("\n").reduce((out, line) => { if (/^ {2}\S/.test(line)) out.push(line.trim()); else if (out.length) out[out.length - 1] += " " + line.trim(); return out; }, []);
    const sign = text => glyphs.reduce((out, glyph) => out.replaceAll(`[${glyph.n}:${glyph.id}]`, `〔${glyph.sign}〕`), text);
    return {
      status: `Chapter ${r.active_chapter} of 3 · ${r.confirmed_glyphs} of ${r.total_glyphs} glyphs read · ${plural(r.score, "point")}`,
      groups: [group("Glyphs", glyphs.map(glyph => key(glyph.sign, { at: glyph.n }, { sub: glyph.word || "?", on: glyph === at, off: solved(glyph), tone: solved(glyph) ? "right" : "", name: `Glyph ${glyph.id}${glyph.word ? `, ${glyph.word}` : ""}` })), "glyphs"),
        at && group(`What does ${at.sign} mean?`, words.map(word => key(word, `guess ${at.n} ${word}`, { on: at.word === word || undefined, then: { at: null } }))),
        keys(key("Check my guesses", "wave", { tone: "primary", off: done }), key("Clear it", at ? `clear ${at.n}` : undefined, { off: !at?.word }), key("Undo", "undo"), key("Hint", "hint", { off: done }), key("All clues", "clues")), chapters].filter(Boolean),
      notes: [message(text), ...clues.map(clue => sign(clue.replace(/^inscr /, "Inscription ").replace(/^witness /, "Witness ")))],
      guide: "Work out which word each glyph stands for. Guesses are only checked together, so nothing gives a single glyph away.",
    };
  },
  cryptogram({ r, state }) {
    const at = r.ciphertext.includes(state.at || " .") && !r.won ? state.at : null, plain = Object.fromEntries(r.mapping.map(({ cipher, plain: letter }) => [cipher, letter])), used = new Set(Object.values(plain).filter(Boolean));
    return {
      status: r.won ? "Solved!" : `${r.mapped_letters} of ${r.total_letters} letters`,
      phrase: r.ciphertext.split(" ").map(word => [...word].map(ch => /[A-Z]/.test(ch) ? { t: plain[ch] || "_", sub: ch, do: { at: ch }, on: ch === at, off: r.won, tone: r.conflicts.includes(ch) ? "bad" : "", name: `Code letter ${ch}${plain[ch] ? `, read as ${plain[ch]}` : ""}` } : { t: ch })),
      groups: [...keyboard.map(row => group(undefined, [...row.toUpperCase()].map(ch => key(ch, at ? `${at}=${ch}` : undefined, { off: !at || ch === at || plain[at] === ch, tone: used.has(ch) ? "miss" : "" })), "keys")),
        keys(key("Clear letter", at ? `${at}=.` : undefined, { off: !at || !plain[at] }), key("Hint", "hint", { off: r.won }), key("Start over", "reset"), key("New puzzle", "new", { tone: r.won ? "primary" : "" }))],
      notes: [r.author ? `— ${r.author}` : ""].filter(Boolean),
      guide: "Every letter stands for another one. Tap a letter in the message, then the letter you think it is.",
    };
  },
  "bulls-and-cows"({ r, text, state }) {
    const stamp = `${r.rounds_played}/${r.guesses}`, code = state.stamp === stamp ? state.code ?? "" : "", past = [...text.matchAll(/^ {2}(\d\d) {2}(\w+) +(\d+) +(\d+)/gm)], digits = find(text, /Send \d+ (.+?) to guess/), top = /1-?6|1\.\.6/.test(digits) ? 6 : 9;
    const over = /next/i.test(find(text, /^((?:Solved|Cracked|Out of|Round over|You win|The code).*)$/m));
    return {
      status: `${plural(r.guesses, "guess", "guesses")} of ${find(text, /Guesses \d+\/(\d+)/)} · ${plural(r.total_score, "point")}`,
      phrase: [[...code.padEnd(r.code_len, "·")].map(t => ({ t, tone: t === "·" ? "" : "gold" }))],
      groups: [group(undefined, Array.from({ length: 10 }, (_, n) => String((n + 1) % 10)).map(d => key(d, { stamp, code: code + d }, { off: code.length >= r.code_len || !r.allow_repeats && code.includes(d) })), "digits"),
        keys(key("Guess", code, { off: code.length !== r.code_len, tone: "primary", then: { code: "" } }), key("Delete", { stamp, code: code.slice(0, -1) }, { off: !code }), key("Hint", "hint", { off: r.hints_used >= r.hints_max }), key("Next code", "next", { tone: over ? "primary" : "" })),
        group("Code", ["classic", "hard", "master"].map(name => key(title(name), `mode ${name}`, { on: r.mode === name }))), keys(key("Digits may repeat", r.allow_repeats ? "repeats off" : "repeats on", { on: r.allow_repeats }), key("Today's code", "daily"), key("Start over", "reset", { off: !r.guesses && !r.hints_used }))],
      notes: [...past.map(([, , guess, bulls, cows]) => `${guess}: ${plural(Number(bulls), "bull")}, ${plural(Number(cows), "cow")}`), find(text, /^((?:Solved|Cracked|Out of|Round over|You win|The code|Not|Need|Hint).*)$/m)].filter(Boolean),
      guide: "A bull is a right digit in the right place. A cow is a right digit in the wrong place.",
      top,
    };
  },
  "archivists-conspiracy"({ r, text, state }) {
    const casts = { folio: ["Mara Orin Rhea", "Dock Loft Gallery", "Key Note Ribbon"], bell: ["Edda Faris Lio Uma", "Dawn Midday Dusk Midnight", "Compass Quill Clapper Ledger"], seal: ["Ivo Nera Sol Tavi", "Vault Roof Archive Cellar", "Lens Stamp Map Chalk"] };
    const [people, places, things] = casts[r.active_case].map(list), book = Object.fromEntries([...text.matchAll(/^ {2}(\w+) +-> (\S+) +\| (\S+)/gm)].map(([, who, where, what]) => [who, [where, what].map(word => word === "--" ? "" : word)]));
    const who = people.includes(state.who) ? state.who : people[0], [where, what] = state.who === who ? [state.where ?? book[who]?.[0], state.what ?? book[who]?.[1]] : book[who] ?? [], number = ["folio", "bell", "seal"].indexOf(r.active_case) + 1;
    const place = where && places.find(name => name === where), thing = what && things.find(name => name.toLowerCase() === what.toLowerCase() || what.toLowerCase().endsWith(name.toLowerCase()) || what.toLowerCase().startsWith(name.toLowerCase()) );
    const clues = [...find(text, /^Clues: (.+)$/m).matchAll(/\[(.)\](\S+)/g)], solved = /solved/i.test(find(text, /^Case \d: .+ \[(\w+)\]/m));
    return {
      status: `Case ${number}: ${find(text, /^Case \d: (.+?) \[/m)}${solved ? " · solved!" : ""}`,
      groups: [group("Clues: tap to read", clues.map(([, seen, id]) => key(title(id), `read ${id}`, { tone: seen.trim() ? "" : "primary" }))),
        group("Who?", people.map(name => key(name, { who: name, where: undefined, what: undefined }, { on: name === who, sub: book[name]?.filter(Boolean).join(", ") || "?" }))),
        group(number === 2 ? "On which watch?" : "In which room?", places.map(name => key(name, thing ? `set ${who} ${name} ${thing}`.toLowerCase() : { who, where: name, what: thing }, { on: name === place }))), group("With what?", things.map(name => key(name, place ? `set ${who} ${place} ${name}`.toLowerCase() : { who, where: place, what: name }, { on: name === thing }))),
        keys(key("Accuse", "submit", { tone: "primary", off: solved }), key("Hint", "hint", { off: solved }), key("Undo", "undo"), key("All clues", "clues")), group("Case", ["1", "2", "3"].map(n => key(n, `case ${n}`, { on: String(number) === n })))],
      shown: Object.keys(book).length ? undefined : strip(text), notes: [message(text)],
      guide: "Read the clues, work out who was where with what, then accuse. Nobody shares a place or an object.",
    };
  },
  "brass-lantern-if"({ r, text, state }) {
    const inside = [...text.matchAll(/^\| (.{72}) \|$/gm)].map(([, line]) => line.trimEnd()), from = inside.findIndex(line => line.startsWith("ROOM:")), said = inside.findIndex((line, i) => i > from && line.startsWith("> "));
    const map = inside.findIndex(line => line.startsWith("MAP")), room = find(inside[from] ?? "", /^ROOM: (.+?) {2,}/), exits = find(inside[from + 1] ?? "", /^Exits: (.+)$/), verb = state.verb ?? "x";
    const story = inside.slice(from + 2, said).join("\n"), reply = inside.slice(said + 1, map).join(" ").trim(), all = `${story} ${reply} ${room}`.toLowerCase();
    const things = [["lantern", /lantern|lamp/], ["oil", /oil|flask/], ["bell", /bell/], ["note", /note/], ["wheel", /wheel|valve/], ["pump", /pump|race/], ["gate", /gate/], ["keeper", /keeper/], ["log", /\blog\b/], ["line", /\bline\b|rope/], ["tower", /tower|beacon/]].filter(([, seen]) => seen.test(all.replace(/oil: *\d+/g, "").replace(/you carry nothing/g, "")));
    const ways = [["north", "n"], ["south", "s"], ["east", "e"], ["west", "w"], ["up", "u"], ["down", "d"]].filter(([way]) => new RegExp(`\\b${way}\\b`).test(exits));
    return {
      status: `${room} · oil ${r.oil} of ${r.max_oil} · ${plural(r.score, "point")}`,
      shown: story.replace(/\n(?=[a-z])/g, " ").replace(/\n{2,}/g, "\n\n"), notes: [reply && !story.replaceAll("\n", " ").includes(reply) ? reply : "", `Exits: ${exits}`].filter(Boolean),
      groups: [group("Go", ways.map(([way, act]) => key(title(way), act)), "row"), group("Do", [["x", "Look at"], ["take", "Take"], ["use", "Use"], ["drop", "Drop"]].map(([id, name]) => key(name, { verb: id }, { on: verb === id }))),
        group(`${{ x: "Look at", take: "Take", use: "Use", drop: "Drop" }[verb]} what?`, things.map(([name]) => key(title(name), `${verb} ${name}`))), keys(key("What do I carry?", "inv"), key("Hint", "hint"), key("Undo", "undo")), group("Episode", ["1", "2", "3"].map(n => key(["Signal Bell", "Floodgate", "Harbor"][n - 1], `ep ${n}`, { on: String(r.episode) === n })))],
      field: { label: "Or type what to do", hint: "use bell", go: "Do it", max: 80, send: said => said },
      guide: "Explore the harbor. Every move burns lantern oil, so look closely before you leave a room.",
    };
  },
  "diplomacy-at-dawn"({ r, text, state }) {
    const near = { SOL: "GFN BRI RVG", GFN: "SOL INK CRN", THN: "BRI ASH RVG", BRI: "SOL THN CRN", GLS: "INK FRG CRN", INK: "GFN GLS RVG", MST: "ASH CND CRN", ASH: "THN MST FRG", CND: "MST FRG CRN", FRG: "GLS ASH CND", CRN: "GFN BRI GLS MST CND RVG", RVG: "SOL THN INK CRN" };
    const names = { SOL: "Solace", GFN: "Goldfen", INK: "Inkwell", GLS: "Glassport", BRI: "Briar", RVG: "Rivergate", CRN: "Crown", FRG: "Forge", THN: "Thornwall", MST: "Mistvale", CND: "Cinder", ASH: "Ashford" }, houses = { A: "gold", B: "green", C: "blue", D: "violet", E: "red", "-": "" };
    const land = Object.fromEntries([...text.matchAll(/\[([A-Z]{3}):([A-E-])(\d+)[^\]]*\]/g)].map(([, code, owner, armies]) => [code, { owner, armies }])), lower = code => code.toLowerCase();
    const shown = Object.keys(land).length === 12, at = land[state.at]?.owner === "A" ? state.at : null, plan = state.plan ?? "move", reach = at ? near[at].split(" ") : [], over = !/playing/.test(text.split("\n")[0]);
    const crowns = Number(find(text, /(\d+) CRW/, "0"));
    if (!shown) return { status: `Dawn ${r.turn} of 12`, shown: strip(text), groups: [keys(key("Back to the map", "map", { tone: "primary" }))] };
    return {
      status: over ? (r.won ? "The realm is yours!" : "The war is over") : `Dawn ${r.turn} of 12 · ${plural(r.provinces, "province")} · ${plural(crowns, "crown")}`,
      cells: { columns: 4, look: "words tall", items: Object.keys(names).map(code => ({ t: names[code], sub: `${land[code].owner === "-" ? "free" : land[code].owner} · ${land[code].armies}`, tone: [houses[land[code].owner], reach.includes(code) && "target"].filter(Boolean).join(" "),
        do: at && reach.includes(code) ? `${plan} ${lower(at)} ${lower(code)}` : { at: land[code].owner === "A" && code !== at ? code : null }, on: code === at || undefined, off: over, name: `${names[code]}, ${land[code].armies} armies` })) },
      groups: [at && !over && group(`${names[at]}: tap a lit neighbour to`, [["move", "March there"], ["support", "Back them up"]].map(([id, label]) => key(label, { plan: id }, { on: plan === id }))),
        at && !over && keys(key("Fortify", `fortify ${lower(at)}`, { sub: "15 crowns", off: crowns < 15 }), key("Recruit", `recruit ${lower(at)}`, { sub: "30 crowns", off: crowns < 30 }), key("Cancel orders", `hold ${lower(at)}`)), !over && keys(key("Dawn breaks", "resolve", { tone: "primary" }), key("My orders", "orders")),
        !over && group("Offer a treaty", ["bramble", "cipher", "dusk", "ember"].map(house => key(title(house), `treaty ${house}`))), !over && group("Break a treaty", ["bramble", "cipher", "dusk", "ember"].map(house => key(title(house), `break ${house}`))), !over && group("Send a spy", ["bramble", "cipher", "dusk", "ember"].map(house => key(title(house), `spy ${house}`, { off: crowns < 25 }))), over && keys(key("New war", "reset", { tone: "primary" }))].filter(Boolean),
      notes: [message(text), find(text, /^Houses: .*(Treaties: .+)$/m)],
      guide: "You are House Aurelia (gold). Tap one of your provinces, give orders, then let dawn break: all five houses move at once.",
    };
  },
  "dragon-inn-door"({ r, text, state }) {
    if (r.phase === "won" || r.phase === "lost") {
      const won = r.phase === "won";
      // End-of-run choices come from the guest. An exhausted assist
      // must disappear even if a help or inventory panel is still open.
      const allowed = command => Array.isArray(r.buttons) && r.buttons.includes(command);
      return {
        status: `${won ? "Victory" : "Game over"} · Day ${r.day} · Score ${r.score} · Grade ${r.grade}`,
        shown: text.includes("--- COMMANDS ---") ? text.slice(text.indexOf("--- COMMANDS ---")) : undefined,
        notes: [message(text)],
        groups: [keys(
          allowed("next") && key(won ? "Harder rematch" : "Try again", "next", { tone: "primary" }),
          allowed("undo") && key("Undo last turn", "undo", { sub: "Costs 25 points" }),
          allowed("reset") && key("Replay same seed", "reset"),
          allowed("hint") && key("Hint", "hint", { sub: "Costs 25 points" }),
          allowed("help") && key("Commands", "help"),
        )],
        guide: won ? "Choose a harder rematch to count this win and face a stronger dragon." :
          "Try again with a new hero on day 1. Your wins and prestige carry over.",
      };
    }
    const place = find(text, /Day \d+ \| (.+?) \|/), fight = /^Actions: /m.test(text), bag = /--- INVENTORY/.test(text), panel = /^--- /m.test(text) && !fight, shop = { dagger: 40, short_sword: 90, long_sword: 180, dragon_bane: 360, leather: 45, chain: 110, plate: 260, tonic: 25 };
    const go = [["inn", "Inn"], ["forest", "Woods"], ["armory", "Armory"], ["bank", "Bank"], ["healer", "Healer"], ["master", "Yard"], ["dragon", "Dragon's lair"]], here = { inn: /Inn/, forest: /Woods/, armory: /Armory|Shop/, bank: /Bank/, healer: /Apothecary|Healer/, master: /Yard|Training/, dragon: /Lair/ };
    const at = go.find(([id]) => here[id].test(place))?.[0], amount = Math.min(state.amount ?? 50, 1000), worn = [...text.matchAll(/^ {2}- (\w+): /gm)].map(([, id]) => id).filter(id => id !== "tonic");
    return {
      status: `Day ${r.day} · health ${r.hp}/${r.max_hp} · ${r.gold} gold · level ${r.level}`,
      shown: fight ? text.split("\n").filter(line => /^(Foe|Your ATK|Boss|Phase)/.test(line)).join("\n") : panel ? text.slice(text.indexOf("---")).split("\nCmd:")[0] : undefined,
      notes: [message(text)],
      groups: fight ? [keys(key("Attack", "attack", { tone: "primary" }), key("Drink a tonic", "heal"), key("Run away", "flee"))]
        : [group("Go to", go.map(([id, name]) => key(name, `go ${id}`, { on: id === at }))),
          at === "inn" && keys(key("Talk", "talk"), key("Rest", "rest", { sub: "10 gold" }), key("Forage", "forage"), key("Brew", "brew"), key("Repair", "repair"), key("Tell a story", "story")), at === "forest" && keys(key("Look for a fight", "forest", { tone: "primary", off: !r.fights_left, sub: `${r.fights_left} left today` })),
          at === "armory" && group("Buy", Object.entries(shop).map(([id, price]) => key(title(id), `buy ${id}`, { sub: `${price} gold`, off: price > r.gold }))), at === "armory" && keys(key("Talk", "talk")), at === "healer" && keys(key("Heal fully", "heal", { sub: "15 gold", tone: "primary" }), key("Buy a tonic", "buy tonic", { sub: "25 gold", off: r.gold < 25 })),
          at === "bank" && stepper("Amount", amount, { min: 10, max: 1000, by: 10, set: v => ({ amount: v }), unit: " gold" }), at === "bank" && keys(key("Put in", `bank deposit ${amount}`, { off: amount > r.gold }), key("Take out", `bank withdraw ${amount}`, { off: amount > r.bank, sub: `${r.bank} saved` })), at === "master" && keys(key("Challenge the master", "challenge", { tone: "primary" }), key("Talk", "talk")), at === "dragon" && keys(key("Face the dragon", "dragon", { tone: "danger" })),
          bag && worn.length > 0 && group("Wear or wield", worn.map(id => key(title(id), `equip ${id}`))), keys(key("Bag", "inv", { on: bag || undefined }), key("Quests", "quests"), key("Sleep until tomorrow", "nextday"))].filter(Boolean),
      guide: "Hunt in the woods, buy better gear, beat the master to gain levels, and face the red dragon when you are ready.",
    };
  },
  "ember-engine-idle"({ r, text }) {
    const phase = r.phase, free = r.ingots, later = phase > 1, craft = (label, act, sub, can) => key(label, act, { sub, off: !can }), spare = Number(find(text, /idle=(\d+)/, "0"));
    return {
      status: `Warmth ${r.warmth} of ${r.max_warmth} · tick ${r.ticks}${r.beacon_lit ? " · the beacon burns!" : ""}`,
      shown: text.split("\n").filter(line => /^(Ore|SCR|Workshop|Workers|Expeditions|Beacon)/.test(line)).map(line => line.replace(" | scout short|deep", "").replace("SCR", "Scrap").replace("IRN", "Iron").replace("GLS", "Glass").replace("COL", "Coils").replace("REL", "Relics").replace(/'build (\w+)'/, "build a $1")).join("\n"), notes: [message(text)],
      groups: [keys(key("Stoke the fire", "stoke", { tone: r.warmth < 30 ? "primary" : "" }), key("Gather", "gather", { sub: "ore and wood" }), key("Make fuel", "fuel", { sub: "1 wood", off: !r.wood }), key("Wait 10", "advance 10"), key("Wait 60", "advance 60"), { t: "Keep going", do: "advance 1", loop: 700 }),
        group("Build", [!r.kiln && craft("Kiln", "build kiln", "6 ore, 4 wood", r.ore >= 6 && r.wood >= 4), later && !r.bellows && craft("Bellows", "build bellows", "4 ingots", free >= 4), later && craft("Trap", "build trap", "3 scrap", r.scrap >= 3), later && craft("Hut", "build hut", "5 scrap, 1 iron", r.scrap >= 5 && r.iron >= 1), later && craft("Smelter", "build smelter", "4 ingots, 4 scrap", free >= 4 && r.scrap >= 4), later && craft("Forge", "build forge", "4 iron, 6 scrap", r.iron >= 4 && r.scrap >= 6)]),
        later && group(`Send a worker · ${spare} idle`, ["gather", "fuel", "smith", "scout"].map(role => key(title(role), `assign ${role} 1`, { off: !spare }))), later && group("Craft and trade", [craft("Iron", "craft iron", "2 ingots, 2 scrap", free >= 2 && r.scrap >= 2), craft("Glass", "craft glass", "1 iron, 2 scrap", r.iron >= 1 && r.scrap >= 2), craft("Coil", "craft coil", "2 iron, 2 glass", r.iron >= 2 && r.glass >= 2), craft("Salvage", "salvage 1", "1 ingot", free >= 1), craft("Sell a relic", "trade relic", "1 relic", r.relics >= 1), craft("Buy iron", "trade iron", "4 scrap", r.scrap >= 4)]),
        phase > 2 && group("Explore", [craft("Short trip", "scout short", "1 iron", r.iron >= 1), craft("Deep trip", "scout deep", "2 iron, 2 scrap", r.iron >= 2 && r.scrap >= 2)]), phase > 3 && !r.beacon_lit && group("Signal beacon", [!r.beacon_frame && craft("Frame", "beacon frame", "5 iron, 6 scrap", r.iron >= 5 && r.scrap >= 6), !r.beacon_lens && craft("Lens", "beacon lens", "3 glass, 2 relics", r.glass >= 3 && r.relics >= 2), !r.beacon_core && craft("Core", "beacon core", "2 coils, 2 relics", r.coils >= 2 && r.relics >= 2), craft("Light it", "ignite", "40 warmth, 2 fuel", r.beacon_frame && r.beacon_lens && r.beacon_core && r.warmth >= 40 && r.fuel >= 2)]), r.beacon_lit && keys(key("Begin again, stronger", "prestige", { tone: "primary" }))].filter(Boolean),
      guide: "Keep the fire warm. Everything you build opens something new, up to the signal beacon.",
    };
  },
  "guildhall-frontier"({ r, text, state }) {
    const [me] = r.active_players, zones = { "town-square": "Town square", "market-exchange": "Market", arena: "Arena", "whispering-woods": "Woods", "citadel-gate": "Citadel" }, classes = ["warrior", "ranger", "mage", "rogue", "cleric", "artificer"], lines = text.split("\n"), said = lines.slice(5).join("\n");
    if (!me) { const job = state.job ?? "warrior"; return { status: "Welcome to the frontier", groups: [group("Choose a calling", classes.map(name => key(title(name), { job: name }, { on: name === job })))], notes: ["Pick a calling, then type a name."], field: { label: "Your name", go: "Set out", max: 16, send: name => /^[A-Za-z][A-Za-z0-9_-]{1,15}$/.test(name) ? `register ${name} ${job}` : null }, guide: "Names use letters and numbers, two or more." }; }
    const quests = [...said.matchAll(/(\w+) \[(available|active|completed?|ready|locked|done)\] ([^|\n]+)/g)], goods = { "town-square": { iron_sword: 80, leather_vest: 70, iron_helm: 45, health_potion: 25, miner_pick: 40, signet_ring: 90 }, "market-exchange": { runeblade: 260, amber_charm: 110, relic_shard: 60 } }[me.zone] ?? {}, people = { "town-square": ["herald", "quartermaster"], "market-exchange": ["broker"], "whispering-woods": ["scout"], "citadel-gate": ["warden"], arena: ["master"] }[me.zone] ?? [];
    return {
      status: `${title(me.handle)} the ${me.class} · ${zones[me.zone] ?? me.zone} · ${me.gold} gold · ${me.xp} XP`, notes: [quests.length ? "" : said].filter(Boolean),
      groups: [group("Travel", Object.entries(zones).map(([id, name]) => key(name, `travel ${id}`, { on: id === me.zone }))), group("Talk to", people.map(name => key(title(name), `talk ${name}`))), group("Buy", Object.entries(goods).map(([id, price]) => key(title(id), `buy ${id}`, { sub: `${price} gold`, off: price > me.gold }))),
        quests.length > 0 && group("Quests", quests.map(([, id, stage, name]) => key(name.trim(), stage === "available" ? `quest accept ${id}` : `quest progress ${id}`, { sub: stage, off: stage === "locked" || /complete|done/.test(stage) })), "list"), keys(key("Quests", "quest list", { tone: quests.length ? "" : "primary" }), key("Bag", "inv"), key("About me", "status"), me.zone === "citadel-gate" && key("Strike the Colossus", "boss attack", { sub: `${r.boss_hp} of ${r.boss_max_hp} health`, tone: "danger" }), key("Let time pass", "tick 1"))].filter(Boolean),
      guide: "Meet the herald, take quests, gear up at the market, and bring down the Ashen Colossus at the citadel gate.",
    };
  },
  "heirloom-bazaar"({ r, text, state }) {
    const lots = [...text.matchAll(/^ {2}(?:\[(\w+)\] )?#(\d+) (r\d+) (?:by )?(\w+) (?:\| )?ask[ =](\d+)g?(?: hi=(\d+))? bo[ =](\d+)g? (?:end=)?d(\d+)/gm)].map(([, stage, id, relic, seller, ask, high, buyout, day]) => ({ stage: stage ?? "OPEN", id, relic, seller, ask: +ask, high: +(high ?? 0), buyout: +buyout, day: +day }));
    const mine = [...text.matchAll(/^ {2}(r\d+) (.+?) \[(\w+)\] val=(\d+)g/gm)].map(([, id, name, slot, value]) => ({ id, name, slot, value: +value })), markets = /AUCTION LOTS/.test(text), about = !lots.length && !mine.length;
    return {
      status: `Day ${r.day} · ${r.gold} gold · worth ${r.net_worth}`, notes: [message(text)].filter(Boolean), shown: about && /^---/m.test(text) ? text.slice(text.indexOf("---")).split("\n>")[0].split("\nCmd:")[0] : undefined,
      groups: [group(undefined, [key("Market", "market", { on: markets }), key("My relics", "inv", { on: mine.length > 0 }), key("Next day", "nextday", { tone: "primary" })]),
        ...lots.filter(lot => /OPEN|ACTIVE/.test(lot.stage)).slice(0, 8).map(lot => { const bid = Math.max(lot.ask, lot.high + Math.max(5, Math.ceil(lot.high / 20))), own = /collector|you|player/i.test(lot.seller); return group(`Lot ${lot.id}: ${lot.relic} from ${lot.seller}, closes day ${lot.day}`, own ? [key("Take it back", `cancel ${lot.id}`, { off: lot.high > 0 })] : [key(`Bid ${bid}`, `bid ${lot.id} ${bid}`, { off: bid > r.gold || r.day > lot.day }), lot.buyout > 0 && key(`Buy for ${lot.buyout}`, `buyout ${lot.id}`, { off: lot.buyout > r.gold || r.day > lot.day }), key("Appraise", `appraise ${lot.relic}`), r.day > lot.day && key("Settle", `settle ${lot.id}`)]); }),
        ...mine.map(({ id, name, slot, value }) => group(`${name} · ${slot} · worth ${value}`, [key("Its story", `appraise ${id}`), key(`Sell from ${Math.round(value * 0.8)}`, `list ${id} ${Math.round(value * 0.8)} ${Math.round(value * 1.25)}`, { sub: `buy now ${Math.round(value * 1.25)}` })])), keys(key("Accept the open trade", "accept", { off: /Trade: none/.test(text) || !/Trade: /.test(text) }))].filter(Boolean),
      guide: "Buy relics for less than they are worth, wait for demand to shift, and sell them on. Bids are held until a lot closes.",
    };
  },
  "star-sector-bbs"({ r, text, state }) {
    const links = [...find(text, /^WARP LINKS: (.+)$/m).matchAll(/S(\d+)\[(.)\] ([^|]+)/g)], kinds = { H: "hub", M: "mine", G: "garden", D: "dock", $: "port", "*": "asteroids", "!": "patrol" }, room = r.cargo_cap - r.cargo_used, amount = Math.max(1, Math.min(state.amount ?? 5, r.cargo_cap));
    const cargo = Object.fromEntries([...text.matchAll(/^ {2}(ore|organics|equipment) +\d+ +\d+ +(\d+)$/gm)].map(([, good, n]) => [good, +n])), body = text.split("\n").slice(5), special = !links.length && !/^MARKET/m.test(text), money = Math.min(state.money ?? 100, 5000), panel = body.slice(0, body.findIndex(line => line.startsWith(">>"))).join("\n");
    return {
      status: `${r.market.name} · day ${r.day} · ${plural(r.turns_left, "turn")} · ${r.credits} credits`, shown: special || /ARBITRAGE/.test(text) ? panel : undefined, notes: [plain(body.filter(line => line.startsWith(">>")).join(" ").slice(3)), `Fuel ${r.fuel}/${r.max_fuel} · hull ${r.hull}/${r.max_hull} · cargo ${r.cargo_used}/${r.cargo_cap} · worth ${r.net_worth}`],
      groups: [links.length ? group("Warp to", links.map(([, n, kind, name]) => key(name.trim(), `warp ${n}`, { sub: kinds[kind], off: !r.turns_left }))) : keys(key("Back to the bridge", "status", { tone: "primary" })),
        stepper("Units to trade", amount, { min: 1, max: r.cargo_cap, set: v => ({ amount: v }) }), ...["ore", "organics", "equipment"].map(good => group(`${title(good)}${good in cargo ? ` · ${cargo[good]} aboard` : ""}`, [key("Buy", `buy ${good} ${amount}`, { sub: `${r.market[good].buy} each`, off: !r.turns_left || amount > room || r.market[good].buy * amount > r.credits }), key("Sell", `sell ${good} ${amount}`, { sub: `${r.market[good].sell} each`, off: !r.turns_left || !(cargo[good] >= amount) })])),
        group("Ship", [key("Refuel", "refuel", { off: r.fuel >= r.max_fuel || !r.turns_left }), key("Repair", "repair", { off: r.hull >= r.max_hull || !r.turns_left }), ...["cargo", "hull", "engine", "shields"].map(part => key(`Better ${part}`, `upgrade ${part}`, { off: !r.turns_left }))]), group("Look", [key("Prices next door", "market"), key("Scan", "scan"), key("Star map", "map"), key("My ship", "status")]),
        stepper("Bank", money, { min: 50, max: 5000, by: 50, set: v => ({ money: v }), unit: " credits" }), keys(key("Save it", `bank deposit ${money}`, { off: money > r.credits }), key("Take it out", `bank withdraw ${money}`, { off: money > r.savings, sub: `${r.savings} saved` }), key("Next day", "nextday", { tone: r.turns_left ? "" : "primary" }))],
      guide: "Buy where goods are cheap, warp to where they sell for more, and reach a net worth of 2,500 credits.",
    };
  },
  "word-search"({ r, text, state }) {
    const board = typeof r.board === "string" ? r.board : "";
    const words = Array.isArray(r.words) ? r.words : [];
    const found = Array.isArray(r.found) ? r.found : [];
    const selected = Array.isArray(r.selected) ? r.selected : [];
    const pick = typeof state.start === "number" ? state.start : null;
    const cells = board.length === 100
      ? {
          columns: 10,
          items: [...board].map((ch, i) => ({
            t: ch,
            on: i === pick || selected.includes(i),
            tone: selected.includes(i) ? "gold" : undefined,
            do: r.won
              ? undefined
              : pick === null
                ? { start: i }
                : pick === i
                  ? { start: null }
                  : `select ${pick} ${i}`,
            then: pick !== null ? { start: null } : undefined,
            name: `Cell ${i}: ${ch}`,
          })),
        }
      : undefined;
    return {
      status: r.won
        ? `All words found! · ${r.score ?? 0} pts`
        : `${found.length}/${words.length} found · ${r.score ?? 0} pts · ${r.mistakes ?? 0} misses`,
      cells,
      shown: cells ? undefined : text.split("\nButtons:")[0],
      notes: [words.length ? `Words: ${words.map(w => found.includes(w) ? `✓${w}` : w).join(" · ")}` : ""].filter(Boolean),
      field: !r.won ? { label: "select <start> <end> (0–99)", go: "Select", send: value => value } : undefined,
      groups: [
        keys(
          pick !== null && key("Cancel pick", { start: null }),
          !r.won && key("Hint", "hint"),
          key("Reset", "reset", { tone: r.won ? "primary" : "" }),
        ),
      ].filter(Boolean),
      guide: "Tap the first and last letter of a hidden word in a straight line (or type `select <start> <end>` with cell indices 0–99).",
    };
  },
  "poker-dice"({ r, text }) {
    const lines = text.split("\n");
    const buttonsLine = lines.find(line => /^Buttons:\s*/i.test(line)) ?? "";
    const match = buttonsLine.match(/\[(.*)\]/);
    const labels = match
      ? match[1].split(/\]\s*\[/).map(s => s.replace(/^\[|\]$/g, "").trim()).filter(Boolean)
      : [];
    const scores = [r?.p1 ?? 0, r?.p2 ?? 0, r?.p3 ?? 0, r?.p4 ?? 0];
    const done = r?.app_result?.outcome && r.app_result.outcome !== "in_progress";
    const status = done
      ? `Match over · Best ${r?.score ?? Math.max(...scores)} pts${r?.grade && r.grade !== "-" ? ` · Grade ${r.grade}` : ""}`
      : `Turn ${(r?.turns ?? 0) + 1} · Seat ${(r?.seat ?? 0) + 1} · High ${Math.max(...scores)} pts`;
    const primary = new Set(["roll", "stand", "advance cpu", "next match"]);
    return {
      status,
      shown: lines.filter(line => !/^Buttons:\s*/i.test(line)).join("\n"),
      notes: [`Scores: P1 ${scores[0]} · P2 ${scores[1]} · P3 ${scores[2]} · P4 ${scores[3]}`],
      groups: [
        labels.length > 0 && group("Table", labels.map(label => key(label, label, { tone: primary.has(label.toLowerCase()) ? "primary" : "" }))),
        labels.length === 0 && keys(
          !done && key("Roll", "roll", { tone: "primary" }),
          !done && key("Stand", "stand"),
          !done && r?.cpu && key("Advance CPU", "advance cpu", { tone: "primary" }),
          done && key("Next match", "next match", { tone: "primary" }),
          key("Reset", "reset"),
        ),
      ].filter(Boolean),
      guide: "Roll up to three times per hand, hold the dice you want to keep, then stand. Round 8 scores double.",
    };
  },
  yacht({ r, text }) {
    const over = Boolean(r?.finished || (r?.app_result?.outcome && r.app_result.outcome !== "in_progress"));
    const rollsLeft = r?.rolls_left ?? r?.rolls ?? 0;
    return {
      status: over
        ? `Yacht finished · ${r?.score ?? 0} pts`
        : `Round ${r?.round ?? 1} · ${r?.score ?? 0} pts · ${rollsLeft} rolls left`,
      shown: text.split("\nButtons:")[0],
      field: !over ? { label: "Keep dice or score category (e.g. keep 1 3, score full)", go: "Send", send: value => value } : undefined,
      groups: [
        keys(
          !over && key("Roll", "roll", { tone: "primary" }),
          !over && key("Hint", "hint"),
          over && key("Next", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Roll up to three times per turn, toggle dice to keep, and score a category on the scorecard.",
    };
  },
  farkle({ r, text }) {
    const over = Boolean(r?.finished || (r?.app_result?.outcome && r.app_result.outcome !== "in_progress"));
    return {
      status: over
        ? `Farkle over · ${r?.score ?? 0} pts`
        : `Score ${r?.score ?? 0} · Turn ${r?.turn_score ?? 0} pts`,
      shown: text.split("\nButtons:")[0],
      field: !over ? { label: "Keep dice or command (e.g. keep 1 5)", go: "Send", send: value => value } : undefined,
      groups: [
        keys(
          !over && key("Roll", "roll", { tone: "primary" }),
          !over && key("Keep", "keep"),
          !over && key("Bank", "bank"),
          !over && key("Hint", "hint"),
          over && key("Next", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Roll the dice, keep scoring combinations, and Bank before you farkle.",
    };
  },
  backgammon({ r, text }) {
    const over = Boolean(r?.winner || (r?.app_result?.outcome && r.app_result.outcome !== "in_progress"));
    return {
      status: over
        ? `Game over${r?.winner ? ` · ${r.winner} wins` : ""}`
        : `Turn ${r?.turn ?? "X"}${r?.next ? ` · ${r.next}` : ""}`,
      shown: text.split("\nButtons:")[0],
      field: !over ? { label: "Move (e.g. 13-17 or bar-20)", go: "Move", send: value => value } : undefined,
      groups: [
        keys(
          !over && key("Roll", "roll", { tone: "primary" }),
          !over && key("Hint", "hint"),
          !over && key("Auto", "auto"),
          !over && key("Undo", "undo"),
          key("CPU", "cpu"),
          over && key("Next", "next", { tone: "primary" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Roll the dice, move checkers around the board, and bear off all 15 first.",
    };
  },
  go({ r, text }) {
    const over = Boolean(r?.winner || (r?.app_result?.outcome && r.app_result.outcome !== "in_progress"));
    return {
      status: over
        ? `Game over${r?.winner ? ` · ${r.winner === "draw" ? "Draw" : `${r.winner} wins`}` : ""}`
        : `Turn ${r?.turn ?? "X"} · Captures X:${r?.captures_x ?? 0} O:${r?.captures_o ?? 0}`,
      shown: text.split("\nButtons:")[0],
      field: !over ? { label: "Coordinates (e.g. 44) or command", go: "Play", send: value => value } : undefined,
      groups: [
        keys(
          !over && key("Pass", "pass"),
          !over && key("Hint", "hint", { tone: "primary" }),
          !over && key("Undo", "undo"),
          !over && key("Resign", "resign"),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Place stones by row/column coordinates (e.g. 44), or Pass when both sides are done.",
    };
  },
  patience({ r, text }) {
    const over = Boolean(r?.won || (r?.app_result?.outcome && r.app_result.outcome !== "in_progress"));
    return {
      status: over
        ? `Cleared! · ${r?.score ?? 0} pts`
        : `Moves ${r?.moves ?? 0} · Hidden ${r?.hidden ?? 0} · Score ${r?.score ?? 0}`,
      shown: text.split("\nButtons:")[0],
      field: !over ? { label: "Move (e.g. w>f, 3>5, draw)", go: "Move", send: value => value } : undefined,
      groups: [
        keys(
          !over && key("Draw", "draw", { tone: "primary" }),
          !over && key("Auto", "auto"),
          !over && key("Hint", "hint"),
          !over && key("Undo", "undo"),
          key("Next", "next", { tone: over ? "primary" : "" }),
          key("Reset", "reset"),
          key("Help", "help"),
        ),
      ].filter(Boolean),
      guide: "Draw from stock or move cards with from>to (w = waste, f = foundation, 1–7 = tableau).",
    };
  },
};

/** A mahjong tile such as 5m or Ew as a face with its suit underneath. */
function face(tile) {
  const winds = { Ew: "East", Sw: "South", Ww: "West", Nw: "North", Wh: "White", Gr: "Green", Rd: "Red" };
  if (winds[tile]) return { t: tile === "Wh" ? "▢" : tile === "Gr" ? "發" : tile === "Rd" ? "中" : { Ew: "東", Sw: "南", Ww: "西", Nw: "北" }[tile], sub: winds[tile], tone: tile === "Rd" ? "tile red" : tile === "Gr" ? "tile green" : "tile", name: `${winds[tile]}${tile[1] === "w" ? " wind" : " dragon"}` };
  const suit = { m: "characters", p: "circles", s: "bamboo" }[tile[1]];
  return { t: tile[0], sub: { m: "char", p: "circle", s: "bamboo" }[tile[1]], tone: `tile ${{ m: "red", p: "blue", s: "green" }[tile[1]]}`, name: `${tile[0]} of ${suit}` };
}
