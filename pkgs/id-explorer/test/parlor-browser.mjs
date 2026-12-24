import assert from "node:assert/strict";

// Play through the real illustrated canvas in a narrow browser. All the
// assertions below use the live Roc guest's state or visible projection.
export async function checkParlor(page,base) {
  const original=page.viewportSize();
  const scene=page.locator("#surface canvas.atlas-art");
  const records=async()=>JSON.parse(await page.textContent("#records"));
  const faces=()=>scene.evaluate(el=>el.midwayFigures.filter(p=>p.kind==="card").map(p=>p.value));
  async function open(id) {
    await page.goto(base+"?app="+id+"&seed=71");
    await page.waitForSelector('body[data-state="ready"] #surface canvas.atlas-art');
    assert.equal(await scene.count(),1,id);
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),id+" fits");
    assert.ok(await scene.evaluate(el=>{
      const pixels=el.getContext("2d").getImageData(0,0,el.width,el.height).data;
      return new Set(new Uint32Array(pixels.buffer)).size>30;
    }),id+" rendered");
    console.log("Parlor touch",id);
  }
  async function tap(x,y) {
    const box=await scene.boundingBox();
    const scale=Math.min(box.width/480,box.height/288);
    await scene.tap({position:{x:box.width/2+(x-240)*scale,y:box.height/2+(y-144)*scale}});
    assert.equal(await page.getAttribute("body","data-state"),"ready");
  }
  try {
    await page.setViewportSize({width:360,height:820});
    // Oracle: North wins 1C after three passes. East's first lead
    // exposes the dummy. Spectators can now see exactly 14 faces.
    await open("bridge");
    assert.equal((await faces()).length,13);
    await tap(135,86);
    for(const x of [151,245,339]) { await tap(x,28); await tap(85,123); }
    const auction=await records();
    assert.deepEqual([auction.contract,auction.declarer,auction.play_turn],["1C","n","e"]);
    await tap(151,28);
    await tap(48,177);
    const lead=await records();
    assert.deepEqual([lead.played_cards.length,lead.dummy_visible,lead.play_turn],[1,true,"n"]);
    // East sees dummy but does not control it.
    await tap(66,243);
    assert.deepEqual(await records(),lead);
    await tap(429,28);
    assert.equal((await faces()).length,14);
    await tap(57,28);
    // Declaring North must play from South. Non-playable faces have
    // no binding and cannot produce even a rejected command.
    await tap(66,177);
    assert.doesNotMatch(await page.textContent("#surface"),/ERROR:/);
    const dummy=await scene.evaluate(el=>el.midwayFigures.filter(p=>p.kind==="card" && p.y>210));
    assert.equal(dummy.length,13);
    const follow=dummy.filter(p=>p.value.at(-1)===lead.trick_cards[0].at(-1));
    const other=dummy.find(p=>!follow.includes(p));
    if(follow.length && other) {
      await tap(other.x,other.y);
      assert.doesNotMatch(await page.textContent("#surface"),/ERROR:/);
    }
    const allowed=follow[0] || dummy[0];
    await tap(allowed.x,allowed.y);
    const reply=await records();
    assert.deepEqual(reply.trick_players,["e","s"]);
    assert.deepEqual(reply.hand_counts,[13,12,12,13]);
    assert.equal(reply.trick_cards[1],allowed.value);

    // Oracle: tentative pass selections never change the guest. The hand
    // disappears on handoff, including the motion metadata.
    await open("hearts");
    const before=await records();
    for(const x of [48,112,176]) await tap(x,177);
    assert.deepEqual(await records(),before);
    await tap(385,102);
    assert.match((await records()).last_msg,/^PASSED n waiting=3/);
    await tap(429,28);
    assert.equal((await records()).viewer,"spectator");
    assert.deepEqual(await faces(),["##","##","##","##"]);

    // Oracle: all four bids stick across explicit seat changes.
    await open("spades");
    for(const x of [151,245,339,57]) { await tap(x,28); await tap(238,86); }
    const bids=await records();
    assert.deepEqual(bids.bids,["3","3","3","3"]);
    assert.deepEqual([bids.phase,bids.turn],["play","e"]);

    // Oracle: the stock loses one card. The waste becomes selected
    // through the guest's own pointer protocol.
    await open("patience");
    await tap(42,40);
    await tap(107,40);
    const moved=await records();
    assert.deepEqual([moved.stock,moved.moves,moved.picked],[23,1,"w"]);
    assert.match(moved.waste,/^[A2-9TJQK][SHDC]$/);

    // Oracle: all 25 labels are covered, including multi-word names.
    // A spymaster sees the key, an agent sees only the chosen reveal.
    await open("codenames");
    assert.deepEqual(await faces(),Array(25).fill("hidden"));
    await tap(66,257);
    assert.equal((await faces()).filter(f=>f==="red").length,9);
    await page.fill("#command","clue river 2");
    await page.press("#command","Enter");
    assert.equal((await records()).phase,"guess");
    await tap(182,257);
    assert.deepEqual(await faces(),Array(25).fill("hidden"));
    await tap(55,56);
    assert.deepEqual((await records()).opened,[1]);
    assert.equal((await faces()).filter(f=>f==="hidden").length,24);

    // Oracle: a held die survives the next roll. Chance scores the
    // actual sum and resets the hand.
    await open("yacht");
    await tap(394,65);
    const first=await records();
    assert.equal(first.rolls,1);
    await tap(42,64);
    await tap(394,65);
    const second=await records();
    assert.deepEqual([second.rolls,second.dice[0]],[2,first.dice[0]]);
    await tap(85,257);
    const sheet=await records();
    const total=second.dice.reduce((a,b)=>a+b,0);
    assert.deepEqual([sheet.scores.chance,sheet.total,sheet.rolls],[total,total,0]);

    // Oracle: on six fresh dice every scoring roll contains a single
    // 1 or 5, a triple, or a six-die special. Bank that exact amount.
    await open("farkle");
    let roll;
    for(let i=0;i<10;i++) {
      await tap(124,246);
      roll=await records();
      if(roll.phase==="keep")break;
      assert.deepEqual([roll.phase,roll.turn_points],["roll",0]);
    }
    assert.equal(roll.dice.length,6);
    const one=roll.dice.findIndex(v=>v===1 || v===5);
    const triple=roll.dice.find(v=>roll.dice.filter(x=>x===v).length>=3);
    let points;
    if(one>=0) {
      points=roll.dice[one]===1 ? 100 : 50;
      await tap(55+74*one,134);
    } else if(triple) {
      points=triple*100;
      let count=0;
      for(const [i,n] of roll.dice.entries())if(n===triple && count++<3)await tap(55+74*i,134);
    } else {
      points=1500;
      await tap(222,245);
    }
    await tap(382,245);
    assert.equal((await records()).turn_points,points);
    await tap(352,245);
    const bank=await records();
    assert.equal(bank.scores[roll.turn],points);
    assert.notEqual(bank.turn,roll.turn);

    // Oracle: on the come-out roll a 7 or 11 wins ten chips, 2, 3 or
    // 12 loses ten, and any other sum turns on that point.
    await open("craps");
    await tap(82,245);
    assert.equal((await records()).bet,"pass");
    await tap(390,245);
    const table=await records();
    const sum=table.dice[0]+table.dice[1];
    assert.ok(sum>=2 && sum<=12);
    const banked=[7,11].includes(sum)?110:[2,3,12].includes(sum)?90:100;
    assert.deepEqual([table.bank,table.point],[banked,banked===100?sum:0]);
    console.log("Parlor eight-game tap and hidden-card checks OK");
  } finally {
    await page.setViewportSize(original);
  }
}
