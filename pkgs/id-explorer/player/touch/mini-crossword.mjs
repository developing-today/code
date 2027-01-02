// Read only the public Panel lines. The guest owns the cursor, marks, undo
// history and scoring. A clue selection is just a move and (sometimes) turn.
export function readCrossword(lines) {
  const head = /row (\d), column (\d) typing (across|down)/.exec(lines?.[0]);
  if (!head) return null;
  const cursor = (+head[1] - 1) * 5 + +head[2] - 1;
  const step = head[3] === "across" ? 1 : 5;
  const cells = lines
    .slice(3, 8)
    .flatMap((row) => row.trim().split(/\s+/).slice(1));
  if (cells.length !== 25 || cells[cursor] === "#") return null;
  const clues = [];
  const open = (i) => cells[i] && cells[i] !== "#";
  let number = 0;
  for (let i = 0; i < cells.length; i++) {
    if (!open(i)) continue;
    const across = (i % 5 === 0 || !open(i - 1)) && i % 5 !== 4 && open(i + 1);
    const down = !open(i - 5) && open(i + 5);
    if (across || down) number++;
    for (const stride of [1, 5]) {
      if (!(stride === 1 ? across : down)) continue;
      const direction = stride === 1 ? "Across" : "Down";
      const start = lines.indexOf(direction);
      const end = stride === 1 ? lines.indexOf("Down") : lines.length;
      const label = lines
        .slice(start + 1, end)
        .find((s) => s.startsWith(number + ". "));
      if (!label) return null;
      const positions = [];
      for (
        let j = i;
        open(j) && (stride === 5 || Math.floor(i / 5) === Math.floor(j / 5));
        j += stride
      )
        positions.push(j);
      clues.push({ number, direction, stride, positions, label });
    }
  }
  const active = clues.find(
    (c) => c.stride === step && c.positions.includes(cursor),
  );
  return active && { cursor, step, cells, clues, active };
}

function element(tag, name, text = "") {
  const el = document.createElement(tag);
  el.className = name;
  el.textContent = text;
  return el;
}

export function crossword(surface, r, form, send) {
  const board = readCrossword(r.lines);
  if (!board) {
    if (form) surface.before(form);
    return false;
  }
  const { cursor, step, cells, clues, active } = board;
  const over = r.solved || r.failed;
  const previous = surface.querySelector(".mini-crossword");
  const focus =
    previous?.contains(document.activeElement) &&
    !form?.contains(document.activeElement);
  const root = element("section", "mini-crossword");
  const play = element("div", "mc-play");
  const grid = element("div", "mc-grid");
  grid.setAttribute("role", "group");
  grid.setAttribute("aria-label", "Crossword grid");
  const current = element(
    "strong",
    "mc-current",
    active.direction + " " + active.label,
  );
  current.setAttribute("aria-live", "polite");
  const button = (name, label, run) => {
    const b = element("button", name, label);
    b.type = "button";
    b.onclick = run;
    b.disabled = over;
    return b;
  };
  const select = (i, turn) => {
    send([
      `go ${Math.floor(i / 5) + 1} ${(i % 5) + 1}`,
      ...(turn ? ["turn"] : []),
    ]);
    surface.querySelector(".mc-cell[aria-current]")?.focus();
  };
  cells.forEach((value, i) => {
    const coord = `Row ${Math.floor(i / 5) + 1}, column ${(i % 5) + 1}`;
    if (value === "#") {
      const block = element("span", "mc-block");
      block.setAttribute("role", "img");
      block.setAttribute("aria-label", coord + ", blocked");
      grid.append(block);
      return;
    }
    const start = clues.find((c) => c.positions[0] === i);
    const cell = button("mc-cell", value === "_" ? "" : value[0], () =>
      select(i, false),
    );
    if (start) cell.append(element("small", "", start.number));
    const mark = value.endsWith("*")
      ? "revealed"
      : value.endsWith("!")
        ? "incorrect"
        : "";
    if (mark) cell.append(element("sup", "", value[1]));
    cell.setAttribute(
      "aria-label",
      [
        coord,
        start && "number " + start.number,
        value === "_" ? "empty" : value[0],
        mark,
        i === cursor && current.textContent,
      ]
        .filter(Boolean)
        .join(", "),
    );
    cell.tabIndex = i === cursor ? 0 : -1;
    if (active.positions.includes(i)) cell.classList.add("mc-word");
    if (i === cursor) cell.setAttribute("aria-current", "true");
    grid.append(cell);
  });
  const navigation = element("div", "mc-navigation");
  const jump = (offset) => {
    const next =
      clues[(clues.indexOf(active) + offset + clues.length) % clues.length];
    select(next.positions[0], next.stride !== step);
  };
  const back = button("", "‹", () => jump(-1));
  const forward = button("", "›", () => jump(1));
  back.setAttribute("aria-label", "Previous clue");
  forward.setAttribute("aria-label", "Next clue");
  navigation.append(back, current, forward);
  const keyboard = element("div", "mc-keys");
  for (const letters of ["QWERTYUIOP", "ASDFGHJKL", "ZXCVBNM"]) {
    const row = element("div", "");
    for (const letter of letters)
      row.append(button("", letter, () => send(["type " + letter])));
    keyboard.append(row);
  }
  const actions = element("div", "mc-actions");
  for (const action of over
    ? ["Restart", "Next"]
    : ["Turn", "Erase", "Undo", "Check", "Hint", "Reveal"]) {
    const b = button("", action, () => send([action.toLowerCase()]));
    b.disabled = false;
    actions.append(b);
  }
  const status = element(
    "div",
    "mc-status",
    `Puzzle ${r.puzzle_index} · ${r.filled}/${r.open} filled · ${r.score} pts`,
  );
  const message = element(
    "div",
    "mc-message",
    r.message?.startsWith("Puzzle ") && r.message.includes("GOAL:")
      ? "Select a clue or square. Use Turn to switch direction. Use arrows to move and type to fill."
      : r.message,
  );
  message.setAttribute("role", "status");
  play.append(
    status,
    navigation,
    grid,
    keyboard,
    actions,
    element(
      "div",
      "mc-status",
      `Strikes ${r.strikes}/${r.strike_limit} · Hints ${r.hints}/${r.hint_cap} · Reveals ${r.reveals}/${r.reveal_cap}`,
    ),
    message,
  );
  const list = element("div", "mc-clues");
  for (const direction of ["Across", "Down"]) {
    list.append(element("h3", "", direction));
    for (const c of clues.filter((c) => c.direction === direction)) {
      const b = button("", c.label, () =>
        select(c.positions[0], c.stride !== step),
      );
      b.setAttribute("aria-pressed", String(c === active));
      list.append(b);
    }
  }
  const details = previous?.querySelector("details") || element("details", "");
  if (!details.firstChild)
    details.append(element("summary", "", "Word entry form"));
  if (form && !details.contains(form)) details.append(form);
  list.append(details);
  root.append(play, list);
  surface.replaceChildren(root);
  if (focus)
    grid.querySelector("[aria-current]")?.focus({ preventScroll: true });
  root.onkeydown = (e) => {
    if (
      over ||
      e.altKey ||
      e.ctrlKey ||
      e.metaKey ||
      e.isComposing ||
      details.contains(e.target)
    )
      return;
    const cmd = /^[a-z]$/i.test(e.key)
      ? "type " + e.key
      : {
          ArrowUp: "up",
          ArrowDown: "down",
          ArrowLeft: "left",
          ArrowRight: "right",
          Backspace: "erase",
          Delete: "erase",
        }[e.key];
    if (!cmd) return;
    e.preventDefault();
    send([cmd]);
  };
  return true;
}
