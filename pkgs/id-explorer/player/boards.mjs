// Render the same Roc positions in the store and the interactive player.
// Square indexes, selections, moves, capture chains and results belong to
// the game. Screenshots never instantiate the guest on the visitor's device.
import { chooseMove } from "./board-bot.mjs";

export const boardGames = new Set(["chess","checkers","shogi","connect-four","reversi","go","mancala"]);
const paired = id=>id==="chess" || id==="checkers";
const opponent = id=>["connect-four","reversi","mancala","chess","checkers","shogi"].includes(id);
const side = r=>r.turn ?? (r.plays%2 ? "O" : "X");
const ended = (id,r)=>id==="shogi" ? Boolean(r.status && r.status!=="play") : paired(id) ? r.phase!=="playing" : Boolean(r.winner) || id==="connect-four" && r.plays>=42;
const col = "abcdefghj";
const coord = (i,n) => col[i%n] + String(n-Math.floor(i/n));
const names = {p:"pawn",n:"knight",r:"rook",b:"bishop",q:"queen",k:"king"};
const glyph = {
  p:"M12 38h24l-1-4c-5-3-7-8-7-12a9 9 0 1 0-8 0c0 4-2 9-7 12z M10 42h28",
  r:"M10 7h7v6h4V7h6v6h4V7h7v13l-6 4 2 12H14l2-12-6-4z M12 19h24M16 24h16M10 41h28",
  n:"M10 37q1-8 12-13l-2-4-9 6-5-4 9-12-1-6 9 4 5-3c8 7 12 17 10 32z M18 15h1m9-4q6 7 5 15M9 42h31",
  b:"M24 4C17 12 9 18 18 26l-4 10h20l-4-10c7-6 5-11-6-22z M18 26h12M25 18l5-6M10 41q7-4 14 0 7-4 14 0",
  q:"M7 12l8 7 3-11 6 11 6-11 3 11 8-7-7 21H14z M13 28h22M12 37h24M10 42h28M7 9h.1M18 5h.1M30 5h.1M41 9h.1",
  k:"M24 4v11m-5-6h10M14 34C13 24 4 24 8 17q5-7 16 4 11-11 16-4c4 7-5 7-6 17z M14 30h20M24 21v9M12 38h24M10 43h28",
};
function el(tag,cls,text) {
  const node = document.createElement(tag);
  node.className=cls;
  if (text!=null) node.textContent=text;
  return node;
}
function stone(id,mark) {
  if(id==="chess") {
    const svg = document.createElementNS("http://www.w3.org/2000/svg","svg");
    svg.setAttribute("viewBox","0 0 48 48");
    svg.setAttribute("aria-hidden","true");
    svg.setAttribute("class","figure "+(mark===mark.toUpperCase()?"ivory":"ink"));
    const piece=document.createElementNS(svg.namespaceURI,"path");
    piece.setAttribute("d",glyph[mark.toLowerCase()]);
    svg.append(piece);
    return svg;
  }
  const red = id==="checkers" && mark.toLowerCase()==="o";
  const tone = id==="checkers" ? (red?"coral":"ink") :
    id==="connect-four" ? (mark==="X"?"coral":"gold") : mark==="X"?"ink":"ivory";
  return el("span","counter "+tone,id==="checkers" && mark===mark.toUpperCase()?"★":"");
}
function describe(id,mark) {
  if(!mark || "-. ".includes(mark)) return "empty";
  if(id==="chess") return (mark===mark.toUpperCase()?"White ":"Black ")+names[mark.toLowerCase()];
  if(id==="checkers") return (mark.toLowerCase()==="o"?"Red":"Black")+(mark===mark.toUpperCase()?" king":"");
  if(id==="connect-four") return mark==="X"?"Coral":"Gold";
  if(id==="mancala") return mark==="X"?"South":"North";
  return mark==="X"?"Black":"White";
}

// Use the original keyboard path so castling, promotion and multi-jumps
// behave exactly like a keyboard session, including an in-progress save.
export function pointCommand(id,index,model={}) {
  if(id==="connect-four") return String(index%7);
  if(id==="mancala") return String(index%7+1);
  if(id==="shogi") {
    const f = 9 - (index % 9);
    const rk = "abcdefghi"[Math.floor(index / 9)];
    return String(f) + rk;
  }
  if(!paired(id)) {
    const n=id==="go"?9:8;
    return String(Math.floor(index/n))+String(index%n);
  }
  const dy=Math.floor(index/8)-Math.floor(model.cursor/8);
  const dx=index%8-model.cursor%8;
  return (dy<0?"w":"s").repeat(Math.abs(dy))+(dx<0?"a":"d").repeat(Math.abs(dx))+" ";
}

const SHOGI_KANJI = {
  P:"歩", L:"香", N:"桂", S:"銀", G:"金", B:"角", R:"飛", K:"王",
  "+P":"と", "+L":"杏", "+N":"圭", "+S":"全", "+B":"馬", "+R":"龍",
};
const SHOGI_HAND_ORDER = ["R","B","G","S","N","L","P"];

function parseShogiSfen(sfen) {
  const cells = Array(81).fill(null);
  const hand = { sente:{}, gote:{} };
  if (typeof sfen !== "string") return { cells, hand, turn:"sente" };
  const parts = sfen.trim().split(/\s+/);
  const rows = (parts[0] || "").split("/");
  if (rows.length === 9) {
    for (let r = 0; r < 9; r++) {
      let c = 0;
      const row = rows[r];
      for (let i = 0; i < row.length && c < 9; i++) {
        const ch = row[i];
        if (ch >= "1" && ch <= "9") c += Number(ch);
        else if (ch === "+" && i + 1 < row.length) {
          const p = row[++i];
          const side = p === p.toUpperCase() ? "sente" : "gote";
          cells[r * 9 + c] = { side, kind: p.toUpperCase(), promoted: true };
          c++;
        } else {
          const side = ch === ch.toUpperCase() ? "sente" : "gote";
          cells[r * 9 + c] = { side, kind: ch.toUpperCase(), promoted: false };
          c++;
        }
      }
    }
  }
  if (parts[2] && parts[2] !== "-") {
    let count = 0;
    for (const ch of parts[2]) {
      if (ch >= "0" && ch <= "9") count = count * 10 + Number(ch);
      else {
        const n = count || 1;
        count = 0;
        const side = ch === ch.toUpperCase() ? "sente" : "gote";
        const kind = ch.toUpperCase();
        hand[side][kind] = (hand[side][kind] || 0) + n;
      }
    }
  }
  return { cells, hand, turn: parts[1] === "w" ? "gote" : "sente" };
}

function shogiUsiToIdx(sq) {
  if (!sq || sq.length < 2) return -1;
  const f = Number(sq[0]);
  const r = "abcdefghi".indexOf(sq[1]);
  if (!(f >= 1 && f <= 9 && r >= 0)) return -1;
  return r * 9 + (9 - f);
}

function shogiBoard(r, tap, previousSfen, selected, legalMoves) {
  const parsed = parseShogiSfen(r.sfen);
  const prevParsed = previousSfen ? parseShogiSfen(previousSfen) : null;
  const wrap = el("div", "shogi-wrap");
  const over = ended("shogi", r);
  const targets = new Set();
  const origins = new Set();

  if (Array.isArray(legalMoves)) {
    for (const m of legalMoves) {
      if (m[1] === "*") {
        origins.add(m.slice(0, 2));
        if (selected?.kind === "drop" && selected.piece === m[0]) {
          targets.add(shogiUsiToIdx(m.slice(2, 4)));
        }
      } else {
        const fromIdx = shogiUsiToIdx(m.slice(0, 2));
        origins.add(fromIdx);
        if (selected?.kind === "sq" && selected.sq === fromIdx) {
          targets.add(shogiUsiToIdx(m.slice(2, 4)));
        }
      }
    }
  }

  const renderHand = (handOwner) => {
    const bar = el("div", "shogi-hand " + handOwner);
    bar.append(el("small", "", handOwner === "gote" ? "Gote hand" : "Sente hand"));
    let any = false;
    for (const kind of SHOGI_HAND_ORDER) {
      const count = parsed.hand[handOwner][kind] || 0;
      if (!count) continue;
      any = true;
      const canDrop = tap && !over && r.turn === handOwner && origins.has(kind + "*");
      const btn = el(canDrop ? "button" : "span", "shogi-hand-piece");
      btn.textContent = SHOGI_KANJI[kind] + (count > 1 ? "×" + count : "");
      if (canDrop) {
        btn.type = "button";
        btn.setAttribute("aria-pressed", String(selected?.kind === "drop" && selected.piece === kind));
        btn.onclick = () => tap({ kind:"drop", piece: kind });
      }
      bar.append(btn);
    }
    if (!any) bar.append(el("span", "shogi-hand-empty", "—"));
    return bar;
  };

  wrap.append(renderHand("gote"));
  const grid = el("div", "tabletop shogi");
  for (let i = 0; i < 81; i++) {
    const cell = el(tap ? "button" : "span", "sq");
    const piece = parsed.cells[i];
    if (tap) {
      cell.type = "button";
      cell.dataset.square = i;
      const label = pointCommand("shogi", i) + (piece ? ", " + piece.side + " " + (piece.promoted ? "+" : "") + piece.kind : ", empty");
      cell.setAttribute("aria-label", label);
      cell.disabled = over;
      cell.onclick = () => tap({ kind:"sq", sq: i });
      const activeChoice = selected ? targets.has(i) : origins.has(i);
      if (activeChoice) cell.classList.add("choice");
      if (selected?.kind === "sq" && selected.sq === i) cell.setAttribute("aria-pressed", "true");
      if (prevParsed && JSON.stringify(prevParsed.cells[i]) !== JSON.stringify(piece)) cell.classList.add("changed");
    }
    if (piece) {
      const key = (piece.promoted ? "+" : "") + piece.kind;
      const glyphChar = piece.kind === "K" && piece.side === "sente" ? "玉" : (SHOGI_KANJI[key] || piece.kind);
      const token = el("span", "shogi-piece " + piece.side + (piece.promoted ? " promoted" : ""), glyphChar);
      cell.append(token);
    }
    grid.append(cell);
  }
  wrap.append(grid, renderHand("sente"));
  return wrap;
}

export function winningFour(board) {
  for (let i=0;i<42;i++) {
    if(board[i]!=="X" && board[i]!=="O") continue;
    for (const step of [1,7,6,8]) {
      if ((step===1 || step===8) && i%7>3 || step===6 && i%7<3) continue;
      const run=[i,i+step,i+2*step,i+3*step];
      if(run.every(j=>board[j]===board[i])) return run;
    }
  }
  return [];
}

function pits(r,tap) {
  const tray=el("div","tabletop cups");
  const make=(index,owner)=>{
    const count=r.pits[index], bank=index%7===6;
    const pit=el(tap && !bank?"button":"span","cup"+(bank?" bank":""));
    const number=index%7+1;
    const label=describe("mancala",owner)+(bank?" store":" pit "+number)+", "+count+" seeds";
    if(tap && !bank) {
      pit.dataset.square=index;
      pit.setAttribute("aria-label",label);
      pit.disabled=owner!==r.turn || !count || !!r.winner;
      pit.onclick=()=>tap(index);
    }
    const seeds=el("span","seeds");
    for(let i=0;i<Math.min(8,count);i++) seeds.append(el("i","seed"));
    pit.append(el("b","",count),seeds);
    if(!bank) pit.append(el("small","",number));
    return pit;
  };
  for (const i of [12,11,10,9,8,7]) tray.append(make(i,"O"));
  const stores=el("div","banks");
  stores.append(make(13,"O"),el("strong","","North ←  ·  → South"),make(6,"X"));
  tray.append(stores);
  for (let i=0;i<6;i++) tray.append(make(i,"X"));
  return tray;
}

function board(id,r,model,tap,previous,shogiState) {
  if(id==="mancala") return pits(r,tap);
  if(id==="shogi") return shogiBoard(r,tap,previous,shogiState?.selected,r.legal_moves);
  const n=id==="go"?9:id==="connect-four"?7:8;
  const grid=el("div","tabletop "+id);
  const choices=new Set(r.choices);
  const win=id==="connect-four" ? winningFour(r.board):[];
  for (let i=0;i<r.board.length;i++) {
    const x=i%n, y=Math.floor(i/n), mark=r.board[i];
    const cell=el(tap?"button":"span","sq"+((x+y)%2?" dark":""));
    const empty="-. ".includes(mark);
    const name=id==="connect-four"?"Column "+(x+1)+", row "+(y+1):coord(i,n);
    if(tap) {
      cell.dataset.square=i;
      cell.setAttribute("aria-label",name+", "+describe(id,mark)+(choices.has(i)?", playable":""));
      cell.disabled=ended(id,r) || !!model.promo;
      cell.onclick=()=>tap(i);
      if(paired(id)) {
        if(model.cursor===i) cell.classList.add("cursor");
        if(model.selected && model.sel===i) cell.setAttribute("aria-pressed","true");
      }
      if(choices.has(i)) cell.classList.add("choice");
      if(previous && mark!==previous[i]) cell.classList.add("changed");
      if(win.includes(i)) cell.classList.add("won");
    }
    if (!empty) cell.append(stone(id,mark));
    if(id==="go" && empty && [20,24,40,56,60].includes(i)) cell.append(el("i","hoshi"));
    grid.append(cell);
  }
  return grid;
}
export function renderPreview(id,r) {
  const preview=board(id,r,{});
  preview.setAttribute("aria-hidden","true");
  return preview;
}

export const boardHints = {
  chess:"Tap a marked piece and then its destination. To castle, move the king two squares. Choose Computer difficulty or Two players below.",
  checkers:"Tap a marked piece, then its landing. Jumps are compulsory. Continue from the same piece until the chain ends.",
  shogi:"Tap a piece or captured hand piece, then tap a highlighted square to move or drop.",
  go:"Black starts. Tap an intersection to place a stone. Surround groups to capture. Two passes finish the game. White gets 7 extra points.",
  reversi:"Tap a dot to flank the other color. All enclosed lines flip. The game skips a side that cannot move.",
  "connect-four":"Tap a column to drop a disc. Connect four across, down or diagonally to win.",
  mancala:"Select a pit on your side to sow. End in your store to play again. Finish in an empty pit on your side to capture the seeds opposite.",
};

function status(id,r,m) {
  if(ended(id,r)) {
    const summary=r.app_result?.summary || "Game over";
    if(!paired(id) && id!=="shogi" && (r.winner==="X" || r.winner==="O") && summary.startsWith(r.winner+" wins ")) {
      return describe(id,r.winner)+summary.slice(1);
    }
    return summary;
  }
  if(id==="shogi") {
    return (r.turn==="sente" ? "Sente (☗)" : "Gote (☖)") + (r.check ? " · Check!" : " to move");
  }
  if(paired(id)) {
    const applies = m.promo ? "Promote your pawn" : m.chain ? "Continue the jump" :
      m.selected ? "Choose a landing" : r.check ? "In check" : "Select a piece";
    return r.turn[0].toUpperCase()+r.turn.slice(1)+" · "+r[r.turn+"_player"]+" · "+applies;
  }
  const name=describe(id,side(r));
  if(id==="mancala") return name+" to sow";
  if(id==="go") return name+" to play"+(r.passes?" · One pass":"");
  return name+" to play";
}

function isAiTurn(id,r) {
  if (id==="chess" || id==="checkers") return r.turn==="black";
  if (id==="shogi") return r.turn==="gote";
  return side(r)==="O";
}

// These single-guest games keep round, mode and win totals in their
// native next operation. Generic player restart is intentionally separate.
export function endBoardAction(id,r) {
  if(id==="connect-four") return {label:(r.x_wins??0)>=3||(r.o_wins??0)>=3?"Next match":"Next round",command:"next"};
  if(["go","reversi","mancala"].includes(id)) return {label:"Next round",command:"next"};
  if(id==="shogi") return {label:"Play again",command:"restart"};
  return {label:"Play again",command:null};
}

export function createTable({id,surface,current,instantiate,send,selectPlayer,player,repaint,restart}) {
  const pairedGame=paired(id);
  let mode="shared", previous, job, message="";
  let shogiSelection=null, shogiPromo=null;
  const busy = ()=>Boolean(job);
  function cancel() {
    if(job) clearTimeout(job.timer);
    job=null;
  }
  function ensureAiSeat(active,nextMode) {
    if(!pairedGame || !active || typeof active.sendHostEvent!=="function") return;
    const model=JSON.parse(active.snapshot());
    if(nextMode==="shared") {
      if(model.black_pid===2) {
        try { active.sendHostEvent({cap:"players",event:"left",participant:{id:2,name:"Computer"}}); } catch {}
      }
      selectPlayer(1);
    } else if(!model.black_pid) {
      try { active.sendHostEvent({cap:"players",event:"joined",participant:{id:2,name:"Computer · "+nextMode}}); } catch {}
    }
  }
  function play(command) {
    if(busy()) return;
    const before=current().snapshot();
    message="";
    send(command);
    if(current().snapshot()===before && !ended(id,current().records())) {
      message=id==="go" ? "That intersection is occupied or the move is illegal." : "Choose a marked move.";
      const note=surface.querySelector(".board-feedback");
      if (note) note.textContent=message;
    }
    surface.focus({preventScroll:true});
  }
  function think(r,active) {
    // Mancala owns its native CPU. A host bot must never make a second move.
    if ((id==="mancala" && r.mode==="cpu") || !opponent(id) || mode==="shared" || !isAiTurn(id,r) || ended(id,r)) {
      cancel();
      return;
    }
    if(job?.app===active && job.state===active.snapshot()) return;
    cancel();
    const token={app:active,state:active.snapshot()};
    job=token;
    const cancelled=()=>job!==token || current()!==active || token.state!==active.snapshot();
    token.timer=setTimeout(async()=>{
      try {
        if(cancelled()) return;
        const scratch=await instantiate();
        const command=await chooseMove(id,scratch,token.state,mode,cancelled,r);
        if(cancelled()) return;
        if(!command) throw new Error("No move");
        job=null;
        message="";
        // A separate seat change repaints Black's turn, which immediately
        // schedules another job and blocks this move. Claim and play together.
        send(command,false,pairedGame ? 2 : undefined);
        if(pairedGame && ended(id,current().records())) selectPlayer(1);
      } catch {
        if(cancelled()) return;
        job=null;
        mode="shared";
        ensureAiSeat(current(),"shared");
        message="Computer unavailable. Continue with two players.";
        repaint();
      }
    },310);
  }

  function handleShogiTap(action,r) {
    const legal = Array.isArray(r.legal_moves) ? r.legal_moves : [];
    shogiPromo = null;
    if (action.kind === "drop") {
      shogiSelection = (shogiSelection?.kind === "drop" && shogiSelection.piece === action.piece) ? null : action;
      repaint();
      return;
    }
    const targetSq = pointCommand("shogi", action.sq);
    if (shogiSelection?.kind === "drop") {
      const cmd = shogiSelection.piece + "*" + targetSq;
      if (legal.includes(cmd)) {
        shogiSelection = null;
        play(cmd);
        return;
      }
    }
    if (shogiSelection?.kind === "sq") {
      const fromSq = pointCommand("shogi", shogiSelection.sq);
      const base = fromSq + targetSq;
      const plain = legal.includes(base);
      const promo = legal.includes(base + "+");
      if (plain && promo) {
        shogiPromo = { base };
        repaint();
        return;
      }
      if (promo) {
        shogiSelection = null;
        play(base + "+");
        return;
      }
      if (plain) {
        shogiSelection = null;
        play(base);
        return;
      }
    }
    if (legal.some(m => m[1] !== "*" && m.startsWith(targetSq))) {
      shogiSelection = { kind:"sq", sq: action.sq };
    } else {
      shogiSelection = null;
    }
    repaint();
  }

  function draw() {
    const active=current(), r=active.records();
    const model=pairedGame ? JSON.parse(active.snapshot()) : {};
    const over=ended(id,r);
    think(r,active);
    const body=el("div","board-session");
    const header=el("div","board-heading");
    const heading=el("strong","",busy()?"Computer is thinking…":status(id,r,model));
    heading.setAttribute("role","status");
    header.append(heading,el("small","","Move "+(id==="shogi" ? (r.moves?.length ?? 0) : (r.plies??r.plays??0))));
    body.append(header);
    function tap(i) {
      if(busy()) return;
      if(id==="shogi") { handleShogiTap(i,r); return; }
      if(pairedGame && model[r.turn+"_pid"]!==player()) {
        const next=model[r.turn+"_pid"];
        if(!next || next>4) return;
        selectPlayer(next);
      }
      play(pointCommand(id,i,model));
    }
    const grid=board(id,r,model,tap,previous,{ selected: shogiSelection });
    grid.classList.add("midway-scene");
    previous=id==="shogi" ? r.sfen : r.board;
    if(busy()) grid.inert=true;
    body.append(grid);
    const note=el("div","board-feedback",message);
    note.setAttribute("aria-live","polite");
    if(!message && id==="reversi") note.textContent=
      "Black "+(r.board.split("X").length-1)+"  ·  White "+(r.board.split("O").length-1);
    if(!message && pairedGame && !over) {
      const other=id==="chess"?"White":"Red";
      const blackSeat=r.black_player && r.black_player!=="AI" ? r.black_player : "Open";
      note.textContent=mode==="shared"
        ? other+" · "+(r.white_player??r.red_player)+"     Black · "+blackSeat
        : "You · "+other+"     Computer · Black";
    }
    body.append(note);
    const actions=el("div","board-actions");
    function add(label,callback) {
      const b=el("button","",label);
      b.type="button";
      b.onclick=callback;
      actions.append(b);
      return b;
    }
    if(over) {
      const next=endBoardAction(id,r);
      add(next.label,()=>next.command ? play(next.command) : (restart ? restart() : location.reload())).classList.add("primary");
    }
    else if(shogiPromo) {
      const base = shogiPromo.base;
      add("Promote (+)",()=>{ shogiSelection=null; shogiPromo=null; play(base+"+"); }).classList.add("primary");
      add("Keep unpromoted",()=>{ shogiSelection=null; shogiPromo=null; play(base); });
      add("Cancel",()=>{ shogiPromo=null; repaint(); });
    } else if(model.promo) {
      ["Queen","Rook","Bishop","Knight"].forEach((name,i)=>{
        add(name,()=>play("d".repeat((i+4-model.promo_choice)%4)+" ")).setAttribute("aria-pressed",String(i===model.promo_choice));
      });
    } else if(pairedGame && mode==="shared") {
      const first=model.white_pid??model.red_pid;
      if(first===1 && !model.black_pid && !r.plies) {
        add("Play both sides (2P)",()=>{selectPlayer(2);selectPlayer(1);});
      } else if (model[r.turn+"_pid"] && model[r.turn+"_pid"]!==player()) {
        add("Play as "+r[r.turn+"_player"],()=>selectPlayer(model[r.turn+"_pid"]));
      }
    }
    if(id==="connect-four" && !over && r.plays===0) add("Reset round",()=>play("reset"));
    if(!over && opponent(id)) {
      const menu=el("select","board-mode");
      menu.setAttribute("aria-label","Opponent");
      const native=id==="mancala";
      const choices=[["shared","Two players"],["easy","Computer · Easy"],["tactical","Computer · Tactical"],["club","Computer · Club"],["master","Computer · Master"]];
      if(native) choices.unshift(["native","Computer · Native (progressive)"]);
      for (const [value,label] of choices) {
        const option=new Option(label,value);
        // The native guest only accepts CPU/duo selection before a move.
        if(native && value==="native" && r.plays>0 && r.mode!=="cpu") option.disabled=true;
        menu.add(option);
      }
      menu.value=native && r.mode==="cpu" ? "native" : mode;
      menu.disabled=native && r.mode==="cpu" && r.plays>0;
      menu.onchange=()=>{
        cancel();
        const selected=menu.value;
        message="";
        if(native) {
          const previous=current().records();
          const nativeCpu=selected==="native";
          // Native CPU is saved inside the guest; shell opponent remains
          // shared (= no additional host bot), preserving old save schema.
          if((previous.mode==="cpu")!==nativeCpu && previous.plays!==0) { repaint(); return; }
          mode=nativeCpu?"shared":selected;
          if((previous.mode==="cpu")!==nativeCpu) play(nativeCpu?"cpu":"duo");
        } else mode=selected;
        ensureAiSeat(current(),mode);
        repaint();
      };
      actions.append(menu);
    }
    body.append(actions);
    surface.replaceChildren(body);
  }
  function restoreMode(value) {
    cancel();
    mode=opponent(id) && ["easy","tactical","club","master"].includes(value) ? value : "shared";
    shogiSelection=null;
    shogiPromo=null;
    previous=undefined;
    message="";
  }
  return {draw,busy,cancel,restoreMode,sync:()=>think(current().records(),current()),mode:()=>opponent(id)?(id==="mancala" && current().records().mode==="cpu"?"shared":mode):undefined};
}
