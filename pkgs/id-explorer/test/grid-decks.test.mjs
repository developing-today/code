import test from "node:test";
import assert from "node:assert/strict";
import {arcadeGrid,arcadeTap} from "../player/club/grid-canvas.mjs";
import {commandPad,commands} from "../player/commands.mjs";

test("guest command oracle • one move per arrow, WASD or pad tap",()=>{
  for(const id of ["tunnel-digger","chomper-maze"]){
    for(const [key,arrow] of [["w","ArrowUp"],["s","ArrowDown"],["a","ArrowLeft"],["d","ArrowRight"]]){
      assert.deepEqual(commands(id,arrow),[key]);
      assert.deepEqual(commands(id,key.toUpperCase()),[key]);
    }
    for(const [key] of commandPad(id).keys)assert.deepEqual(commands(id,key),[key]);
  }
  assert.deepEqual(commands("tunnel-digger"," "),["pump"]);
  assert.deepEqual(commands("chomper-maze"," "),["wait"]);
});

test("board oracle • preserve river symbols and open soil lanes, map clicks to a single step",()=>{
  for(const [id,w,h,token,hero] of [["river-crossing",11,9,"~","Y"],["tunnel-digger",16,12," ","@"],["chomper-maze",7,7,".","@"]]){
    const rows=Array(h).fill(token.repeat(w));
    rows[0]=hero+rows[0].slice(1);
    const view=(id==="chomper-maze"?"Hud\nScore\n":"Hud\n")+rows.join("\n");
    const board=arcadeGrid(id,view);
    assert.deepEqual(board.hero,[0,0]);
    assert.equal(board.rows.at(-1).join(""),rows.at(-1));
    assert.equal(arcadeTap(id,board.hero,1,0),"d");
    assert.equal(arcadeTap(id,board.hero,1,5),"s");
    assert.equal(arcadeGrid(id,"help"),null);
  }
  assert.equal(arcadeTap("tunnel-digger",[2,3],2,3),"pump");
});
