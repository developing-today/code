// Loaded by player-browser.mjs after the browser release is staged on Fleet.
// Coordinates refer to the original 480 × 288 artwork. The test uses real
// touch events, so CSS letterboxing, focus and DPR are part of the path.
import assert from "node:assert/strict";

export async function checkChecker(page,base) {
  const board=page.locator("canvas.atlas-art.midway-scene");
  const records=async()=>JSON.parse(await page.textContent("#records"));
  async function launch(id) {
    await page.goto(base+"?app="+id);
    await page.waitForSelector('body[data-state="ready"]');
    // The guided surface and this canvas share one Roc position.
    if (await page.isVisible("#board-style")) await page.tap("#board-style");
    await board.waitFor({state:"visible"});
    assert.equal((await records()).app_result.app_id,id);
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),id+" viewport");
  }
  async function tap(x,y) {
    const position=await board.evaluate((el,[x,y])=>{
      const r=el.getBoundingClientRect();
      const scale=Math.min(r.width/480,r.height/288);
      return {x:r.width/2+(x-240)*scale,y:r.height/2+(y-144)*scale};
    },[x,y]);
    await board.tap({position});
    assert.equal(await page.getAttribute("body","data-state"),"ready");
    return records();
  }

  // Oracle: completing a legal opening move also plays exactly one AI ply.
  function checkChessReply(state) {
    assert.equal(state.plies,2);
    assert.equal(state.turn,"white");
    assert.equal(state.black_player,"AI");
    assert.equal(state.board[52],".");
    assert.equal(state.board[36],"P");
    assert.notEqual(state.board.slice(0,16),"rnbqkbnrpppppppp");
  }
  await launch("chess");
  assert.equal((await tap(256,224)).plies,0);
  checkChessReply(await tap(256,160));
  await launch("chess");
  await page.fill("#command","e2e4");
  await page.press("#command","Enter");
  checkChessReply(await records());
  await launch("checkers");
  assert.equal((await tap(128,192)).plies,0);
  const checkers=await tap(160,160);
  assert.equal(checkers.turn,"red");
  assert.equal(checkers.black_player,"AI");
  assert.equal(checkers.plies,2);
  assert.equal(checkers.board[40],".");
  assert.equal(checkers.board[33],"o");

  // Oracle: exact winning positions, including gravity and alternating turns.
  await launch("tic-tac-toe");
  for(const i of [0,3,1,4,2]) await tap(154+i%3*86,58+Math.floor(i/3)*86);
  const three=await records();
  assert.equal(three.board,"XXXOO----");
  assert.equal(three.winner,"X");
  await launch("connect-four");
  for(const col of [0,0,1,1,2,2,3]) await tap(123+39*col,96);
  const four=await records();
  assert.equal(four.board,"----------------------------OOO----XXXX---");
  assert.equal(four.winner,"X");

  // Oracle: opening at 23 flips 33 in Reversi. Two passes end Go.
  await launch("reversi");
  const flip=await tap(224,96);
  assert.equal(flip.turn,"O");
  assert.equal(flip.board[19],"X");
  assert.equal(flip.board[27],"X");
  assert.equal(flip.board.split("X").length-1,4);
  await launch("go");
  const centre=await tap(240,144);
  assert.equal(centre.board[40],"X");
  assert.equal(centre.turn,"O");
  assert.equal((await tap(432,226)).passes,1);
  const go=await tap(46,226);
  assert.equal(go.passes,2);
  assert.equal(go.turn,"-");
  assert.equal(go.winner,"X");

  // Oracle: pit three lands in X's store, and an extra turn follows.
  await launch("mancala");
  const extra=await tap(208,193);
  assert.deepEqual(extra.pits,[4,4,0,5,5,5,1,4,4,4,4,4,4,0]);
  assert.equal(extra.turn,"X");
  assert.equal((await tap(82,193)).turn,"O");
  assert.equal((await tap(397,90)).pits[7],0);

  // Oracle: make a move offered by the guest for the actual roll.
  await launch("backgammon");
  const rolled=await tap(240,144);
  assert.equal(rolled.phase,"move");
  assert.ok(rolled.moves.length);
  const [from,to]=rolled.moves[0].split("/").map(Number);
  const point=async n=>{
    assert.ok(n>=1&&n<=24);
    const i=n>12?n-13:12-n;
    return tap(31+37*i+(i>=6?11:0),n>12?56:228);
  };
  const chosen=await point(from);
  assert.deepEqual(chosen.dice,rolled.dice);
  const moved=await point(to);
  assert.equal(moved.dice.length,rolled.dice.length-1);

  // Oracle: both seats can privately arrange and commit, then hand off
  // through the spectator view and play a full round without typing.
  await launch("battleship");
  for(let i=0;i<2;i++) {
    const shuffled=await tap(92,269);
    assert.equal(shuffled.viewer,"p"+(i+1));
    assert.equal(shuffled.commits[i],"");
    const locked=await tap(355,269);
    assert.match(locked.commits[i],/^[0-9a-f]{64}$/);
    const covered=await tap(355,269);
    assert.equal(covered.viewer,"spectator");
    const pass=await tap(355,269);
    assert.equal(pass.viewer,i===0?"p2":"p1");
  }
  const first=await tap(273,57);
  assert.deepEqual(first.shots,[1,0]);
  assert.equal((await tap(355,269)).viewer,"spectator");
  assert.equal((await tap(355,269)).viewer,"p2");
  assert.deepEqual((await tap(273,77)).shots,[1,1]);
  console.log("Nine classic board games OK · touch, AI, UCI and seat handoff");
}
