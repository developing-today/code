// Usage: node pkgs/id/apps/akari-lightup/test-web.mjs after building the web target.
// Oracle: an independent JavaScript port of the seeded walls, bulb lighting,
// wall numbers and the unique-answer solver must match the browser WASM walls,
// light, glare, messages and hash after every command; placing the hidden
// bulbs must win; and the public records must never reveal the answer.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { WebWasmApp } from "../../examples/roc-web-wasm/web/runtime.mjs";

if (process.argv.length !== 2) throw new Error("Unexpected argument");
const bytes = await readFile(new URL("./web/akari-lightup-web.wasm", import.meta.url));

// --- reference generator and solver ---
const N = 7, CELLS = 49;
const xs = s => { if (s === 0n) s = 88172645463325252n; const M=(1n<<64n)-1n; let a = s ^ ((s << 13n) & M); let b = a ^ (a >> 7n); return b ^ ((b << 17n) & M); };
const nbrs = c => { const x=c%N, y=Math.floor(c/N), o=[]; if (x<N-1) o.push(c+1); if (y<N-1) o.push(c+N); if (x>0) o.push(c-1); if (y>0) o.push(c-N); return o; };
// cells seen from c along the four rays until a wall (right, down, left, up)
function rays(black, c){ const out=[]; for (const [dx,dy] of [[1,0],[0,1],[-1,0],[0,-1]]){ let x=c%N+dx, y=Math.floor(c/N)+dy; while (x>=0&&y>=0&&x<N&&y<N&&!black[y*N+x]){ out.push(y*N+x); x+=dx; y+=dy; } } return out; }
function generate(puzzle){
  let r = BigInt.asUintN(64, BigInt(puzzle)) ^ 7046029254386353131n;
  // walls: each cell black with chance 1 in 4, mirrored for symmetry
  const black = Array(CELLS).fill(false);
  for (let c = 0; c <= 24; c++) { r = xs(r); if (r % 4n === 0n) { black[c] = true; black[48 - c] = true; } }
  // bulbs: walk the white cells in a shuffled order, lighting each dark one
  const order = []; for (let c=0;c<CELLS;c++) order.push(c);
  for (let i = CELLS - 1; i > 0; i--) { r = xs(r); const j = Number(r % BigInt(i + 1)); [order[i], order[j]] = [order[j], order[i]]; }
  const bulb = Array(CELLS).fill(false), lit = Array(CELLS).fill(false);
  for (const c of order) { if (black[c] || lit[c]) continue; bulb[c] = true; lit[c] = true; for (const k of rays(black, c)) lit[k] = true; }
  // every wall shows its count of neighbouring bulbs
  const clue = black.map((b, c) => b ? nbrs(c).filter(n => bulb[n]).length : -1);
  return { black, clue, bulb };
}
// count solutions up to two: decide white cells in index order, bulb first
function solutionCount(g){
  const white=[]; for(let c=0;c<CELLS;c++) if(!g.black[c]) white.push(c);
  const R = Array.from({length:CELLS},(_,c)=>g.black[c]?[]:rays(g.black,c));
  const feasible = (st, i) => {
    for(let c=0;c<CELLS;c++) if(g.black[c]){ const ns=nbrs(c).filter(x=>!g.black[x]); const b=ns.filter(x=>st[x]===1).length, u=ns.filter(x=>st[x]===0).length; if(b>g.clue[c]||b+u<g.clue[c]) return false; }
    for(let k=0;k<i;k++){ const c=white[k]; if(st[c]===2 && !R[c].some(x=>st[x]!==2)) return false; }
    return true;
  };
  function from(st, i, found){
    if (found >= 2) return found;
    if (i === white.length) return found + 1;
    const c = white[i];
    let withBulb = found;
    if (!R[c].some(x=>st[x]===1)) { const s1=st.slice(); s1[c]=1; if (feasible(s1,i+1)) withBulb = from(s1,i+1,found); }
    const s2=st.slice(); s2[c]=2;
    return feasible(s2,i+1) ? from(s2,i+1,withBulb) : withBulb;
  }
  return from(Array(CELLS).fill(0), 0, 0);
}
function uniquePuzzle(puzzle){ let p = BigInt.asUintN(64, BigInt(puzzle)); for (let k=0;;k++){ const g=generate(p); if (k>=39 || solutionCount(g)===1) return { ...g, number: p }; p = xs(p); } }

// --- reference game (lockstep port of game/Game.roc) ---
const cellName = c => String.fromCharCode(65 + Math.floor(c / N)) + (c % N + 1);
const INTRO = "Light every white cell: bulbs shine along rows and columns to the walls, never on another bulb, and each wall's number counts its bulbs.";
function puzzleModel(seed, wanted, level) {
  const g = uniquePuzzle(wanted);
  const firstWhite = Array.from({length:CELLS},(_,c)=>c).find(c=>!g.black[c]) ?? 0;
  return { seed: BigInt(seed), puzzle: g.number, g, marks: Array(CELLS).fill(0), undo: [], moves: 0, won: false, lost: false, level, cursor: firstWhite, message: INTRO, history: [] };
}
const init = seed => puzzleModel(seed, seed, 1);
const R = m => (m._r ??= Array.from({ length: CELLS }, (_, c) => (m.g.black[c] ? [] : rays(m.g.black, c))));
const isWall=(m,c)=>m.g.black[c], markAt=(m,c)=>m.marks[c], isBulb=(m,c)=>m.marks[c]===1;
const isLit=(m,c)=>!isWall(m,c)&&(isBulb(m,c)||R(m)[c].some(k=>isBulb(m,k)));
const glares=(m,c)=>isBulb(m,c)&&R(m)[c].some(k=>isBulb(m,k));
const whiteCount=m=>m.g.black.filter(b=>!b).length;
const litCount=m=>Array.from({length:CELLS},(_,c)=>c).filter(c=>isLit(m,c)).length;
const glareCount=m=>Array.from({length:CELLS},(_,c)=>c).filter(c=>glares(m,c)).length;
const wallCells=m=>Array.from({length:CELLS},(_,c)=>c).filter(c=>isWall(m,c));
const wallBulbs=(m,c)=>nbrs(c).filter(n=>isBulb(m,n)).length;
const wallsRight=m=>wallCells(m).filter(c=>wallBulbs(m,c)===m.g.clue[c]).length;
const solved=m=>litCount(m)===whiteCount(m)&&glareCount(m)===0&&wallsRight(m)===wallCells(m).length;
const par=m=>m.g.bulb.filter(b=>b).length+4;
const budget=m=>par(m)+(m.level>=7?6:20-m.level*2);
const movesLeft=m=>m.moves<budget(m)?budget(m)-m.moves:0;
const overfull=m=>wallCells(m).filter(c=>wallBulbs(m,c)>m.g.clue[c]);
const starved=m=>wallCells(m).filter(c=>wallBulbs(m,c)+nbrs(c).filter(n=>!isWall(m,n)&&markAt(m,n)===0).length<m.g.clue[c]);
const stranded=m=>Array.from({length:CELLS},(_,c)=>c).filter(c=>!isWall(m,c)&&!isLit(m,c)&&markAt(m,c)!==0&&R(m)[c].every(k=>markAt(m,k)!==0));
function dangerReasons(m){
  const out=[];
  if(glareCount(m)>0) out.push(`${glareCount(m)} bulb(s) shining on another bulb (!)`);
  for(const c of overfull(m)) out.push(`wall ${cellName(c)} has ${wallBulbs(m,c)} bulbs, clue ${m.g.clue[c]}`);
  for(const c of starved(m)) out.push(`wall ${cellName(c)} can no longer reach clue ${m.g.clue[c]}`);
  for(const c of stranded(m)) out.push(`${cellName(c)} is dark with nowhere left to light it from`);
  if(!m.won&&!m.lost&&movesLeft(m)<=3) out.push(`only ${movesLeft(m)} move(s) left`);
  return out;
}
function cellDesc(m,c){
  if(isWall(m,c)) return `a wall, clue ${m.g.clue[c]} (${wallBulbs(m,c)} bulb(s) touching)`;
  if(markAt(m,c)===1&&glares(m,c)) return "a bulb shining on another bulb";
  if(markAt(m,c)===1) return "a bulb";
  if(markAt(m,c)===2) return `marked no-bulb${isLit(m,c)?", lit":", dark"}`;
  return isLit(m,c)?"empty and lit":"empty and dark";
}
const WORDS=["clear","bulb","mark"];
const markCode=w=>WORDS.indexOf(w); // -1 for other; Roc uses 3, equivalent checks below use <=2&&>=0
function parseCell(w){ if(w.length!==2) return -1; const r=w.charCodeAt(0)-97,c=w.charCodeAt(1)-49; return r>=0&&r<N&&c>=0&&c<N?r*N+c:-1; }
function hintCell(m){ const w=Array.from({length:CELLS},(_,c)=>c).filter(c=>!isWall(m,c)&&isBulb(m,c)!==m.g.bulb[c]); return w.length?w[0]:-1; }
function hintedCells(m){
  const fresh=()=>({marks:Array(CELLS).fill(0),undo:[],moves:0,hinted:[]});
  let acc=fresh();
  for(const entry of m.history){
    if(entry==="new"||entry==="next"||entry==="skip") acc=fresh();
    else if(entry==="reset") acc={...fresh(),hinted:acc.hinted};
    else if(entry==="hint"){
      const wrong=Array.from({length:CELLS},(_,c)=>c).filter(c=>!isWall(m,c)&&(acc.marks[c]===1)!==m.g.bulb[c]);
      const cell=wrong.length?wrong[0]:-1;
      if(cell!==-1&&!acc.hinted.includes(cell)&&acc.hinted.length<3) acc={...acc,hinted:[...acc.hinted,cell],moves:acc.moves+1};
    } else if(entry==="undo"){
      if(acc.undo.length){ const ch=acc.undo[acc.undo.length-1]; const marks=acc.marks.slice(); marks[ch.cell]=ch.mark;
        acc={...acc,marks,undo:acc.undo.slice(0,-1),moves:acc.moves>0?acc.moves-1:0}; }
    } else {
      const words=entry.toLowerCase().split(" "); const code=markCode(words[0]??""); const cell=parseCell(words[1]??"");
      const old=cell>=0?acc.marks[cell]:0;
      const frozen=acc.moves>budget(m)||(solved({...m,marks:acc.marks})&&acc.moves<=budget(m)&&acc.moves>0);
      if(words.length===2&&code>=0&&code<=2&&cell!==-1&&!isWall(m,cell)&&old!==code&&!frozen){
        const marks=acc.marks.slice(); marks[cell]=code;
        acc={...acc,marks,undo:[...acc.undo,{cell,mark:old}],moves:acc.moves+1};
      }
    }
  }
  return acc.hinted;
}
const skipCount=m=>m.history.filter(e=>e==="skip").length;
function resetCount(m){ let a=0; for(const e of m.history){ if(e==="new"||e==="next"||e==="skip")a=0; else if(e==="reset")a++; } return a; }
function score(m){ const earned=litCount(m)*10+wallsRight(m)*15+(m.won?500+(m.level-1)*100:0);
  const spent=m.moves*2+hintedCells(m).length*50+glareCount(m)*25+skipCount(m)*100;
  return earned>spent?earned-spent:0; }
function grade(m){ if(!m.won) return "-"; const bulbs=m.g.bulb.filter(b=>b).length;
  const spare=m.moves>bulbs?m.moves-bulbs:0;
  const p=spare+hintedCells(m).length*2+resetCount(m)+skipCount(m)*2;
  return p<=1?"S":p<=4?"A":p<=8?"B":p<=12?"C":p<=16?"D":"F"; }
function hintReason(m,cell){
  const name=cellName(cell);
  if(m.g.bulb[cell]){
    const dark=[...R(m)[cell],cell].filter(k=>!isLit(m,k)).length;
    const hungry=nbrs(cell).filter(n=>isWall(m,n)&&wallBulbs(m,n)<m.g.clue[n]);
    const wallNote=hungry.length?`; wall ${cellName(hungry[0])} still needs ${m.g.clue[hungry[0]]-wallBulbs(m,hungry[0])} bulb(s)`:"";
    const markedNote=markAt(m,cell)===2?" (clear its x mark first)":"";
    return `${name} wants a bulb${markedNote} — it would light ${dark} dark cell(s)${wallNote}.`;
  } else if(glares(m,cell)) return `the bulb at ${name} shines on another bulb; the answer leaves ${name} empty.`;
  const over=nbrs(cell).filter(n=>isWall(m,n)&&wallBulbs(m,n)>m.g.clue[n]);
  return over.length?`the bulb at ${name} overfills wall ${cellName(over[0])} (clue ${m.g.clue[over[0]]}); remove it.`
    :`the bulb at ${name} is wrong — no dark cell or wall needs it; the answer leaves ${name} empty.`;
}
const freshAttempt=(m,wanted,level)=>({...puzzleModel(m.seed,wanted,level),history:m.history});
const isFresh=m=>m.moves===0&&m.undo.length===0&&!m.won&&!m.lost&&m.marks.every(x=>x===0)&&hintedCells(m).length===0;
function advance(m){
  if(m.won){ const level=m.level<9?m.level+1:9; const f=freshAttempt(m,xs(m.puzzle),level);
    return {...f,message:`Level ${level} — fresh puzzle, budget ${budget(f)} moves (par ${par(f)}). ${INTRO}`}; }
  if(m.lost){ const level=m.level>1?m.level-1:1; const f=freshAttempt(m,m.puzzle,level);
    return {...f,message:`Retry at level ${level} — same puzzle, budget ${budget(f)} moves (par ${par(f)}).`}; }
  const f=freshAttempt(m,xs(m.puzzle),m.level);
  return {...f,message:`Skipped (-100 score, grade penalty) — fresh puzzle at level ${m.level}, budget ${budget(f)} moves (par ${par(f)}).`};
}
const nextLevel=m=>m.level<9?m.level+1:9;
function setMark(m,cell,mark){
  const old=markAt(m,cell), name=cellName(cell);
  if(m.won) return {...m,cursor:cell,message:`Already solved — Next for level ${nextLevel(m)}, Reset to replay, Undo to reopen.`};
  if(m.lost) return {...m,cursor:cell,message:"Out of moves — Undo to recover, Next to retry easier, Reset to restart."};
  if(isWall(m,cell)) return {...m,cursor:cell,message:`ERROR: ${name} is a wall (clue ${m.g.clue[cell]}) — bulbs and marks go on white cells.`};
  if(old===mark){ const already=mark===1?"already has a bulb":mark===2?"is already marked no-bulb":"is already clear";
    return {...m,cursor:cell,message:`ERROR: ${name} ${already}.`}; }
  const marks=m.marks.slice(); marks[cell]=mark;
  const marked={...m,marks,undo:[...m.undo,{cell,mark:old}],moves:m.moves+1,cursor:cell};
  if(solved(marked)&&marked.moves<=budget(marked)){ const w={...marked,won:true};
    return {...w,message:`Solved in ${marked.moves} moves (par ${par(marked)}) — grade ${grade(w)}, score ${score(w)}. Next deals level ${nextLevel(m)}.`}; }
  if(marked.moves>budget(marked)) return {...marked,lost:true,message:`Out of moves (${marked.moves}/${budget(marked)})${solved(marked)?" — lit, but over budget":""}. Undo to recover, Next to retry this puzzle easier, Reset to restart.`};
  if(mark===1&&glares(marked,cell)) return {...marked,message:`The bulb at ${name} shines on another bulb.`};
  if(mark===1){ const over=nbrs(cell).filter(n=>isWall(marked,n)&&wallBulbs(marked,n)>marked.g.clue[n]);
    if(over.length) return {...marked,message:`Bulb at ${name} — DANGER: wall ${cellName(over[0])} now has ${wallBulbs(marked,over[0])} bulbs, clue ${marked.g.clue[over[0]]}.`};
    return {...marked,message:`Bulb at ${name} — lit ${litCount(marked)}/${whiteCount(marked)}, ${whiteCount(marked)-litCount(marked)} dark left, ${movesLeft(marked)} move(s) left.`}; }
  if(mark===2) return {...marked,message:`${name} is marked as no bulb.`};
  return {...marked,message:`Cleared ${name}.`};
}
function wrappedStep(c,dir){ const x=c%N,y=Math.floor(c/N);
  if(dir===0) return y*N+(x+1<N?x+1:0); if(dir===1) return (y+1<N?y+1:0)*N+x;
  if(dir===2) return y*N+(x>0?x-1:N-1); return (y>0?y-1:N-1)*N+x; }
function statusLine(m){
  if(m.won) return `Status: SOLVED in ${m.moves} moves (par ${par(m)}) — grade ${grade(m)}, score ${score(m)}. Next escalates to level ${nextLevel(m)}, Reset replays, Undo reopens.`;
  if(m.lost) return `Status: OUT OF MOVES (${m.moves}/${budget(m)}) — Undo recovers, Next retries this puzzle easier, Reset restarts.`;
  const d=dangerReasons(m);
  if(!d.length) return `Status: on track — ${whiteCount(m)-litCount(m)} dark, ${wallCells(m).length-wallsRight(m)} wall(s) to fix, ${movesLeft(m)} move(s) left.`;
  return `Status: DANGER — ${d.join("; ")}.`;
}
function hintApply(m){
  if(m.won) return {...m,message:`Already solved — Next for level ${nextLevel(m)}, Reset to replay, Undo to reopen.`};
  if(m.lost) return {...m,message:"Out of moves — Undo to recover, Next to retry easier, Reset to restart."};
  const cell=hintCell(m);
  if(cell===-1) return {...m,message:"Every bulb is right — the board should be solved; check the no-bulb marks."};
  const hinted=hintedCells(m);
  if(!hinted.includes(cell)&&hinted.length>=3) return {...m,message:"ERROR: hint limit reached (3 per puzzle, resets do not refund) — no hint given, nothing charged."};
  if(hinted.includes(cell)) return {...m,cursor:cell,message:`Hint (already paid): ${hintReason(m,cell)}`};
  const charged={...m,cursor:cell,moves:m.moves+1};
  if(charged.moves>budget(charged)) return {...charged,lost:true,message:`Hint (-50, +1 move): ${hintReason(m,cell)} Out of moves (${charged.moves}/${budget(charged)}). Undo to recover, Next to retry this puzzle easier, Reset to restart.`};
  return {...charged,message:`Hint (-50, +1 move, ${3-hinted.length-1} left): ${hintReason(m,cell)}`};
}
function applyCmd(m,cmd){
  switch(cmd.k){
    case "reset": if(isFresh(m)) return {...m,message:`Already a fresh attempt at level ${m.level} — budget ${budget(m)} moves, par ${par(m)}.`};
      { const f=freshAttempt(m,m.puzzle,m.level); return {...f,message:`Restarted this puzzle at level ${m.level} — budget ${budget(f)} moves, par ${par(f)}.`}; }
    case "new": case "next": return advance(m);
    case "set": return setMark(m,cmd.cell,cmd.mark);
    case "toggle": return setMark(m,cmd.cell,isBulb(m,cmd.cell)?0:1);
    case "toggleCursor": return setMark(m,m.cursor,isBulb(m,m.cursor)?0:1);
    case "markCursor": return setMark(m,m.cursor,cmd.mark);
    case "move": { const cell=wrappedStep(m.cursor,cmd.dir); return {...m,cursor:cell,message:`Cursor ${cellName(cell)}: ${cellDesc(m,cell)}.`}; }
    case "cursorTo": return {...m,cursor:cmd.cell,message:`Cursor ${cellName(cmd.cell)}: ${cellDesc(m,cmd.cell)}.`};
    case "undo": if(!m.undo.length) return {...m,message:"ERROR: nothing to undo."};
      { const e=m.undo[m.undo.length-1]; const marks=m.marks.slice(); marks[e.cell]=e.mark;
        const reopened=m.won?" Puzzle reopened.":m.lost?" Back within budget.":"";
        return {...m,marks,undo:m.undo.slice(0,-1),moves:m.moves>0?m.moves-1:0,won:false,lost:false,cursor:e.cell,message:`Undid the change to ${cellName(e.cell)}.${reopened}`}; }
    case "hint": return hintApply(m);
    case "hintRefused": { const cell=hintCell(m);
      if(m.won||m.lost||cell===-1||(!hintedCells(m).includes(cell)&&hintedCells(m).length>=3)) return hintApply(m);
      return {...m,message:"Hints are available — press Hint (-50, +1 move) or type hint."}; }
    case "help": return {...m,message:`Light every white cell within ${budget(m)} moves (par ${par(m)}): bulbs shine to the walls, never on another bulb, each wall's number counts its bulbs. bulb/mark/clear B3, B3 toggles, arrows move the cursor, hint (-50, +1 move, max 3)/undo/next/reset. Win grades S-F: spare moves, hints, resets and skips all count against you.`};
    case "status": return {...m,message:statusLine(m)};
    case "invalid": return {...m,message:"ERROR: not understood — try bulb B3, mark B3, B3, arrows, hint, undo, next, reset, or help."};
    case "silent": return m;
  }
}
const dirWord=d=>["right","down","left","up"][d];
function canonical(m,next,cmd){
  switch(cmd.k){
    case "reset": return "reset";
    case "new": return (m.won||m.lost)?"new":"skip";
    case "next": return (m.won||m.lost)?"next":"skip";
    case "set": return `${WORDS[cmd.mark]} ${cellName(cmd.cell)}`;
    case "toggle": return (m.won||m.lost||isWall(m,cmd.cell))?cellName(cmd.cell):`${WORDS[next.marks[cmd.cell]]} ${cellName(cmd.cell)}`;
    case "toggleCursor": return (m.won||m.lost||isWall(m,m.cursor))?cellName(m.cursor):`${WORDS[next.marks[m.cursor]]} ${cellName(m.cursor)}`;
    case "markCursor": return `${WORDS[cmd.mark]} ${cellName(m.cursor)}`;
    case "move": return dirWord(cmd.dir);
    case "cursorTo": return `cursor ${cellName(cmd.cell)}`;
    case "undo": return "undo";
    case "hint": { const cell=hintCell(m);
      return (m.won||m.lost||cell===-1||(!hintedCells(m).includes(cell)&&hintedCells(m).length>=3))?"hint-refused":"hint"; }
    case "hintRefused": return "hint-refused";
    case "help": return "help";
    case "status": return "status";
    case "invalid": return "invalid";
    case "silent": return "";
  }
}
function directionCode(w){
  if(["right",">","d","east","arrowright"].includes(w)) return 0;
  if(["down","v","s","south","arrowdown"].includes(w)) return 1;
  if(["left","<","a","west","arrowleft"].includes(w)) return 2;
  if(["up","^","w","north","arrowup"].includes(w)) return 3;
  return 4;
}
function event(raw){
  let d; try{ d=JSON.parse(raw); }catch{ return {k:"invalid"}; }
  if(!d||typeof d!=="object") return {k:"invalid"};
  const num=v=>typeof v==="number"&&Number.isInteger(v)&&v>=0;
  if(!(d.type==="pointer"&&d.event==="release"&&d.button==="primary"&&d.is_click===true&&num(d.x)&&num(d.y))) return {k:"silent"};
  const {x,y}=d;
  if(x>=4&&y>=1&&Math.floor((x-4)/2)<N&&y-1<N) return {k:"toggle",cell:(y-1)*N+Math.floor((x-4)/2)};
  return {k:"invalid"};
}
function parse(raw){
  if(Buffer.byteLength(raw)>200) return {k:"invalid"};
  const text=raw.trim().replace(/[A-Z]/g,ch=>ch.toLowerCase());
  const args=text.split(" ").filter(a=>a!=="");
  const first=args[0]??"", second=args[1]??"";
  if(text==="") return {k:"silent"};
  if(text.startsWith("{")) return event(raw);
  if(args.length===2&&markCode(first)>=0&&parseCell(second)!==-1) return {k:"set",cell:parseCell(second),mark:markCode(first)};
  if(args.length===2&&["toggle","select","press"].includes(first)&&parseCell(second)!==-1) return {k:"toggle",cell:parseCell(second)};
  if(args.length===2&&["cursor","go","goto"].includes(first)&&parseCell(second)!==-1) return {k:"cursorTo",cell:parseCell(second)};
  if(args.length===2&&first==="hint") return {k:"invalid"};
  if(args.length!==1) return {k:"invalid"};
  if(["reset","restart","again"].includes(first)) return {k:"reset"};
  if(["new","deal"].includes(first)) return {k:"new"};
  if(["next","skip","continue"].includes(first)) return {k:"next"};
  if(["undo","u","takeback"].includes(first)) return {k:"undo"};
  if(first==="hint") return {k:"hint"};
  if(first==="hint-refused") return {k:"hintRefused"};
  if(["help","?","rules"].includes(first)) return {k:"help"};
  if(["status","score","goal","par"].includes(first)) return {k:"status"};
  if(first==="invalid") return {k:"invalid"};
  if(directionCode(first)<=3) return {k:"move",dir:directionCode(first)};
  if(["toggle","place","bulb","space","enter","press","select"].includes(first)) return {k:"toggleCursor"};
  if(first==="mark"||first==="x") return {k:"markCursor",mark:2};
  if(first==="clear"||first==="erase") return {k:"markCursor",mark:0};
  if(parseCell(first)!==-1) return {k:"toggle",cell:parseCell(first)};
  return {k:"invalid"};
}
const plain=m=>{ const {_r,...rest}=m; return rest; };
const same=(a,b)=>JSON.stringify(plain(a),(k,v)=>typeof v==="bigint"?v.toString():v)===JSON.stringify(plain(b),(k,v)=>typeof v==="bigint"?v.toString():v);
function apply(m,raw){
  const cmd=parse(raw); const next=applyCmd(m,cmd);
  if(same(next,m)) return m;
  const out={...next,history:[...m.history,canonical(m,next,cmd)]}; delete out._r; return out;
}
function cellChar(m,c){ if(isWall(m,c)) return String(m.g.clue[c]); if(isBulb(m,c)) return glares(m,c)?"!":"@";
  if(m.marks[c]===2) return "x"; return isLit(m,c)?"+":"."; }
function gridLines(m){ const head="   "+Array.from({length:N},(_,i)=>" "+(i+1)).join("");
  const rows=Array.from({length:N},(_,r)=>String.fromCharCode(65+r)+"  "+Array.from({length:N},(_,c)=>" "+cellChar(m,r*N+c)).join(""));
  return [head,...rows]; }
function helpLine(m){ const buttons=m.won?"[Next] [Reset] [Undo]":m.lost?"[Undo] [Next] [Reset]":"[<] [^] [v] [>] [Bulb] [Mark] [Clear] [Hint] [Undo] [Next] [Reset]";
  return `bulb B3, mark B3 or clear B3 sets a cell, B3 toggles, arrows/WASD move the cursor, bulb/mark/clear alone act on it, hint, undo, next, reset, help\nButtons: ${buttons}`; }
function view(m){ const st=m.won?"solved":m.lost?"out of moves":"solving";
  const title=`AKARI 7x7  seed=${m.seed}  puzzle ${m.puzzle}  level ${m.level}  ${st}`;
  const goal=`Goal: light all ${whiteCount(m)} white cells, no glare, every wall exact · Par ${par(m)} · Budget ${budget(m)} · Moves left ${movesLeft(m)}`;
  const stats=`Lit ${litCount(m)}/${whiteCount(m)} · Glare ${glareCount(m)} · Walls right ${wallsRight(m)}/${wallCells(m).length} · Moves ${m.moves} · Cursor ${cellName(m.cursor)} · Hints ${hintedCells(m).length}/3 · Skips ${skipCount(m)} · Score ${score(m)}${m.won?` · Grade ${grade(m)}`:""}`;
  return [title,...gridLines(m),goal,stats,statusLine(m),m.message,helpLine(m)].join("\n"); }
function hash(m){ const words=[...m.marks,m.won?1:0];
  return words.reduce((h,w)=>xs(h^BigInt(w)),xs(m.puzzle^6364136223846793005n)); }
function rec(m){ return {
  app_id:"akari-lightup", seed:Number(m.seed), puzzle:m.puzzle.toString(),
  walls:wallCells(m).map(c=>`${cellName(c)} ${m.g.clue[c]}`),
  cells:Array.from({length:CELLS},(_,c)=>cellChar(m,c)).join(""),
  lit:litCount(m), white:whiteCount(m), glare:glareCount(m), walls_right:wallsRight(m),
  moves:m.moves, level:m.level, par:par(m), budget:budget(m), moves_left:movesLeft(m),
  cursor:cellName(m.cursor), hints_used:hintedCells(m).length, hints_left:3-hintedCells(m).length,
  skips:skipCount(m), resets:resetCount(m), grade:grade(m), score:score(m),
  won:m.won, lost:m.lost, message:m.message, board:gridLines(m).join("\n"),
  hash:hash(m).toString(), history_length:m.history.length,
  app_result:{app_id:"akari-lightup",result_kind:"puzzle",players:["player"],
    outcome:m.won?"won":m.lost?"lost":"in_progress",
    summary:`${litCount(m)} of ${whiteCount(m)} cells lit, ${m.moves} moves`},
}; }
let checked=0;
function agree(app,ref,label){
  const got=app.records(), want=rec(ref);
  for(const key of Object.keys(want)) assert.deepEqual(got[key],want[key],`${label}: ${key}`);
  assert.equal(app.view(),view(ref),`${label}: view`);
  assert.ok(!JSON.stringify(got).includes(ref.g.bulb.map(b=>b?"@":".").join("")),`${label}: answer leaked`);
  checked++;
}
async function drive(seed,commands,label){
  const app=await WebWasmApp.instantiate(bytes,BigInt(seed));
  let ref=init(seed); agree(app,ref,`${label} start`);
  for(const cmd of commands){
    const before=app.snapshot(); app.update(1,cmd);
    const next=apply(ref,cmd);
    if(same(next,ref)) assert.equal(app.snapshot(),before,`${label}: silent ${cmd} changed state`);
    ref=next; agree(app,ref,`${label} after ${cmd}`);
  }
  return {app,ref};
}
const click=(x,y)=>JSON.stringify({type:"pointer",event:"release",button:"primary",is_click:true,x,y});
for(const seed of [0,1,7,42,2026]){
  let r=BigInt(seed)+99n; const script=[];
  for(let k=0;k<60;k++){ r=xs(r); const cell=Number(r%49n), kind=Number((r>>16n)%12n);
    const name=cellName(cell).toLowerCase();
    if(kind<3) script.push(`bulb ${name}`);
    else if(kind===3) script.push(`mark ${name}`);
    else if(kind===4) script.push(`clear ${name}`);
    else if(kind===5) script.push(name);
    else if(kind===6) script.push("undo");
    else if(kind===7) script.push(["<","^","v",">","bulb","mark","clear"][Number((r>>24n)%7n)]);
    else if(kind===8) script.push("hint");
    else if(kind===9) script.push(["help","status","FLY","hint b3","go c3"][Number((r>>24n)%5n)]);
    else script.push(click(4+2*(cell%7)+(kind===11?1:0),1+Math.floor(cell/7)));
  }
  script.push("next","hint","reset","hint");
  const {app,ref}=await drive(seed,script,`seed ${seed}`);
  const saved=app.snapshot();
  const resumed=await WebWasmApp.instantiate(bytes,5n);
  resumed.restore(saved);
  assert.equal(resumed.snapshot(),saved,`seed ${seed}: snapshot round trip`);
  assert.equal(resumed.view(),app.view(),`seed ${seed}: restored view`);
  // Reset, then placing only the hidden bulbs wins within budget.
  let cont=ref;
  for(const cmd of ["reset",...cont.g.bulb.map((b,c)=>[b,c]).filter(([b])=>b).map(([,c])=>`bulb ${cellName(c).toLowerCase()}`)]){
    app.update(1,cmd); resumed.update(1,cmd); cont=apply(cont,cmd);
  }
  agree(app,cont,`seed ${seed} solved`);
  assert.equal(app.records().won,true,`seed ${seed}: placing the answer should win`);
  assert.ok(["S","A","B","C","D","F"].includes(app.records().grade),`seed ${seed}: grade`);
  assert.equal(resumed.records().hash,app.records().hash,`seed ${seed}: restored game diverged`);
  const marksBefore=app.records().cells;
  app.update(1,"mark b3"); cont=apply(cont,"mark b3");
  assert.equal(app.records().cells,marksBefore,`seed ${seed}: solved grid must refuse edits`);
  agree(app,cont,`seed ${seed} refused edit`);
  app.update(1,"undo"); cont=apply(cont,"undo");
  assert.equal(app.records().won,false,`seed ${seed}: undo reopens`);
  agree(app,cont,`seed ${seed} reopened`);
  // Next after re-solving escalates a level.
  for(const cmd of [...cont.g.bulb.map((b,c)=>[b,c]).filter(([b,c])=>b&&cont.marks[c]!==1).map(([,c])=>`bulb ${cellName(c).toLowerCase()}`),"next"]){
    app.update(1,cmd); cont=apply(cont,cmd);
  }
  agree(app,cont,`seed ${seed} escalated`);
}
await drive(3,["new","bulb a1","new","b2","reset","mark c3","hint","reset","hint","skip"],"new and reset");
// Junk is loud (ERROR) and changes no marks or moves; silence stays silent.
{
  const app=await WebWasmApp.instantiate(bytes,0n); let ref=init(0);
  for(const bad of ["h1","a8","a2","bulb a2","clear a1","lamp a1","bulb a1 b1","undo","fly","hint b3",click(3,1),click(40,1),click(4,9),click(4,0)]){
    const cells=app.records().cells, moves=app.records().moves;
    app.update(1,bad); ref=apply(ref,bad);
    assert.equal(app.records().cells,cells,`junk changed cells: ${bad}`);
    assert.equal(app.records().moves,moves,`junk changed moves: ${bad}`);
    agree(app,ref,`junk ${bad}`);
  }
  for(const quiet of ["",JSON.stringify({type:"pointer",event:"press",button:"primary",is_click:false,x:6,y:3})]){
    const before=app.snapshot(); app.update(1,quiet);
    assert.equal(app.snapshot(),before,`silent input changed state: ${quiet}`);
  }
  assert.ok(app.view().includes("Buttons: [<] [^] [v] [>] [Bulb] [Mark] [Clear] [Hint] [Undo] [Next] [Reset]"));
}
console.log(`Akari Light Up web WASM matched the reference after ${checked} checks across 5 seeds`);
