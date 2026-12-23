import test from 'node:test'
import assert from 'node:assert/strict'
import {openShop,atShop,OFFICIAL_PATTERNS} from './shop-server.mjs'
import {SuperWorld} from './world.mjs'

const alice='u-'+'a'.repeat(32)
const bob='u-'+'b'.repeat(32)
const carol='u-'+'c'.repeat(32)
const SHOP_POS={x:-1310,y:4700} // 66 px south of shop counter half-height 54 => <=150

function lcg(seed){
  let s=seed>>>0
  return ()=>{s=(Math.imul(1664525,s)+1013904223)>>>0;return s/0x100000000}
}

async function createShopHarness(t,{withWorld=false}={}){
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires Node with built-in node:sqlite');return null}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  let clock=1800000000000,spDepth=0,reqSeq=0,alarm=null
  t.mock.method(Date,'now',()=>clock)
  const sql={exec:(q,...args)=>db.prepare(q).all(...args)}
  const storage={
    sql,
    setAlarm:async when=>{alarm=when},
    getAlarm:async()=>alarm,
    // Real rollback-capable SAVEPOINT harness (not a pass-through).
    transactionSync(fn){
      const sp='sp_'+(++spDepth)
      db.exec('SAVEPOINT '+sp)
      try{
        const out=fn()
        db.exec('RELEASE SAVEPOINT '+sp)
        return out
      }catch(err){
        db.exec('ROLLBACK TO SAVEPOINT '+sp)
        db.exec('RELEASE SAVEPOINT '+sp)
        throw err
      }
    },
  }
  const sockets=[]
  const ctx={storage,getWebSockets:()=>sockets.filter(ws=>ws.readyState===1)}
  let shop=null,world=null
  const init=()=>{
    if(withWorld){
      world=new SuperWorld(ctx)
      shop=world.shop
    }else{
      shop=openShop(ctx)
    }
  }
  init()

  function joinSocket(user,pos=SHOP_POS){
    const pid=user??('g-'+'f'.repeat(32))
    let data={user,tokens:35,at:clock,player:{id:pid,name:user?'Trader':'Guest',...pos}}
    const ws={
      readyState:1,packets:[],
      close(){ws.readyState=3},
      send(raw){ws.packets.push(JSON.parse(raw))},
      serializeAttachment(a){data=structuredClone(a)},
      deserializeAttachment(){return structuredClone(data)},
    }
    sockets.push(ws)
    return ws
  }
  async function callShop(ws,op,params={},delta=250){
    clock+=delta
    const request=++reqSeq
    const before=sockets.map(s=>s.packets.length)
    const msg=JSON.stringify({type:'shop',request,op,...params})
    if(withWorld)await world.webSocketMessage(ws,msg)
    else shop.dispatch(ws,JSON.parse(msg),clock)
    // Responses go strictly to requesting socket (never broadcast to bystanders).
    sockets.forEach((s,i)=>assert.equal(s.packets.length,before[i]+Number(s===ws)))
    const pkt=ws.packets.at(-1)
    assert.equal(pkt.type,'shop')
    assert.equal(pkt.request,request)
    return pkt
  }
  const setPos=(ws,pos)=>{const a=ws.deserializeAttachment();a.player={...a.player,...pos};ws.serializeAttachment(a)}
  const setTrip=(ws,trip)=>{const a=ws.deserializeAttachment();a.trip=trip;ws.serializeAttachment(a)}
  const bal=(owner,itemId)=>sql.exec('SELECT qty FROM shop_inventory WHERE owner=? AND item_id=?',owner,itemId)[0]?.qty??0
  const totalByItem=()=>{
    const map=new Map()
    for(const r of sql.exec('SELECT item_id,sum(qty) AS total FROM shop_inventory GROUP BY item_id')){
      map.set(r.item_id,Number(r.total))
    }
    return map
  }
  return {
    get shop(){return shop},
    get world(){return world},
    get clock(){return clock},
    set clock(v){clock=v},
    get alarm(){return alarm},
    sql,storage,sockets,joinSocket,callShop,setPos,setTrip,bal,totalByItem,restart:init,
  }
}

test('Exchange Oracle (1-10) • happy swap, idempotency, revoke, mismatch, expiry, proximity, fault rollback, same-item zero-drain, private receipt, official craft & achievement',async t=>{
  const h=await createShopHarness(t,{withWorld:true})
  if(!h)return
  const {sql,callShop,joinSocket,setPos,setTrip,bal}=h
  const a=joinSocket(alice),b=joinSocket(bob),c=joinSocket(carol),guest=joinSocket(null)
  assert.equal(atShop(SHOP_POS),true)
  assert.equal(atShop({x:0,y:0}),false)
  assert.equal(atShop({x:-1310,y:200}),false)

  // Server-only credits (never client-callable)
  h.shop.creditItem(alice,'thread.brass',5,h.clock)
  h.shop.creditItem(alice,'gem.ruby',2,h.clock)
  h.shop.creditItem(bob,'thread.glacier',4,h.clock)
  h.shop.creditItem(bob,'thread.brass',1,h.clock)
  h.shop.creditItem(bob,'token.festival',2,h.clock)

  // (10) Catalog & official craft — guests can browse catalog, cannot craft or mint patterns
  const cat=await callShop(guest,'catalog')
  assert.equal(cat.patterns.length,OFFICIAL_PATTERNS.length)
  assert.ok((await callShop(guest,'inventory')).error)
  assert.ok((await callShop(a,'publish',{patternId:'evil'})).error)
  assert.ok((await callShop(a,'creditItem',{itemId:'gem.ruby',qty:99})).error)

  // Craft pat.house.brass (consumes 2 thread.brass -> +1 patch.house.brass + shop_artisan achievement)
  const craft1=await callShop(a,'craft',{patternId:'pat.house.brass',idempotencyKey:'craft-1'})
  assert.equal(craft1.status,'completed')
  assert.equal(bal(alice,'thread.brass'),3)
  assert.equal(bal(alice,'patch.house.brass'),1)
  assert.equal(h.world.hasAchievement(alice,'shop_artisan',h.clock),true)
  // Idempotent retry on craft returns exact same receipt without re-consuming ingredients
  const craftRetry=await callShop(a,'craft',{patternId:'pat.house.brass',idempotencyKey:'craft-1'})
  assert.equal(craftRetry.receipt.receiptId,craft1.receipt.receiptId)
  assert.equal(bal(alice,'thread.brass'),3)

  // Reject pool references & bad item payloads
  assert.ok((await callShop(a,'offer',{taker:bob,makerItems:[{itemId:'pool.cue',qty:1}],takerItems:[{itemId:'thread.glacier',qty:1}],idempotencyKey:'bad-pool'})).error)

  // (1) Happy path swap + (8) same item swapped both directions + draining alice's gem.ruby to 0
  const offerRes=await callShop(a,'offer',{
    taker:bob,
    makerItems:[{itemId:'gem.ruby',qty:2},{itemId:'thread.brass',qty:1}],
    takerItems:[{itemId:'thread.glacier',qty:2},{itemId:'thread.brass',qty:1}],
    idempotencyKey:'swap-1',
    ttlMs:60000,
  })
  assert.equal(offerRes.status,'open')
  const {offerId,termsDigest}=offerRes.offer

  // (2) Duplicate offer with same idempotencyKey returns existing offer
  const dupOffer=await callShop(a,'offer',{
    taker:bob,
    makerItems:[{itemId:'gem.ruby',qty:1}],
    takerItems:[{itemId:'thread.glacier',qty:1}],
    idempotencyKey:'swap-1',
  })
  assert.equal(dupOffer.offer.offerId,offerId)

  // (4) Terms mismatch refused
  assert.match((await callShop(b,'confirm',{offerId,termsDigest:'0'.repeat(64)})).error,/Terms mismatch/)

  // (6) Proximity failure: alice confirms, bob walks away before final confirm -> refused
  assert.equal((await callShop(a,'confirm',{offerId,termsDigest})).status,'open')
  setPos(a,{x:0,y:0})
  assert.match((await callShop(b,'confirm',{offerId,termsDigest})).error,/Both traders/)
  setPos(a,SHOP_POS)
  setTrip(a,[h.clock,0,0,2176,0,0])
  assert.match((await callShop(b,'confirm',{offerId,termsDigest})).error,/Both traders/)
  setTrip(a,null)

  // Complete swap atomically
  const done=await callShop(b,'confirm',{offerId,termsDigest})
  assert.equal(done.status,'completed')
  assert.match(done.receipt.receiptId,/^rcp-/)
  assert.equal(bal(alice,'gem.ruby'),0)
  assert.equal(sql.exec("SELECT count(*) AS n FROM shop_inventory WHERE owner=? AND item_id='gem.ruby'",alice)[0].n,0)
  assert.equal(bal(bob,'gem.ruby'),2)
  assert.equal(bal(alice,'thread.glacier'),2)
  assert.equal(bal(bob,'thread.glacier'),2)
  assert.equal(bal(alice,'thread.brass'),3) // -1 +1 net 0
  assert.equal(bal(bob,'thread.brass'),1) // -1 +1 net 0

  // (2) Retry confirm & revoke after restart returns exact same receipt with zero mutation
  h.restart()
  const retryConfirm=await callShop(a,'confirm',{offerId,termsDigest})
  assert.equal(retryConfirm.status,'completed')
  assert.equal(retryConfirm.receipt.receiptId,done.receipt.receiptId)
  const retryRevoke=await callShop(b,'revoke',{offerId})
  assert.equal(retryRevoke.status,'completed')
  assert.equal(retryRevoke.receipt.receiptId,done.receipt.receiptId)
  assert.equal(bal(alice,'thread.glacier'),2)
  assert.equal(sql.exec('SELECT count(*) AS n FROM shop_receipts WHERE offer_id=?',offerId)[0].n,1)

  // (9) Private receipt verification (S7.10): A & B valid, C & guest get indistinguishable error
  const vA=await callShop(a,'verify_receipt',{receiptId:done.receipt.receiptId})
  const vB=await callShop(b,'verify_receipt',{receiptId:done.receipt.receiptId})
  const vC=await callShop(c,'verify_receipt',{receiptId:done.receipt.receiptId})
  const vMissing=await callShop(a,'verify_receipt',{receiptId:'rcp-00000000-0000-0000-0000-000000000000'})
  assert.equal(vA.valid,true)
  assert.equal(vB.valid,true)
  assert.equal(vC.error,'Receipt not found.')
  assert.equal(vMissing.error,'Receipt not found.')
  assert.ok((await callShop(guest,'verify_receipt',{receiptId:done.receipt.receiptId})).error)

  // (3) Revoke consent before second confirm -> neither inventory changes
  const revOffer=(await callShop(a,'offer',{
    taker:bob,makerItems:[{itemId:'thread.brass',qty:1}],takerItems:[{itemId:'token.festival',qty:1}],idempotencyKey:'swap-rev',
  })).offer
  assert.equal((await callShop(a,'confirm',{offerId:revOffer.offerId,termsDigest:revOffer.termsDigest})).status,'open')
  assert.equal((await callShop(b,'revoke',{offerId:revOffer.offerId})).status,'revoked')
  assert.match((await callShop(b,'confirm',{offerId:revOffer.offerId,termsDigest:revOffer.termsDigest})).error,/revoked/)
  assert.equal(bal(alice,'thread.brass'),3)
  assert.equal(bal(bob,'token.festival'),2)

  // (5) Expiry + alarm cleanup
  const expOffer=(await callShop(a,'offer',{
    taker:bob,makerItems:[{itemId:'thread.brass',qty:1}],takerItems:[{itemId:'token.festival',qty:1}],idempotencyKey:'swap-exp',ttlMs:10000,
  })).offer
  h.clock+=10001
  assert.equal(h.shop.expire(h.clock),null)
  assert.match((await callShop(a,'confirm',{offerId:expOffer.offerId,termsDigest:expOffer.termsDigest})).error,/expired/)
  assert.equal(bal(alice,'thread.brass'),3)

  // (7) Transaction fault injection using REAL SQLite SAVEPOINT rollback
  const faultOffer=(await callShop(a,'offer',{
    taker:bob,makerItems:[{itemId:'thread.brass',qty:2}],takerItems:[{itemId:'token.festival',qty:1}],idempotencyKey:'swap-fault',
  })).offer
  await callShop(a,'confirm',{offerId:faultOffer.offerId,termsDigest:faultOffer.termsDigest})
  const origExec=sql.exec
  sql.exec=(q,...args)=>{
    if(q.includes('INSERT INTO shop_receipts'))throw Error('injected secret failure')
    return origExec(q,...args)
  }
  const faulted=await callShop(b,'confirm',{offerId:faultOffer.offerId,termsDigest:faultOffer.termsDigest})
  sql.exec=origExec
  assert.equal(faulted.error,'Shop unavailable.')
  assert.ok(!JSON.stringify(faulted).includes('secret'))
  // SAVEPOINT rolled back BOTH inventories and offer status cleanly!
  assert.equal(bal(alice,'thread.brass'),3)
  assert.equal(bal(bob,'token.festival'),2)
  assert.equal(sql.exec('SELECT status FROM shop_offers WHERE offer_id=?',faultOffer.offerId)[0].status,'open')
  // Succeeds cleanly once fault clears
  const recovered=await callShop(b,'confirm',{offerId:faultOffer.offerId,termsDigest:faultOffer.termsDigest})
  assert.equal(recovered.status,'completed')
  assert.equal(bal(alice,'thread.brass'),1)
  assert.equal(bal(bob,'token.festival'),1)
  assert.equal(bal(alice,'token.festival'),1)
  assert.equal(bal(bob,'thread.brass'),3)
})

test('Shop PBT + MBT oracle • conservation of items, no zero/negative rows, and terminal receipt immutability across 400 randomized transitions',async t=>{
  const h=await createShopHarness(t)
  if(!h)return
  const rng=lcg(20261218)
  const users=[alice,bob,carol]
  const items=['thread.brass','thread.glacier','token.festival','gem.ruby']
  const socks=new Map(users.map(u=>[u,h.joinSocket(u)]))

  // Seed random balances and snapshot initial conservation totals
  for(const u of users){
    for(const item of items){
      const qty=1+Math.floor(rng()*15)
      h.shop.creditItem(u,item,qty,h.clock)
    }
  }
  const initialTotals=h.totalByItem()

  // MBT reference model: track every offer's terminal state and receiptId
  const model=new Map() // offerId -> { status, termsDigest, maker, taker, receiptId }
  const offerIds=[]
  let idem=0

  for(let step=0;step<400;step++){
    const roll=rng()
    const u=users[Math.floor(rng()*users.length)]
    const ws=socks.get(u)
    if(roll<0.28||offerIds.length===0){
      const taker=users[(users.indexOf(u)+1+Math.floor(rng()*2))%users.length]
      const mItem=items[Math.floor(rng()*items.length)]
      const tItem=items[Math.floor(rng()*items.length)]
      const res=await h.callShop(ws,'offer',{
        taker,
        makerItems:[{itemId:mItem,qty:1+Math.floor(rng()*3)}],
        takerItems:[{itemId:tItem,qty:1+Math.floor(rng()*3)}],
        idempotencyKey:'pbt-'+(++idem),
        ttlMs:10000+Math.floor(rng()*20000),
      },100)
      if(res.offer){
        model.set(res.offer.offerId,{
          status:res.offer.status,termsDigest:res.offer.termsDigest,
          maker:u,taker,receiptId:res.receipt?.receiptId??null,
        })
        offerIds.push(res.offer.offerId)
      }
    }else if(roll<0.75){
      const id=offerIds[Math.floor(rng()*offerIds.length)]
      const m=model.get(id)
      const party=rng()<0.5?m.maker:m.taker
      const res=await h.callShop(socks.get(party),'confirm',{offerId:id,termsDigest:m.termsDigest},500)
      if(m.status==='completed'){
        assert.equal(res.status,'completed')
        assert.equal(res.receipt.receiptId,m.receiptId)
      }else if(m.status==='revoked'||m.status==='expired'){
        assert.ok(res.error)
      }else if(res.status==='completed'){
        m.status='completed'
        m.receiptId=res.receipt.receiptId
      }else if(res.error?.includes('expired')){
        m.status='expired'
      }
    }else if(roll<0.9){
      const id=offerIds[Math.floor(rng()*offerIds.length)]
      const m=model.get(id)
      const party=rng()<0.5?m.maker:m.taker
      const res=await h.callShop(socks.get(party),'revoke',{offerId:id},100)
      if(m.status==='completed'){
        assert.equal(res.status,'completed')
        assert.equal(res.receipt.receiptId,m.receiptId)
      }else if(m.status==='open'){
        assert.equal(res.status,'revoked')
        m.status='revoked'
      }
    }else{
      h.clock+=15000
      h.shop.expire(h.clock)
      for(const [id,m] of model){
        const row=h.sql.exec('SELECT status FROM shop_offers WHERE offer_id=?',id)[0]
        if(row.status==='expired'&&m.status==='open')m.status='expired'
      }
    }
  }

  // Oracle invariant 1: Exact total item conservation across every item type
  const finalTotals=h.totalByItem()
  assert.deepEqual(Object.fromEntries(finalTotals),Object.fromEntries(initialTotals))
  // Oracle invariant 2: Zero non-positive rows exist in shop_inventory
  assert.equal(h.sql.exec('SELECT count(*) AS n FROM shop_inventory WHERE qty<=0')[0].n,0)
  // Oracle invariant 3: Every completed offer has exactly one unique receipt matching model
  const completedRows=h.sql.exec("SELECT offer_id,receipt_id FROM shop_offers WHERE status='completed'")
  assert.equal(completedRows.length,[...model.values()].filter(v=>v.status==='completed').length)
  for(const row of completedRows){
    assert.equal(row.receipt_id,model.get(row.offer_id).receiptId)
    assert.equal(h.sql.exec('SELECT count(*) AS n FROM shop_receipts WHERE offer_id=?',row.offer_id)[0].n,1)
  }
  // Auditor F6 + R3 oracle: tampering maker_items, summary, actor_b, issued_at, or malformed JSON invalidates readReceipt without throwing
  if(completedRows.length){
    const sampleRow=completedRows[0]
    const m=model.get(sampleRow.offer_id)
    const before=h.shop.readReceipt(m.maker,sampleRow.receipt_id)
    assert.equal(before.valid,true)
    const origReceipt=h.sql.exec('SELECT * FROM shop_receipts WHERE receipt_id=?',sampleRow.receipt_id)[0]
    const tamperedSummary=JSON.stringify({...JSON.parse(origReceipt.summary),makerItems:[{itemId:'gem.ruby',qty:99}]})
    h.sql.exec('UPDATE shop_receipts SET summary=? WHERE receipt_id=?',tamperedSummary,sampleRow.receipt_id)
    assert.equal(h.shop.readReceipt(m.maker,sampleRow.receipt_id).valid,false)
    h.sql.exec('UPDATE shop_receipts SET summary=? WHERE receipt_id=?',origReceipt.summary,sampleRow.receipt_id)
    assert.equal(h.shop.readReceipt(m.maker,sampleRow.receipt_id).valid,true)
    h.sql.exec('UPDATE shop_receipts SET actor_b=? WHERE receipt_id=?',carol===m.taker?alice:carol,sampleRow.receipt_id)
    assert.equal(h.shop.readReceipt(m.maker,sampleRow.receipt_id).valid,false)
    h.sql.exec('UPDATE shop_receipts SET actor_b=?,issued_at=? WHERE receipt_id=?',origReceipt.actor_b,origReceipt.issued_at+1,sampleRow.receipt_id)
    assert.equal(h.shop.readReceipt(m.maker,sampleRow.receipt_id).valid,false)
    h.sql.exec('UPDATE shop_receipts SET issued_at=?,summary=? WHERE receipt_id=?',origReceipt.issued_at,'{bad-json',sampleRow.receipt_id)
    assert.equal(h.shop.readReceipt(m.maker,sampleRow.receipt_id).valid,false)
    assert.equal(h.shop.readReceipt(m.maker,sampleRow.receipt_id).receipt.summary,null)
    h.sql.exec('UPDATE shop_receipts SET summary=? WHERE receipt_id=?',origReceipt.summary,sampleRow.receipt_id)
    h.sql.exec("UPDATE shop_offers SET maker_items=? WHERE offer_id=?",JSON.stringify([{itemId:'gem.ruby',qty:99}]),sampleRow.offer_id)
    const after=h.shop.readReceipt(m.maker,sampleRow.receipt_id)
    assert.equal(after.valid,false)
  }
  // Malformed JSON on craft receipt returns valid:false without throwing SyntaxError
  h.shop.creditItem(alice,'thread.brass',2,h.clock)
  const craft=await h.callShop(socks.get(alice),'craft',{patternId:'pat.house.brass',idempotencyKey:'craft-bad-json'})
  h.sql.exec('UPDATE shop_receipts SET summary=? WHERE receipt_id=?','{corrupt',craft.receipt.receiptId)
  const craftRead=h.shop.readReceipt(alice,craft.receipt.receiptId)
  assert.equal(craftRead.valid,false)
  assert.equal(craftRead.receipt.summary,null)
})

function totalWithEscrow(h){
  const map=h.totalByItem()
  const add=items=>{
    if(!items)return
    for(const {itemId,qty} of JSON.parse(items)){
      map.set(itemId,(map.get(itemId)??0)+qty)
    }
  }
  for(const row of h.sql.exec("SELECT seller_items,highest_bid_items FROM shop_auctions WHERE status='open'")){
    add(row.seller_items)
    add(row.highest_bid_items)
  }
  return map
}

test('oracle: shop auction-house escrow conservation, immediate outbid refund, double-spend prevention, cancel refusal, pool rejection, receipts & zero balance leakage',async t=>{
  const h=await createShopHarness(t,{withWorld:true})
  if(!h)return
  const {sql,callShop,joinSocket,bal}=h
  const a=joinSocket(alice),b=joinSocket(bob),c=joinSocket(carol),guest=joinSocket(null)

  h.shop.creditItem(alice,'gem.ruby',2,h.clock)
  h.shop.creditItem(alice,'thread.brass',10,h.clock)
  h.shop.creditItem(bob,'token.festival',6,h.clock)
  h.shop.creditItem(carol,'token.festival',8,h.clock)
  const initialTotals=totalWithEscrow(h)

  // Pool-excluded items rejected on both sellerItems and reserveItems
  assert.ok((await callShop(a,'list_auction',{
    sellerItems:[{itemId:'pool.cue',qty:1}],reserveItems:[{itemId:'token.festival',qty:1}],idempotencyKey:'auc-pool-1',
  })).error)
  assert.ok((await callShop(a,'list_auction',{
    sellerItems:[{itemId:'gem.ruby',qty:1}],reserveItems:[{itemId:'super.pool',qty:1}],idempotencyKey:'auc-pool-2',
  })).error)

  // List auction escrowing alice's gem.ruby x2 atomically; TTL clamped to bounds
  const listed=await callShop(a,'list_auction',{
    sellerItems:[{itemId:'gem.ruby',qty:2}],
    reserveItems:[{itemId:'token.festival',qty:3}],
    idempotencyKey:'auc-1',
    ttlMs:100, // clamped to MIN_TTL_MS (10000)
  })
  assert.equal(listed.status,'open')
  const aucId=listed.auction.auctionId
  assert.equal(listed.auction.expiresAt-listed.auction.createdAt,10000)
  assert.equal(bal(alice,'gem.ruby'),0)
  assert.equal(sql.exec("SELECT count(*) AS n FROM shop_inventory WHERE owner=? AND item_id='gem.ruby'",alice)[0].n,0)
  assert.deepEqual(Object.fromEntries(totalWithEscrow(h)),Object.fromEntries(initialTotals))

  // Idempotent retry returns exact same auction without double-debiting
  const listedRetry=await callShop(a,'list_auction',{
    sellerItems:[{itemId:'gem.ruby',qty:2}],
    reserveItems:[{itemId:'token.festival',qty:3}],
    idempotencyKey:'auc-1',
  })
  assert.equal(listedRetry.auction.auctionId,aucId)

  // Seller double-spend prevention: cannot list or trade escrowed gem.ruby again
  assert.match((await callShop(a,'list_auction',{
    sellerItems:[{itemId:'gem.ruby',qty:1}],
    reserveItems:[{itemId:'token.festival',qty:1}],
    idempotencyKey:'auc-double',
  })).error,/Insufficient items/)

  // Public auctions view accessible to guests; never leaks private balances, idempotency keys, or bidder IDs
  const pubBefore=await callShop(guest,'auctions')
  assert.equal(pubBefore.auctions.length,1)
  assert.equal(pubBefore.auctions[0].auctionId,aucId)
  assert.equal(pubBefore.auctions[0].hasBid,false)
  const pubBeforeJson=JSON.stringify(pubBefore)
  assert.ok(!pubBeforeJson.includes('idempotencyKey'))
  assert.ok(!pubBeforeJson.includes('highestBidder'))
  assert.ok(!pubBeforeJson.includes('thread.brass'))
  assert.ok(!pubBeforeJson.includes(bob))
  assert.ok(!pubBeforeJson.includes(carol))

  // Self-bid, pool-item bid, wrong unit, and below-reserve bids rejected
  assert.match((await callShop(a,'place_bid',{auctionId:aucId,bidItems:[{itemId:'token.festival',qty:3}],idempotencyKey:'self-bid'})).error,/own auction/)
  assert.ok((await callShop(b,'place_bid',{auctionId:aucId,bidItems:[{itemId:'pool.token',qty:4}],idempotencyKey:'pool-bid'})).error)
  assert.match((await callShop(b,'place_bid',{auctionId:aucId,bidItems:[{itemId:'thread.brass',qty:5}],idempotencyKey:'wrong-unit'})).error,/reserve units/)
  assert.match((await callShop(b,'place_bid',{auctionId:aucId,bidItems:[{itemId:'token.festival',qty:2}],idempotencyKey:'low-bid'})).error,/meet reserve/)

  // Bob places winning bid of 3 token.festival -> escrowed atomically
  const bid1=await callShop(b,'place_bid',{auctionId:aucId,bidItems:[{itemId:'token.festival',qty:3}],idempotencyKey:'bid-b-1'})
  assert.equal(bid1.status,'open')
  assert.equal(bid1.auction.bidCount,1)
  assert.equal(bal(bob,'token.festival'),3)
  assert.deepEqual(Object.fromEntries(totalWithEscrow(h)),Object.fromEntries(initialTotals))

  // Idempotent retry on Bob's bid does not re-escrow or reject
  const bid1Retry=await callShop(b,'place_bid',{auctionId:aucId,bidItems:[{itemId:'token.festival',qty:3}],idempotencyKey:'bid-b-1'})
  assert.equal(bid1Retry.bidId,bid1.bidId)
  assert.equal(bid1Retry.idempotent,true)
  assert.equal(bal(bob,'token.festival'),3)

  // Public auctions still never leak Bob's identity or balances
  const pubWithBid=await callShop(guest,'auctions')
  assert.equal(pubWithBid.auctions[0].hasBid,true)
  assert.deepEqual(pubWithBid.auctions[0].highestBidItems,[{itemId:'token.festival',qty:3}])
  const pubWithBidJson=JSON.stringify(pubWithBid)
  assert.ok(!pubWithBidJson.includes(bob))
  assert.ok(!pubWithBidJson.includes('highestBidder'))
  assert.ok(!pubWithBidJson.includes('idempotencyKey'))
  assert.ok(!pubWithBidJson.includes('highestBidIdem'))

  // Equal bid rejected (must strictly exceed current highest)
  assert.match((await callShop(c,'place_bid',{auctionId:aucId,bidItems:[{itemId:'token.festival',qty:3}],idempotencyKey:'bid-c-tie'})).error,/exceed/)

  // Cancel refused once a bid exists
  assert.match((await callShop(a,'cancel_auction',{auctionId:aucId,idempotencyKey:'cancel-1'})).error,/with bids/)
  assert.equal((await callShop(b,'cancel_auction',{auctionId:aucId,idempotencyKey:'cancel-non-seller'})).error,'Auction not found.')

  // Bidder double-spend prevention: Bob cannot bid more than unescrowed remaining balance when outbidding self fails
  assert.match((await callShop(b,'place_bid',{auctionId:aucId,bidItems:[{itemId:'token.festival',qty:7}],idempotencyKey:'bid-b-over'})).error,/Insufficient items/)
  assert.equal(bal(bob,'token.festival'),3)

  // Carol outbids Bob with 5 -> Carol escrowed 5, Bob IMMEDIATELY refunded 3 (back to 6!)
  const bid2=await callShop(c,'place_bid',{auctionId:aucId,bidItems:[{itemId:'token.festival',qty:5}],idempotencyKey:'bid-c-1'})
  assert.equal(bid2.auction.bidCount,2)
  assert.equal(bal(bob,'token.festival'),6)
  assert.equal(bal(carol,'token.festival'),3)
  assert.deepEqual(Object.fromEntries(totalWithEscrow(h)),Object.fromEntries(initialTotals))

  // Carol raises own bid to 6 -> net delta only -1 (from 3 to 2)
  const bid3=await callShop(c,'place_bid',{auctionId:aucId,bidItems:[{itemId:'token.festival',qty:6}],idempotencyKey:'bid-c-2'})
  assert.equal(bid3.auction.bidCount,3)
  assert.equal(bal(carol,'token.festival'),2)
  assert.deepEqual(Object.fromEntries(totalWithEscrow(h)),Object.fromEntries(initialTotals))

  // Non-seller cannot settle before expiry
  assert.match((await callShop(c,'settle_auction',{auctionId:aucId,idempotencyKey:'settle-early-c'})).error,/not expired/)

  // Fault rollback on settle_auction leaves escrow & balances completely intact
  h.clock+=12000
  const origExec=sql.exec
  sql.exec=(q,...args)=>{
    if(q.includes('INSERT INTO shop_receipts'))throw Error('boom')
    return origExec(q,...args)
  }
  const faulted=await callShop(c,'settle_auction',{auctionId:aucId,idempotencyKey:'settle-fault'})
  sql.exec=origExec
  assert.equal(faulted.error,'Shop unavailable.')
  assert.equal(bal(alice,'token.festival'),0)
  assert.equal(bal(carol,'gem.ruby'),0)
  assert.equal(sql.exec('SELECT status FROM shop_auctions WHERE auction_id=?',aucId)[0].status,'open')

  // Winner settles atomically after expiry -> seller gets 6 token.festival, winner gets 2 gem.ruby, receipt issued
  const settled=await callShop(c,'settle_auction',{auctionId:aucId,idempotencyKey:'settle-ok'})
  assert.equal(settled.status,'settled')
  assert.match(settled.receipt.receiptId,/^rcp-/)
  assert.equal(bal(alice,'token.festival'),6)
  assert.equal(bal(carol,'gem.ruby'),2)
  assert.equal(bal(carol,'token.festival'),2)
  assert.equal(bal(bob,'token.festival'),6)
  assert.deepEqual(Object.fromEntries(h.totalByItem()),Object.fromEntries(initialTotals))
  assert.equal(sql.exec('SELECT count(*) AS n FROM shop_inventory WHERE qty<=0')[0].n,0)

  // Private receipt verification: valid for seller & winner, indistinguishable error for losing bidder
  assert.equal((await callShop(a,'verify_receipt',{receiptId:settled.receipt.receiptId})).valid,true)
  assert.equal((await callShop(c,'verify_receipt',{receiptId:settled.receipt.receiptId})).valid,true)
  assert.equal((await callShop(b,'verify_receipt',{receiptId:settled.receipt.receiptId})).error,'Receipt not found.')

  // Idempotent retry on settle returns same receipt and never double-credits
  const settleRetry=await callShop(a,'settle_auction',{auctionId:aucId,idempotencyKey:'settle-retry'})
  assert.equal(settleRetry.receipt.receiptId,settled.receipt.receiptId)
  assert.equal(bal(alice,'token.festival'),6)
  assert.equal(bal(carol,'gem.ruby'),2)

  // Tampering shop_auctions invalidates readReceipt
  const origAuc=sql.exec('SELECT seller_items FROM shop_auctions WHERE auction_id=?',aucId)[0].seller_items
  sql.exec('UPDATE shop_auctions SET seller_items=? WHERE auction_id=?',JSON.stringify([{itemId:'gem.ruby',qty:99}]),aucId)
  assert.equal(h.shop.readReceipt(alice,settled.receipt.receiptId).valid,false)
  sql.exec('UPDATE shop_auctions SET seller_items=? WHERE auction_id=?',origAuc,aucId)
  assert.equal(h.shop.readReceipt(alice,settled.receipt.receiptId).valid,true)

  // Zero-bid cancel refunds seller exactly once
  const zeroAuc=(await callShop(a,'list_auction',{
    sellerItems:[{itemId:'thread.brass',qty:3}],
    reserveItems:[{itemId:'token.festival',qty:2}],
    idempotencyKey:'auc-zero-cancel',
  })).auction
  assert.equal(bal(alice,'thread.brass'),7)
  const cancelled=await callShop(a,'cancel_auction',{auctionId:zeroAuc.auctionId,idempotencyKey:'c-1'})
  assert.equal(cancelled.status,'cancelled')
  assert.equal(bal(alice,'thread.brass'),10)
  const cancelRetry=await callShop(a,'cancel_auction',{auctionId:zeroAuc.auctionId,idempotencyKey:'c-2'})
  assert.equal(cancelRetry.status,'cancelled')
  assert.equal(bal(alice,'thread.brass'),10)

  // Seller early-accept before expiry succeeds when a bid exists
  const earlyAuc=(await callShop(a,'list_auction',{
    sellerItems:[{itemId:'thread.brass',qty:2}],
    reserveItems:[{itemId:'token.festival',qty:1}],
    idempotencyKey:'auc-early',
  })).auction
  await callShop(b,'place_bid',{auctionId:earlyAuc.auctionId,bidItems:[{itemId:'token.festival',qty:1}],idempotencyKey:'bid-early'})
  const earlySettled=await callShop(a,'settle_auction',{auctionId:earlyAuc.auctionId,idempotencyKey:'settle-early-a'})
  assert.equal(earlySettled.status,'settled')
  assert.equal(bal(bob,'thread.brass'),2)
  assert.equal(bal(alice,'token.festival'),7)

  // MAX_OPEN_PER_MAKER cap enforced (8 open max)
  for(let i=0;i<8;i++){
    const r=await callShop(a,'list_auction',{
      sellerItems:[{itemId:'thread.brass',qty:1}],
      reserveItems:[{itemId:'token.festival',qty:1}],
      idempotencyKey:'cap-'+i,
    })
    assert.equal(r.status,'open',`cap-${i} should open`)
  }
  assert.match((await callShop(a,'list_auction',{
    sellerItems:[{itemId:'thread.brass',qty:1}],
    reserveItems:[{itemId:'token.festival',qty:1}],
    idempotencyKey:'cap-overflow',
  })).error,/Too many open auctions/)

  // Conservation holds across every open escrow + inventory balance
  assert.deepEqual(Object.fromEntries(totalWithEscrow(h)),Object.fromEntries(initialTotals))
})

test('oracle: shop_receipts migration upgrades legacy CHECK constraint without losing existing rows',async t=>{
  const sqlite=await import('node:sqlite').catch(()=>null)
  if(!sqlite){t.skip('Requires Node with built-in node:sqlite');return}
  const db=new sqlite.DatabaseSync(':memory:')
  t.after(()=>db.close())
  db.exec(`CREATE TABLE shop_receipts(
    receipt_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('trade','pattern_claim','craft')),
    offer_id TEXT UNIQUE,
    actor_a TEXT NOT NULL,
    actor_b TEXT,
    terms_digest TEXT NOT NULL,
    summary TEXT NOT NULL,
    issued_at INTEGER NOT NULL
  )`)
  db.prepare('INSERT INTO shop_receipts VALUES(?,?,?,?,?,?,?,?)').run(
    'rcp-11111111-1111-1111-1111-111111111111','craft','craft:legacy',alice,null,'0'.repeat(64),'{}',1
  )
  const ctx={storage:{sql:{exec:(q,...a)=>db.prepare(q).all(...a)},transactionSync:fn=>fn()},getWebSockets:()=>[]}
  openShop(ctx)
  assert.equal(db.prepare('SELECT count(*) AS n FROM shop_receipts').get().n,1)
  const ddl=db.prepare("SELECT sql FROM sqlite_master WHERE type='table' AND name='shop_receipts'").get().sql
  assert.ok(ddl.includes("'auction'"))
})

