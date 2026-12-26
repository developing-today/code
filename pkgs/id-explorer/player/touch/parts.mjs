// Small building blocks shared by the touch screens. See view.mjs for what an
// item, a group and a board are.

export const key = (t, act, more = {}) => ({ t, do: act, ...more });
export const group = (label, items, kind) => ({ label, kind, items: items.flat().filter(Boolean) });
export const keys = (...items) => group(undefined, items);

/** Arrow keys around an optional middle key. Held arrows repeat. */
export function pad([up, left, down, right], { mid, corners = {}, repeat, stick, stickRelease } = {}) {
  const arrow = (at, t, act, name) => act !== undefined && { at, t, do: act, name, tone: "arrow", repeat };
  const out = group(undefined, [
    arrow("up", "▲", up, "Up"), arrow("left", "◀", left, "Left"), mid && { ...mid, at: "mid" },
    arrow("right", "▶", right, "Right"), arrow("down", "▼", down, "Down"),
    ...Object.entries(corners).map(([at, item]) => item && { ...item, at }),
  ], "pad");
  if (stick) out.stick = stick;
  if (repeat !== undefined) out.repeat = repeat;
  if (stickRelease !== undefined) out.stickRelease = stickRelease;
  return out;
}

/** A value with − and + around it: `set(next)` is the command for a new value. */
export function stepper(label, value, { min, max, by = 1, set, unit = "" }) {
  const move = next => key(next < value ? "−" : "+", set(next), { off: next < min || next > max, repeat: 220,
    name: `${label} ${next < value ? "down" : "up"}` });
  return group(label, [move(value - by), { t: `${value}${unit}`, tone: "value" }, move(value + by)], "stepper");
}

export const clamp = (value, min, max) => Math.max(min, Math.min(max, value));
export const plural = (n, one, many = one + "s") => `${n} ${n === 1 ? one : many}`;
export const title = text => String(text).replace(/[_-]/g, " ").replace(/^./, letter => letter.toUpperCase());

/** The next small seed after a puzzle's own, for a "new puzzle" button. */
export const nextSeed = r => (Number(r.seed) % 1000000 + 1) % 1000000;

/** The first capture of a pattern in the text, or a fallback. */
export const find = (text, pattern, otherwise = "") => pattern.exec(text)?.[1] ?? otherwise;

/** The guest's own message: the last line that starts with ">", unwrapped. */
export function message(text) {
  const lines = text.split("\n"), at = lines.findLastIndex(line => /^>+ /.test(line));
  if (at < 0) return "";
  let said = lines[at].replace(/^>+ /, "");
  for (const line of lines.slice(at + 1)) {
    if (!line.trim() || /^\s*(Cmd|View|CMD|Keys|Commands)\b/i.test(line) || /^[-+|]/.test(line)) break;
    said += " " + line.trim();
  }
  return plain(said);
}

/** A message without the sentences that explain what to type. */
export const plain = said => said.split(/(?<=[.!?])\s+(?=[A-Z(])/)
  .filter(part => !/(^|[\s(])'[a-z]|\b(type|help)\b|SHA-|W A S D|<[a-z]+>|\b[a-z]+\/[a-z]\b/i.test(part)).join(" ");


const suits = { S: "♠", H: "♥", D: "♦", C: "♣" };
/** A card such as QH or 10S as its rank and suit. Jokers pass through. */
export function cardFace(card) {
  if (card === "JK") return { rank: "★", suit: "", red: true };
  const [, rank, suit] = /^(10|[2-9TJQKA])([SHDC])$/.exec(card) ?? [];
  return rank ? { rank: rank === "T" ? "10" : rank, suit: suits[suit], red: suit === "H" || suit === "D" } : null;
}

const letters = "ABCDEFGHIJK";
export const spotName = (i, n) => letters[Math.floor(i / n)] + (i % n + 1);
export const spotIndex = (name, n) => letters.indexOf(name[0].toUpperCase()) * n + Number(name.slice(1)) - 1;

/** The sides of square `i` on which `region` changes: "t", "r", "b" and "l". */
export function edges(i, n, region) {
  const x = i % n, y = Math.floor(i / n);
  return (y === 0 || region[i - n] !== region[i] ? "t" : "") + (x === n - 1 || region[i + 1] !== region[i] ? "r" : "") +
    (y === n - 1 || region[i + n] !== region[i] ? "b" : "") + (x === 0 || region[i - 1] !== region[i] ? "l" : "");
}

/** Squares that repeat a value in their row or column. */
export function repeats(values, n) {
  return values.map((value, i) => !!value && values.some((other, j) => j !== i && other === value &&
    (j % n === i % n || Math.floor(j / n) === Math.floor(i / n))));
}

/**
 * A grid where you pick a square and then a number. Each square has a value,
 * and may have `fixed`, `notes`, `sub`, `edges` or `bad`.
 */
export function numbers({ state, n, squares, max = n, place, note, erase, more = [], won, status, notes, guide, frame }) {
  const at = squares[state.at] && !squares[state.at].fixed && !won ? state.at : null;
  const items = squares.map((square, i) => {
    const base = { t: square.value || square.notes || "", sub: square.sub, edges: square.edges,
      name: `Row ${Math.floor(i / n) + 1}, column ${i % n + 1}: ${square.value || (square.notes ? "notes " + square.notes : "empty")}` };
    if (square.fixed) return { ...base, tone: square.bad ? "given bad" : "given" };
    return { ...base, do: { at: i }, on: i === at, off: !!won,
      tone: [square.bad && "bad", !square.value && square.notes && "notes"].filter(Boolean).join(" ") };
  });
  const noting = !!state.marks && !!note, filled = at !== null && !!squares[at].value;
  const digits = Array.from({ length: max }, (_, k) => key(String(k + 1),
    at === null ? undefined : noting ? note(at, k + 1) : place(at, k + 1), { off: at === null || noting && filled }));
  return {
    status, notes, guide,
    cells: { columns: frame ? n + 2 : n, look: frame ? "framed" : "", items: frame ? frame(items) : items },
    groups: [
      group(undefined, digits, "digits"),
      keys(note && key("Notes", { marks: !state.marks }, { on: !!state.marks }),
        key("Erase", at === null ? undefined : erase(at), { off: at === null || !squares[at].value && !squares[at].notes }), ...more),
    ],
  };
}
