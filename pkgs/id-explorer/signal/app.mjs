import { address, arms, hint, lastBoard, neighbor, powered, puzzle, turn, undo } from "./model.mjs";

const $ = id => document.getElementById(id);
const { board, dock } = address(location.search);
const offline = typeof OFFLINE_SITE === "string";
const site = offline ? OFFLINE_SITE : location.origin;
const invited = !offline && new URLSearchParams(location.search).get("relay") === "1";
const saveStorage = () => globalThis.idSaveStorage ?? localStorage;
const bestKey = "id.signal-loom.best.v1";
const readScores = () => {
  try {
    const values = JSON.parse(saveStorage().getItem(bestKey));
    return new Map(values.slice(-96).filter(([n, turns]) =>
      Number.isInteger(n) && n >= 1 && n <= lastBoard && Number.isSafeInteger(turns) && turns > 0));
  } catch { return new Map(); }
};
const scores = readScores();
let game, cells, selected, help, solved;
let challengeVersion = 0;

$("home").href = (offline ? site : "") + "/try/haven/?dock=" + dock;
$("dock").textContent = "Dock " + String(dock).padStart(2,"0");
const challenge = () => "/try/signal/?dock=" + dock + "&board=" + game.board;
const row = i => Math.floor(i / game.size) + 1;
const column = i => i % game.size + 1;

function tile(mask, source, lit, motion) {
  // Only numeric masks and fixed SVG markup enter these templates.
  const directions = ["V0","H100","V100","H0"];
  const path = arms.map((bit,d) => mask & bit ? "M50 50"+directions[d] : "").join("");
  const center = source
    ? '<circle class="rim" cx="50" cy="50" r="24"/><path class="star" d="M50 29L55 44L71 50L55 56L50 71L45 56L29 50L45 44Z"/>'
    : '<circle class="rim" cx="50" cy="50" r="13"/>' +
      (lit ? '<circle class="core" cx="50" cy="50" r="6"/>' : "");
  return '<svg aria-hidden="true" class="'+motion+'" viewBox="0 0 100 100">' +
    '<path d="M6 15V6H15 M85 6H94V15 M94 85V94H85 M6 85V94H15" fill="none" stroke="#91abc9" opacity=".26"/>' +
    '<path d="'+path+'" stroke="#071629" stroke-width="10"/><path class="cable" d="'+path+'"/>'+center+'</svg>';
}

function focus(i) {
  cells[selected].tabIndex = -1;
  selected = i;
  cells[i].tabIndex = 0;
  cells[i].focus({preventScroll:true});
}

function render(changed = -1, motion = "") {
  const lit = powered(game);
  solved = lit.size === game.tiles.length;
  for (const [i, cell] of cells.entries()) {
    const isLit = lit.has(i);
    const source = i === game.source;
    const mask = game.tiles[i];
    cell.classList.toggle("lit", isLit);
    cell.classList.toggle("source", source);
    cell.classList.toggle("mark", i === help?.i);
    cell.setAttribute("aria-disabled",String(solved));
    const names = ["up","right","down","left"].filter((_, d) => mask & arms[d]);
    cell.setAttribute("aria-label", "Row " + row(i) + ", column " + column(i) + ". " +
      (source ? "Star" : isLit ? "Lit" : "Unlit") + ". " + names.join(", ") + ".");
    cell.innerHTML = tile(mask, source, isLit, i === changed ? motion : "");
  }
  $("count").textContent = lit.size + "/" + game.tiles.length;
  $("turns").textContent = game.turns;
  $("power").max = game.tiles.length;
  $("power").value = lit.size;
  $("undo").disabled = !game.history.length;
  $("hint").disabled = solved;
  $("next").hidden = !solved;
  $("relay").hidden = !invited || game.board !== board;
  $("post-relay").hidden = !solved || game.turns > 150 || game.turns !== game.history.length;
  $("round").textContent = solved && $("post-relay").hidden
    ? "Try again in 150 turns or fewer to post a solution."
    : "Dock " + dock + " checks your moves and shares your dock name and turn count only if you post.";
  $("heading").parentElement.parentElement.classList.toggle("done",solved);
  if (solved) {
    const best = scores.get(game.board);
    const improved = !best || game.turns < best;
    scores.delete(game.board);
    scores.set(game.board, improved ? game.turns : best);
    if (scores.size > 96) scores.delete(scores.keys().next().value);
    let saved = true;
    try { saveStorage().setItem(bestKey, JSON.stringify([...scores])); } catch { saved = false; }
    $("heading").textContent = "All relays online!";
    $("guide").textContent = game.turns + (game.turns === 1 ? " turn." : " turns.") +
      (improved ? " A new personal best." : " Try a shorter route.") +
      (saved ? "" : " Best kept for this session only.");
    $("next").textContent = game.board === lastBoard ? "Back to board 1 →" : "Next board →";
    $("next").scrollIntoView({block:"nearest"});
  } else if (help) {
    $("heading").textContent = "Turn the outlined tile";
    $("guide").textContent = "Tap row " + row(help.i) + ", column " + column(help.i) +
      " clockwise " + ["","once.","twice.","three times."][help.turns];
  } else {
    $("heading").textContent = game.turns ? lit.size + " relays lit" : "Follow the gold star";
    $("guide").textContent = game.turns
      ? "Power " + (game.tiles.length - lit.size) + " more to finish. You can turn the star too."
      : "Join the ends across tile edges. Solid lines carry power. Try Hint for a first move.";
  }
  $("best").textContent = scores.get(game.board) ?? "—";
}

function spin(i) {
  if (!turn(game, i)) return;
  if (help?.i !== i || --help.turns === 0) help = null;
  render(i, "turn");
}

function start(n, navigate = true) {
  game = puzzle(n);
  selected = game.source;
  help = null;
  challengeVersion++;
  $("number").textContent = n;
  $("choose").value = n;
  $("share-note").textContent = "";
  $("link").hidden = true;
  $("board").className = "size" + game.size;
  cells = game.tiles.map((_,i) => {
    const cell = document.createElement("button");
    cell.type = "button";
    cell.className = "tile";
    cell.tabIndex = i === selected ? 0 : -1;
    cell.onclick = () => {
      focus(i);
      spin(i);
    };
    cell.onkeydown = e => {
      if (e.altKey || e.ctrlKey || e.metaKey) return;
      const d = ["ArrowUp","ArrowRight","ArrowDown","ArrowLeft"].indexOf(e.key);
      if (d !== -1) {
        e.preventDefault();
        const j = neighbor(i,d,game.size);
        if (j !== -1) focus(j);
      }
      if (e.key.toLowerCase() === "u") $("undo").click();
      if (e.key.toLowerCase() === "h") $("hint").click();
    };
    return cell;
  });
  $("board").replaceChildren(...cells);
  render();
  if (navigate) {
    if (!offline) history.replaceState(null,"",challenge() + (invited && game.board === board ? "&relay=1" : ""));
    $("number").scrollIntoView({block:"nearest"});
    focus(selected);
  }
}

$("hint").onclick = () => {
  help = hint(game);
  if (help) {
    render();
    focus(help.i);
  }
};
$("undo").onclick = () => {
  const index = game.history.at(-1);
  if (undo(game)) {
    help = null;
    render(index, "back");
    focus(index);
  }
};
$("restart").onclick = () => start(game.board);
$("next").onclick = () => start(game.board === lastBoard ? 1 : game.board + 1);
$("go").onclick = () => {
  if ($("choose").reportValidity()) start($("choose").valueAsNumber);
};
$("choose").onkeydown = e => { if (e.key === "Enter") $("go").click(); };
$("today").onclick = () => start(22 + Math.floor(Date.now() / 86400000) % (lastBoard - 21));
$("post-relay").onclick = async () => {
  const source = game, target = "/try/haven/api?dock=" + dock;
  const moves = game.history.map(i=>i.toString(36)).join("");
  const button = $("post-relay");
  button.disabled = true;
  const current = () => source === game && solved && moves === game.history.map(i=>i.toString(36)).join("");
  try {
    const state = await (await fetch(target)).json();
    if (!state.me) throw Error("Join Dock " + dock + " first to post a solution.");
    if (state.board !== source.board) throw Error("This round is over. Visit the dock for the new board.");
    if (!current()) return;
    const response = await fetch(target, {
      method:"POST", headers:{"content-type":"application/json"},
      body:JSON.stringify({op:"relay",board:source.board,version:state.version,moves}),
    });
    const result = await response.json();
    if (!response.ok) throw Error(result.error || "Please try again.");
    if (current()) {
      $("round").textContent = "Solution posted to Dock " + dock + ".";
      button.hidden = true;
    }
  } catch (error) {
    if (current()) $("round").textContent = error.message;
  } finally {
    button.disabled = false;
  }
};
$("share").onclick = async () => {
  const version = challengeVersion;
  const link = site + challenge();
  $("link").value = link;
  $("link").hidden = false;
  try {
    await navigator.clipboard.writeText(link);
    if (version === challengeVersion) $("share-note").textContent = "Link copied. Send it to a friend.";
  } catch {
    if (version !== challengeVersion) return;
    $("share-note").textContent = "Select and copy this link to invite a friend.";
    $("link").select();
  }
};
start(board, false);
