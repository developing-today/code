// Server only. Do not stage in build-starter.sh or super/sw.mjs.
// South Bar Shop: official festival pattern catalog, server-verified crafting,
// atomic two-party item trades (Exchange Oracle) and private receipt lookup (S7.8, S7.10).
// Every response goes solely to the requesting socket. Private balances never enter public events.
import {sha256Hex,timingSafeEqualHex} from './avatars/achievements.mjs'
import {isNpcId,isReservedServiceId} from './themes/roles.mjs'

const MAX_ITEMS=8,MAX_QTY=99,MAX_OPEN_PER_MAKER=8
const DEFAULT_TTL_MS=120000,MIN_TTL_MS=10000,MAX_TTL_MS=300000
const ITEM_ID_RE=/^[a-z][a-z0-9_.-]{1,47}$/
const IDEM_RE=/^[A-Za-z0-9_:-]{1,64}$/
const DIGEST_RE=/^[0-9a-f]{64}$/
const POOL_RE=/pool/i

export const address=v=>typeof v==='string'&&/^u-[0-9a-f]{32}$/.test(v)&&!isNpcId(v)&&!isReservedServiceId(v)
const account=a=>address(a?.user)&&a.player?.id===a.user
export const atShop=p=>Number.isFinite(p?.x)&&Number.isFinite(p?.y)&&p.y>=220&&
  Math.hypot(Math.max(0,Math.abs(p.x+1310)-92),Math.max(0,Math.abs(p.y-4580)-54))<=150

// Official approved festival patterns (S7.10). Server-seeded only; never player-minted.
export const OFFICIAL_PATTERNS=Object.freeze([
  Object.freeze({patternId:'pat.house.brass',themeId:'default',title:'House Brass Patch',itemId:'patch.house.brass',recipe:Object.freeze([Object.freeze({itemId:'thread.brass',qty:2})])}),
  Object.freeze({patternId:'pat.frost.glacier',themeId:'winter_festival',title:'Winter Glass Ribbon',itemId:'patch.frost.glacier',recipe:Object.freeze([Object.freeze({itemId:'thread.glacier',qty:2}),Object.freeze({itemId:'token.festival',qty:1})])}),
  Object.freeze({patternId:'pat.parade.lantern',themeId:'spring_parade',title:'Lantern Parade Crest',itemId:'patch.parade.lantern',recipe:Object.freeze([Object.freeze({itemId:'thread.persimmon',qty:2}),Object.freeze({itemId:'token.festival',qty:1})])}),
  Object.freeze({patternId:'pat.harvest.moon',themeId:'harvest_moon',title:'Harvest Moon Pin',itemId:'patch.harvest.moon',recipe:Object.freeze([Object.freeze({itemId:'thread.brass',qty:1}),Object.freeze({itemId:'thread.amber',qty:2})])}),
  Object.freeze({patternId:'pat.arcade.anniv',themeId:'arcade_anniversary',title:'Arcade Anniversary Medallion',itemId:'patch.arcade.anniv',recipe:Object.freeze([Object.freeze({itemId:'token.festival',qty:2})])}),
])

const validItemId=id=>typeof id==='string'&&ITEM_ID_RE.test(id)&&!POOL_RE.test(id)
const int=(v,min,max)=>Number.isInteger(v)&&v>=min&&v<=max

function canonicalItems(list){
  if(!Array.isArray(list)||list.length<1||list.length>MAX_ITEMS)return null
  const merged=new Map()
  for(const entry of list){
    if(!entry||typeof entry!=='object'||Array.isArray(entry))return null
    if(Object.keys(entry).some(k=>k!=='itemId'&&k!=='qty'))return null
    if(!validItemId(entry.itemId)||!int(entry.qty,1,MAX_QTY))return null
    const next=(merged.get(entry.itemId)??0)+entry.qty
    if(!int(next,1,MAX_QTY))return null
    merged.set(entry.itemId,next)
  }
  return [...merged.entries()]
    .sort(([a],[b])=>a<b?-1:a>b?1:0)
    .map(([itemId,qty])=>({itemId,qty}))
}

function termsHash({offerId,maker,taker,makerItems,takerItems,expiresAt}){
  return sha256Hex(JSON.stringify({v:1,offerId,maker,taker,makerItems,takerItems,expiresAt}))
}
function receiptHash({kind,offerId,actorA,actorB,summary,issuedAt}){
  return sha256Hex(JSON.stringify({v:1,kind,offerId:offerId??null,actorA,actorB:actorB??null,summary,issuedAt}))
}

const columns=Object.freeze({
  catalog:[],
  inventory:[],
  craft:['patternId','idempotencyKey'],
  verify_receipt:['receiptId'],
  offer:['taker','makerItems','takerItems','idempotencyKey','ttlMs'],
  confirm:['offerId','termsDigest'],
  revoke:['offerId'],
  auctions:[],
  list_auction:['sellerItems','reserveItems','idempotencyKey','ttlMs'],
  place_bid:['auctionId','bidItems','idempotencyKey'],
  settle_auction:['auctionId','idempotencyKey'],
  cancel_auction:['auctionId','idempotencyKey'],
})
function validRequest(m){
  if(m?.type!=='shop'||typeof m.op!=='string'||!Object.hasOwn(columns,m.op))return false
  const allowed=columns[m.op]
  if(Object.keys(m).some(k=>k!=='type'&&k!=='op'&&k!=='request'&&!allowed.includes(k)))return false
  return true
}

export function openShop(ctx,{reachable,onComplete}={}){
  const {storage}=ctx
  const run=(sql,...values)=>storage.sql.exec(sql,...values)
  const first=(sql,...values)=>[...run(sql,...values)][0]

  run(`CREATE TABLE IF NOT EXISTS shop_inventory(
    owner TEXT NOT NULL,
    item_id TEXT NOT NULL,
    qty INTEGER NOT NULL CHECK(qty > 0),
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(owner, item_id)
  )`)
  run(`CREATE TABLE IF NOT EXISTS shop_patterns(
    pattern_id TEXT PRIMARY KEY,
    theme_id TEXT NOT NULL,
    title TEXT NOT NULL,
    item_id TEXT NOT NULL,
    recipe TEXT NOT NULL,
    published_at INTEGER NOT NULL,
    rev INTEGER NOT NULL DEFAULT 1,
    active INTEGER NOT NULL DEFAULT 1
  )`)
  run(`CREATE TABLE IF NOT EXISTS shop_offers(
    offer_id TEXT PRIMARY KEY,
    idempotency_key TEXT NOT NULL,
    maker TEXT NOT NULL,
    taker TEXT NOT NULL,
    maker_items TEXT NOT NULL,
    taker_items TEXT NOT NULL,
    terms_digest TEXT NOT NULL,
    maker_confirmed INTEGER NOT NULL DEFAULT 0,
    taker_confirmed INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL CHECK(status IN ('open','completed','revoked','expired')),
    expires_at INTEGER NOT NULL,
    receipt_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(maker, idempotency_key)
  )`)
  run('CREATE INDEX IF NOT EXISTS shop_offers_due ON shop_offers(status, expires_at)')
  run('CREATE INDEX IF NOT EXISTS shop_offers_parties ON shop_offers(maker, taker, status)')
  run(`CREATE TABLE IF NOT EXISTS shop_receipts(
    receipt_id TEXT PRIMARY KEY,
    kind TEXT NOT NULL CHECK(kind IN ('trade','pattern_claim','craft','auction')),
    offer_id TEXT UNIQUE,
    actor_a TEXT NOT NULL,
    actor_b TEXT,
    terms_digest TEXT NOT NULL,
    summary TEXT NOT NULL,
    issued_at INTEGER NOT NULL
  )`)
  const existingReceiptSql=first("SELECT sql FROM sqlite_master WHERE type='table' AND name='shop_receipts'")?.sql
  if(existingReceiptSql&&!existingReceiptSql.includes("'auction'")){
    run(`CREATE TABLE shop_receipts_new(
      receipt_id TEXT PRIMARY KEY,
      kind TEXT NOT NULL CHECK(kind IN ('trade','pattern_claim','craft','auction')),
      offer_id TEXT UNIQUE,
      actor_a TEXT NOT NULL,
      actor_b TEXT,
      terms_digest TEXT NOT NULL,
      summary TEXT NOT NULL,
      issued_at INTEGER NOT NULL
    )`)
    run('INSERT INTO shop_receipts_new SELECT receipt_id,kind,offer_id,actor_a,actor_b,terms_digest,summary,issued_at FROM shop_receipts')
    run('DROP TABLE shop_receipts')
    run('ALTER TABLE shop_receipts_new RENAME TO shop_receipts')
  }
  run('CREATE INDEX IF NOT EXISTS shop_receipts_a ON shop_receipts(actor_a, issued_at)')
  run('CREATE INDEX IF NOT EXISTS shop_receipts_b ON shop_receipts(actor_b, issued_at)')
  run(`CREATE TABLE IF NOT EXISTS shop_auctions(
    auction_id TEXT PRIMARY KEY,
    idempotency_key TEXT NOT NULL,
    seller TEXT NOT NULL,
    seller_items TEXT NOT NULL,
    reserve_items TEXT NOT NULL,
    highest_bidder TEXT,
    highest_bid_items TEXT,
    highest_bid_idem TEXT,
    bid_count INTEGER NOT NULL DEFAULT 0,
    status TEXT NOT NULL CHECK(status IN ('open','settled','cancelled')),
    expires_at INTEGER NOT NULL,
    receipt_id TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE(seller, idempotency_key)
  )`)
  run('CREATE INDEX IF NOT EXISTS shop_auctions_due ON shop_auctions(status, expires_at)')
  run('CREATE INDEX IF NOT EXISTS shop_auctions_seller ON shop_auctions(seller, status)')
  run(`CREATE TABLE IF NOT EXISTS shop_auction_bids(
    bid_id TEXT PRIMARY KEY,
    auction_id TEXT NOT NULL,
    bidder TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    bid_items TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    UNIQUE(bidder, idempotency_key)
  )`)
  run('CREATE INDEX IF NOT EXISTS shop_auction_bids_auction ON shop_auction_bids(auction_id, created_at)')

  // Seed approved official festival patterns once (idempotent).
  const seedAt=0
  for(const p of OFFICIAL_PATTERNS){
    run('INSERT OR IGNORE INTO shop_patterns(pattern_id,theme_id,title,item_id,recipe,published_at,rev,active) VALUES(?,?,?,?,?,?,1,1)',
      p.patternId,p.themeId,p.title,p.itemId,JSON.stringify(p.recipe),seedAt)
  }

  const counterCenter={x:-1310,y:4580}
  const nearCounter=p=>atShop(p)&&(typeof reachable!=='function'||reachable(p,counterCenter))

  function formatOffer(row){
    if(!row)return null
    return {
      offerId:row.offer_id,
      idempotencyKey:row.idempotency_key,
      maker:row.maker,
      taker:row.taker,
      makerItems:JSON.parse(row.maker_items),
      takerItems:JSON.parse(row.taker_items),
      termsDigest:row.terms_digest,
      makerConfirmed:row.maker_confirmed===1,
      takerConfirmed:row.taker_confirmed===1,
      status:row.status,
      expiresAt:row.expires_at,
      receiptId:row.receipt_id??null,
      createdAt:row.created_at,
      updatedAt:row.updated_at,
    }
  }
  function formatReceipt(row){
    if(!row)return null
    let summary=null
    try{summary=JSON.parse(row.summary)}catch{summary=null}
    return {
      receiptId:row.receipt_id,
      kind:row.kind,
      offerId:row.offer_id??null,
      actorA:row.actor_a,
      actorB:row.actor_b??null,
      termsDigest:row.terms_digest,
      summary,
      issuedAt:row.issued_at,
    }
  }

  function formatPublicAuction(row){
    if(!row)return null
    return {
      auctionId:row.auction_id,
      seller:row.seller,
      sellerItems:JSON.parse(row.seller_items),
      reserveItems:JSON.parse(row.reserve_items),
      highestBidItems:row.highest_bid_items?JSON.parse(row.highest_bid_items):null,
      hasBid:row.highest_bidder!==null,
      bidCount:row.bid_count,
      status:row.status,
      expiresAt:row.expires_at,
      receiptId:row.receipt_id??null,
      createdAt:row.created_at,
      updatedAt:row.updated_at,
    }
  }
  function formatAuctionForActor(row,actor){
    const pub=formatPublicAuction(row)
    if(!pub)return null
    const isSeller=row.seller===actor
    const isHighestBidder=row.highest_bidder!==null&&row.highest_bidder===actor
    const out={...pub,isSeller,isHighestBidder}
    if((isSeller||isHighestBidder)&&row.status==='settled'&&row.highest_bidder){
      out.winner=row.highest_bidder
    }
    return out
  }
  const itemKeySet=items=>items.map(i=>i.itemId).join(',')
  const canonicalTotal=items=>items.reduce((sum,i)=>sum+i.qty,0)
  function listPublicAuctions(){
    const auctions=[...run("SELECT * FROM shop_auctions WHERE status='open' ORDER BY created_at DESC LIMIT 64")]
      .map(formatPublicAuction)
    return {auctions}
  }

  function balance(owner,itemId){
    return first('SELECT qty FROM shop_inventory WHERE owner=? AND item_id=?',owner,itemId)?.qty??0
  }
  function setBalance(owner,itemId,nextQty,now){
    if(nextQty===0){
      run('DELETE FROM shop_inventory WHERE owner=? AND item_id=?',owner,itemId)
    }else{
      run('INSERT INTO shop_inventory(owner,item_id,qty,updated_at) VALUES(?,?,?,?) ON CONFLICT(owner,item_id) DO UPDATE SET qty=excluded.qty,updated_at=excluded.updated_at',
        owner,itemId,nextQty,now)
    }
  }
  // Server-only helper. Never exposed directly to any client WebSocket op.
  function creditItem(owner,itemId,qty,now=Date.now()){
    if(!address(owner)||!validItemId(itemId)||!int(qty,1,9999))throw Error('Invalid credit')
    const current=balance(owner,itemId)
    const next=current+qty
    if(!Number.isSafeInteger(next)||next<=0)throw Error('Invalid balance')
    setBalance(owner,itemId,next,now)
    return next
  }

  function catalog(){
    const patterns=[...run('SELECT pattern_id,theme_id,title,item_id,recipe,published_at,rev FROM shop_patterns WHERE active=1 ORDER BY pattern_id')]
      .map(r=>({patternId:r.pattern_id,themeId:r.theme_id,title:r.title,itemId:r.item_id,recipe:JSON.parse(r.recipe),publishedAt:r.published_at,rev:r.rev}))
    return {patterns}
  }
  function inventory(owner,now){
    const items=[...run('SELECT item_id,qty,updated_at FROM shop_inventory WHERE owner=? ORDER BY item_id LIMIT 128',owner)]
      .map(r=>({itemId:r.item_id,qty:r.qty,updatedAt:r.updated_at}))
    const offers=[...run("SELECT * FROM shop_offers WHERE (maker=? OR taker=?) AND status='open' AND expires_at>? ORDER BY created_at DESC LIMIT 32",owner,owner,now)]
      .map(formatOffer)
    return {items,offers}
  }
  function readReceipt(actor,receiptId){
    if(typeof receiptId!=='string'||!/^rcp-[0-9a-f-]{36}$/.test(receiptId))return {error:'Receipt not found.'}
    const row=first('SELECT * FROM shop_receipts WHERE receipt_id=?',receiptId)
    if(!row||(row.actor_a!==actor&&row.actor_b!==actor))return {error:'Receipt not found.'}
    let parsedSummary=null
    try{
      parsedSummary=JSON.parse(row.summary)
    }catch{
      return {valid:false,receipt:formatReceipt(row)}
    }
    if(!parsedSummary||typeof parsedSummary!=='object'||Array.isArray(parsedSummary)){
      return {valid:false,receipt:formatReceipt(row)}
    }
    let expected=null
    if(row.kind==='trade'&&row.offer_id){
      const offer=first('SELECT offer_id,maker,taker,maker_items,taker_items,expires_at,terms_digest,updated_at,receipt_id FROM shop_offers WHERE offer_id=?',row.offer_id)
      if(offer){
        try{
          const makerItems=JSON.parse(offer.maker_items)
          const takerItems=JSON.parse(offer.taker_items)
          const recomputed=termsHash({
            offerId:offer.offer_id,maker:offer.maker,taker:offer.taker,
            makerItems,takerItems,expiresAt:offer.expires_at,
          })
          const canonicalSummary=JSON.stringify({maker:offer.maker,taker:offer.taker,makerItems,takerItems})
          const summaryMatch=timingSafeEqualHex(sha256Hex(row.summary),sha256Hex(canonicalSummary))
          const boundMatch=row.actor_a===offer.maker&&row.actor_b===offer.taker&&
            row.issued_at===offer.updated_at&&offer.receipt_id===row.receipt_id
          if(timingSafeEqualHex(recomputed,offer.terms_digest)&&summaryMatch&&boundMatch)expected=recomputed
        }catch{expected=null}
      }
    }else if(row.kind==='auction'&&row.offer_id&&row.offer_id.startsWith('auction:')){
      const auctionId=row.offer_id.slice('auction:'.length)
      const auc=first('SELECT auction_id,seller,highest_bidder,seller_items,highest_bid_items,updated_at,receipt_id FROM shop_auctions WHERE auction_id=?',auctionId)
      if(auc&&auc.highest_bidder&&auc.highest_bid_items){
        try{
          const sellerItems=JSON.parse(auc.seller_items)
          const bidItems=JSON.parse(auc.highest_bid_items)
          const canonicalSummary=JSON.stringify({auctionId:auc.auction_id,seller:auc.seller,winner:auc.highest_bidder,sellerItems,bidItems})
          const summaryMatch=timingSafeEqualHex(sha256Hex(row.summary),sha256Hex(canonicalSummary))
          const boundMatch=row.actor_a===auc.seller&&row.actor_b===auc.highest_bidder&&
            row.issued_at===auc.updated_at&&auc.receipt_id===row.receipt_id
          if(summaryMatch&&boundMatch){
            expected=receiptHash({kind:'auction',offerId:row.offer_id,actorA:row.actor_a,actorB:row.actor_b,summary:parsedSummary,issuedAt:row.issued_at})
          }
        }catch{expected=null}
      }
    }else{
      try{
        expected=receiptHash({kind:row.kind,offerId:row.offer_id,actorA:row.actor_a,actorB:row.actor_b,summary:parsedSummary,issuedAt:row.issued_at})
      }catch{expected=null}
    }
    const valid=typeof expected==='string'&&timingSafeEqualHex(expected,row.terms_digest)
    return {valid,receipt:formatReceipt(row)}
  }
  function liveTraderAtShop(actorId){
    for(const ws of ctx.getWebSockets()){
      if(ws.readyState!==1)continue
      const a=ws.deserializeAttachment()
      if(account(a)&&a.user===actorId&&!a.trip&&nearCounter(a.player))return {ws,a}
    }
    return null
  }
  function expire(now){
    run("UPDATE shop_offers SET status='expired',updated_at=? WHERE offer_id IN (SELECT offer_id FROM shop_offers WHERE status='open' AND expires_at<=? ORDER BY expires_at LIMIT 256)",now,now)
    const dueOffer=first("SELECT min(expires_at) AS tick FROM shop_offers WHERE status='open'")?.tick
    const dueAuction=first("SELECT min(expires_at) AS tick FROM shop_auctions WHERE status='open' AND expires_at>?",now)?.tick
    const due=dueOffer!=null&&dueAuction!=null?Math.min(dueOffer,dueAuction):(dueOffer??dueAuction)
    if(due==null)return null
    return Math.max(now+100,due)
  }

  function applyNetSwaps(maker,taker,makerItems,takerItems,now){
    // Compute net delta per (owner, itemId) so same-item-both-sides and zero-balance
    // drains never violate CHECK(qty > 0) or double-count mid-swap.
    const deltas=new Map()
    const key=(o,i)=>o+'\0'+i
    const add=(o,i,d)=>deltas.set(key(o,i),(deltas.get(key(o,i))??0)+d)
    for(const {itemId,qty} of makerItems){
      if(balance(maker,itemId)<qty)return false
      add(maker,itemId,-qty)
      add(taker,itemId,qty)
    }
    for(const {itemId,qty} of takerItems){
      if(balance(taker,itemId)<qty)return false
      add(taker,itemId,-qty)
      add(maker,itemId,qty)
    }
    // Re-validate final balances before mutating anything.
    const planned=[]
    for(const [k,delta] of deltas){
      if(delta===0)continue
      const sep=k.indexOf('\0')
      const owner=k.slice(0,sep),itemId=k.slice(sep+1)
      const next=balance(owner,itemId)+delta
      if(next<0||!Number.isSafeInteger(next))return false
      planned.push([owner,itemId,next])
    }
    for(const [owner,itemId,next] of planned){
      setBalance(owner,itemId,next,now)
    }
    return true
  }

  function applyEscrowSwap(prevBidder,prevItems,nextBidder,nextItems,now){
    // Refund prior highest bidder and escrow new bidder atomically via net deltas.
    // Handles self-outbids cleanly without false insufficient-balance or CHECK violations.
    const deltas=new Map()
    const key=(o,i)=>o+'\0'+i
    const add=(o,i,d)=>deltas.set(key(o,i),(deltas.get(key(o,i))??0)+d)
    if(prevBidder&&prevItems){
      for(const {itemId,qty} of prevItems)add(prevBidder,itemId,qty)
    }
    if(nextBidder&&nextItems){
      for(const {itemId,qty} of nextItems)add(nextBidder,itemId,-qty)
    }
    const planned=[]
    for(const [k,delta] of deltas){
      if(delta===0)continue
      const sep=k.indexOf('\0')
      const owner=k.slice(0,sep),itemId=k.slice(sep+1)
      const next=balance(owner,itemId)+delta
      if(next<0||!Number.isSafeInteger(next))return false
      planned.push([owner,itemId,next])
    }
    for(const [owner,itemId,next] of planned){
      setBalance(owner,itemId,next,now)
    }
    return true
  }
  function debitEscrow(owner,items,now){
    for(const {itemId,qty} of items){
      if(balance(owner,itemId)<qty)return false
    }
    for(const {itemId,qty} of items){
      const next=balance(owner,itemId)-qty
      if(next<0||!Number.isSafeInteger(next))return false
      setBalance(owner,itemId,next,now)
    }
    return true
  }
  function creditEscrow(owner,items,now){
    for(const {itemId,qty} of items){
      const next=balance(owner,itemId)+qty
      if(!Number.isSafeInteger(next)||next<=0)throw Error('Invalid balance')
      setBalance(owner,itemId,next,now)
    }
  }

  function handle(a,m,now){
    if(!validRequest(m))return {error:'Invalid shop request.'}
    if(m.op==='catalog'){
      if(a.trip||!nearCounter(a.player))return {error:'Visit the shop counter.'}
      return catalog()
    }
    if(m.op==='auctions'){
      if(a.trip||!nearCounter(a.player))return {error:'Visit the shop counter.'}
      return listPublicAuctions()
    }
    if(!account(a))return {error:'Sign in to use the shop.'}
    const actor=a.user
    if(m.op==='verify_receipt')return readReceipt(actor,m.receiptId)
    if(a.trip||!nearCounter(a.player))return {error:'Visit the shop counter.'}
    if(m.op==='inventory')return inventory(actor,now)

    if(m.op==='craft'){
      if(typeof m.patternId!=='string'||!validItemId(m.patternId))return {error:'Pattern unavailable.'}
      if(typeof m.idempotencyKey!=='string'||!IDEM_RE.test(m.idempotencyKey))return {error:'Invalid idempotency key.'}
      const offerKey='craft:'+actor+':'+m.idempotencyKey
      const existing=first('SELECT * FROM shop_receipts WHERE offer_id=?',offerKey)
      if(existing)return {status:'completed',receipt:formatReceipt(existing)}
      const pat=first('SELECT * FROM shop_patterns WHERE pattern_id=? AND active=1',m.patternId)
      if(!pat)return {error:'Pattern unavailable.'}
      const recipe=JSON.parse(pat.recipe)
      for(const req of recipe){
        if(balance(actor,req.itemId)<req.qty)return {error:'Insufficient items.'}
      }
      for(const req of recipe){
        setBalance(actor,req.itemId,balance(actor,req.itemId)-req.qty,now)
      }
      setBalance(actor,pat.item_id,balance(actor,pat.item_id)+1,now)
      const summary={patternId:pat.pattern_id,consumed:recipe,crafted:[{itemId:pat.item_id,qty:1}]}
      const receiptId='rcp-'+crypto.randomUUID()
      const digest=receiptHash({kind:'craft',offerId:offerKey,actorA:actor,actorB:null,summary,issuedAt:now})
      run('INSERT INTO shop_receipts(receipt_id,kind,offer_id,actor_a,actor_b,terms_digest,summary,issued_at) VALUES(?,?,?,?,?,?,?,?)',
        receiptId,'craft',offerKey,actor,null,digest,JSON.stringify(summary),now)
      onComplete?.(actor,'craft',receiptId,now)
      return {status:'completed',receipt:formatReceipt(first('SELECT * FROM shop_receipts WHERE receipt_id=?',receiptId))}
    }

    if(m.op==='offer'){
      const taker=m.taker
      if(!address(taker)||taker===actor)return {error:'Invalid trading partner.'}
      if(typeof m.idempotencyKey!=='string'||!IDEM_RE.test(m.idempotencyKey))return {error:'Invalid idempotency key.'}
      const existing=first('SELECT * FROM shop_offers WHERE maker=? AND idempotency_key=?',actor,m.idempotencyKey)
      if(existing){
        if(existing.status==='completed'&&existing.receipt_id){
          return {status:'completed',offer:formatOffer(existing),receipt:formatReceipt(first('SELECT * FROM shop_receipts WHERE receipt_id=?',existing.receipt_id))}
        }
        return {status:existing.status,offer:formatOffer(existing)}
      }
      const makerItems=canonicalItems(m.makerItems)
      const takerItems=canonicalItems(m.takerItems)
      if(!makerItems||!takerItems)return {error:'Invalid trade items.'}
      const openCount=first("SELECT count(*) AS n FROM shop_offers WHERE maker=? AND status='open' AND expires_at>?",actor,now)?.n??0
      if(openCount>=MAX_OPEN_PER_MAKER)return {error:'Too many open offers.'}
      const rawTtl=m.ttlMs===undefined?DEFAULT_TTL_MS:m.ttlMs
      if(!Number.isFinite(rawTtl))return {error:'Invalid offer expiry.'}
      const ttl=Math.max(MIN_TTL_MS,Math.min(MAX_TTL_MS,Math.round(rawTtl)))
      const offerId='off-'+crypto.randomUUID()
      const expiresAt=now+ttl
      const termsDigest=termsHash({offerId,maker:actor,taker,makerItems,takerItems,expiresAt})
      run(`INSERT INTO shop_offers(offer_id,idempotency_key,maker,taker,maker_items,taker_items,terms_digest,maker_confirmed,taker_confirmed,status,expires_at,receipt_id,created_at,updated_at)
        VALUES(?,?,?,?,?,?,?,0,0,'open',?,NULL,?,?)`,
        offerId,m.idempotencyKey,actor,taker,JSON.stringify(makerItems),JSON.stringify(takerItems),termsDigest,expiresAt,now,now)
      return {status:'open',offer:formatOffer(first('SELECT * FROM shop_offers WHERE offer_id=?',offerId))}
    }

    if(m.op==='confirm'){
      if(typeof m.offerId!=='string'||!/^off-[0-9a-f-]{36}$/.test(m.offerId))return {error:'Offer not found.'}
      if(typeof m.termsDigest!=='string'||!DIGEST_RE.test(m.termsDigest))return {error:'Terms mismatch.'}
      const row=first('SELECT * FROM shop_offers WHERE offer_id=?',m.offerId)
      if(!row||(row.maker!==actor&&row.taker!==actor))return {error:'Offer not found.'}
      if(row.terms_digest!==m.termsDigest)return {error:'Terms mismatch.'}
      if(row.status==='completed'){
        const receipt=row.receipt_id?formatReceipt(first('SELECT * FROM shop_receipts WHERE receipt_id=?',row.receipt_id)):null
        return {status:'completed',offer:formatOffer(row),receipt}
      }
      if(row.status!=='open')return {error:'Offer is '+row.status+'.'}
      if(now>=row.expires_at){
        run("UPDATE shop_offers SET status='expired',updated_at=? WHERE offer_id=? AND status='open'",now,row.offer_id)
        return {error:'Offer expired.'}
      }
      const isMaker=row.maker===actor
      const makerConfirmed=isMaker?1:row.maker_confirmed
      const takerConfirmed=isMaker?row.taker_confirmed:1
      if(makerConfirmed===1&&takerConfirmed===1){
        const counterparty=isMaker?row.taker:row.maker
        if(!liveTraderAtShop(counterparty))return {error:'Both traders must be at the shop.'}
        const makerItems=JSON.parse(row.maker_items)
        const takerItems=JSON.parse(row.taker_items)
        const swapped=applyNetSwaps(row.maker,row.taker,makerItems,takerItems,now)
        if(!swapped)return {error:'Insufficient items.'}
        const receiptId='rcp-'+crypto.randomUUID()
        const summary={maker:row.maker,taker:row.taker,makerItems,takerItems}
        run('INSERT INTO shop_receipts(receipt_id,kind,offer_id,actor_a,actor_b,terms_digest,summary,issued_at) VALUES(?,?,?,?,?,?,?,?)',
          receiptId,'trade',row.offer_id,row.maker,row.taker,row.terms_digest,JSON.stringify(summary),now)
        run("UPDATE shop_offers SET maker_confirmed=1,taker_confirmed=1,status='completed',receipt_id=?,updated_at=? WHERE offer_id=? AND status='open'",
          receiptId,now,row.offer_id)
        onComplete?.(row.maker,'trade',receiptId,now)
        onComplete?.(row.taker,'trade',receiptId,now)
        const updated=formatOffer(first('SELECT * FROM shop_offers WHERE offer_id=?',row.offer_id))
        const receipt=formatReceipt(first('SELECT * FROM shop_receipts WHERE receipt_id=?',receiptId))
        return {status:'completed',offer:updated,receipt}
      }
      run(`UPDATE shop_offers SET ${isMaker?'maker_confirmed':'taker_confirmed'}=1,updated_at=? WHERE offer_id=? AND status='open'`,now,row.offer_id)
      return {status:'open',offer:formatOffer(first('SELECT * FROM shop_offers WHERE offer_id=?',row.offer_id))}
    }

    if(m.op==='revoke'){
      if(typeof m.offerId!=='string'||!/^off-[0-9a-f-]{36}$/.test(m.offerId))return {error:'Offer not found.'}
      const row=first('SELECT * FROM shop_offers WHERE offer_id=?',m.offerId)
      if(!row||(row.maker!==actor&&row.taker!==actor))return {error:'Offer not found.'}
      if(row.status==='completed'){
        const receipt=row.receipt_id?formatReceipt(first('SELECT * FROM shop_receipts WHERE receipt_id=?',row.receipt_id)):null
        return {status:'completed',offer:formatOffer(row),receipt}
      }
      if(row.status==='open'){
        run("UPDATE shop_offers SET status='revoked',updated_at=? WHERE offer_id=? AND status='open'",now,row.offer_id)
      }
      const updated=formatOffer(first('SELECT * FROM shop_offers WHERE offer_id=?',row.offer_id))
      return {status:updated.status,offer:updated}
    }

    if(m.op==='list_auction'){
      if(typeof m.idempotencyKey!=='string'||!IDEM_RE.test(m.idempotencyKey))return {error:'Invalid idempotency key.'}
      const existing=first('SELECT * FROM shop_auctions WHERE seller=? AND idempotency_key=?',actor,m.idempotencyKey)
      if(existing){
        const receipt=existing.receipt_id?formatReceipt(first('SELECT * FROM shop_receipts WHERE receipt_id=?',existing.receipt_id)):null
        return {status:existing.status,auction:formatAuctionForActor(existing,actor),...(receipt?{receipt}:{})}
      }
      const sellerItems=canonicalItems(m.sellerItems)
      const reserveItems=canonicalItems(m.reserveItems)
      if(!sellerItems||!reserveItems)return {error:'Invalid auction items.'}
      const openCount=first("SELECT count(*) AS n FROM shop_auctions WHERE seller=? AND status='open'",actor)?.n??0
      if(openCount>=MAX_OPEN_PER_MAKER)return {error:'Too many open auctions.'}
      const rawTtl=m.ttlMs===undefined?DEFAULT_TTL_MS:m.ttlMs
      if(!Number.isFinite(rawTtl))return {error:'Invalid auction expiry.'}
      const ttl=Math.max(MIN_TTL_MS,Math.min(MAX_TTL_MS,Math.round(rawTtl)))
      if(!debitEscrow(actor,sellerItems,now))return {error:'Insufficient items.'}
      const auctionId='auc-'+crypto.randomUUID()
      const expiresAt=now+ttl
      run(`INSERT INTO shop_auctions(auction_id,idempotency_key,seller,seller_items,reserve_items,highest_bidder,highest_bid_items,highest_bid_idem,bid_count,status,expires_at,receipt_id,created_at,updated_at)
        VALUES(?,?,?,?,?,NULL,NULL,NULL,0,'open',?,NULL,?,?)`,
        auctionId,m.idempotencyKey,actor,JSON.stringify(sellerItems),JSON.stringify(reserveItems),expiresAt,now,now)
      return {status:'open',auction:formatAuctionForActor(first('SELECT * FROM shop_auctions WHERE auction_id=?',auctionId),actor)}
    }

    if(m.op==='place_bid'){
      if(typeof m.auctionId!=='string'||!/^auc-[0-9a-f-]{36}$/.test(m.auctionId))return {error:'Auction not found.'}
      if(typeof m.idempotencyKey!=='string'||!IDEM_RE.test(m.idempotencyKey))return {error:'Invalid idempotency key.'}
      const existingBid=first('SELECT * FROM shop_auction_bids WHERE bidder=? AND idempotency_key=?',actor,m.idempotencyKey)
      if(existingBid){
        if(existingBid.auction_id!==m.auctionId)return {error:'Idempotency key already used.'}
        const cur=first('SELECT * FROM shop_auctions WHERE auction_id=?',existingBid.auction_id)
        return {status:cur?.status??'open',auction:formatAuctionForActor(cur,actor),bidId:existingBid.bid_id,idempotent:true}
      }
      const bidItems=canonicalItems(m.bidItems)
      if(!bidItems)return {error:'Invalid bid items.'}
      const row=first('SELECT * FROM shop_auctions WHERE auction_id=?',m.auctionId)
      if(!row)return {error:'Auction not found.'}
      if(row.status!=='open')return {error:'Auction is '+row.status+'.'}
      if(now>=row.expires_at)return {error:'Auction expired.'}
      if(row.seller===actor)return {error:'Cannot bid on your own auction.'}
      const reserveItems=JSON.parse(row.reserve_items)
      if(itemKeySet(bidItems)!==itemKeySet(reserveItems))return {error:'Bid items must match reserve units.'}
      const prevItems=row.highest_bid_items?JSON.parse(row.highest_bid_items):null
      const bidTotal=canonicalTotal(bidItems)
      const floorTotal=prevItems?canonicalTotal(prevItems):canonicalTotal(reserveItems)
      if(prevItems?bidTotal<=floorTotal:bidTotal<floorTotal){
        return {error:prevItems?'Bid must exceed current highest bid.':'Bid must meet reserve.'}
      }
      const ok=applyEscrowSwap(row.highest_bidder,prevItems,actor,bidItems,now)
      if(!ok)return {error:'Insufficient items.'}
      const bidId='bid-'+crypto.randomUUID()
      run('INSERT INTO shop_auction_bids(bid_id,auction_id,bidder,idempotency_key,bid_items,created_at) VALUES(?,?,?,?,?,?)',
        bidId,row.auction_id,actor,m.idempotencyKey,JSON.stringify(bidItems),now)
      run('UPDATE shop_auctions SET highest_bidder=?,highest_bid_items=?,highest_bid_idem=?,bid_count=bid_count+1,updated_at=? WHERE auction_id=? AND status=\'open\'',
        actor,JSON.stringify(bidItems),m.idempotencyKey,now,row.auction_id)
      const updated=first('SELECT * FROM shop_auctions WHERE auction_id=?',row.auction_id)
      return {status:'open',auction:formatAuctionForActor(updated,actor),bidId}
    }

    if(m.op==='settle_auction'){
      if(typeof m.auctionId!=='string'||!/^auc-[0-9a-f-]{36}$/.test(m.auctionId))return {error:'Auction not found.'}
      if(typeof m.idempotencyKey!=='string'||!IDEM_RE.test(m.idempotencyKey))return {error:'Invalid idempotency key.'}
      const row=first('SELECT * FROM shop_auctions WHERE auction_id=?',m.auctionId)
      if(!row)return {error:'Auction not found.'}
      if(row.status==='settled'){
        if(row.seller!==actor&&row.highest_bidder!==actor)return {error:'Auction not found.'}
        const receipt=row.receipt_id?formatReceipt(first('SELECT * FROM shop_receipts WHERE receipt_id=?',row.receipt_id)):null
        return {status:'settled',auction:formatAuctionForActor(row,actor),receipt}
      }
      if(row.status!=='open')return {error:'Auction is '+row.status+'.'}
      const isSeller=row.seller===actor
      const isWinner=row.highest_bidder!==null&&row.highest_bidder===actor
      const expired=now>=row.expires_at
      if(!row.highest_bidder){
        if(!expired)return {error:'Auction has no bids; cancel instead.'}
        if(!isSeller)return {error:'Only the seller can reclaim an unbid auction.'}
        creditEscrow(row.seller,JSON.parse(row.seller_items),now)
        run("UPDATE shop_auctions SET status='cancelled',updated_at=? WHERE auction_id=? AND status='open'",now,row.auction_id)
        return {status:'cancelled',auction:formatAuctionForActor(first('SELECT * FROM shop_auctions WHERE auction_id=?',row.auction_id),actor)}
      }
      if(!expired&&!isSeller)return {error:'Auction has not expired.'}
      if(!isSeller&&!isWinner)return {error:'Auction not found.'}
      const sellerItems=JSON.parse(row.seller_items)
      const bidItems=JSON.parse(row.highest_bid_items)
      creditEscrow(row.highest_bidder,sellerItems,now)
      creditEscrow(row.seller,bidItems,now)
      const offerKey='auction:'+row.auction_id
      const summary={auctionId:row.auction_id,seller:row.seller,winner:row.highest_bidder,sellerItems,bidItems}
      const receiptId='rcp-'+crypto.randomUUID()
      const digest=receiptHash({kind:'auction',offerId:offerKey,actorA:row.seller,actorB:row.highest_bidder,summary,issuedAt:now})
      run('INSERT INTO shop_receipts(receipt_id,kind,offer_id,actor_a,actor_b,terms_digest,summary,issued_at) VALUES(?,?,?,?,?,?,?,?)',
        receiptId,'auction',offerKey,row.seller,row.highest_bidder,digest,JSON.stringify(summary),now)
      run("UPDATE shop_auctions SET status='settled',receipt_id=?,updated_at=? WHERE auction_id=? AND status='open'",
        receiptId,now,row.auction_id)
      onComplete?.(row.seller,'auction',receiptId,now)
      onComplete?.(row.highest_bidder,'auction',receiptId,now)
      const updated=formatAuctionForActor(first('SELECT * FROM shop_auctions WHERE auction_id=?',row.auction_id),actor)
      const receipt=formatReceipt(first('SELECT * FROM shop_receipts WHERE receipt_id=?',receiptId))
      return {status:'settled',auction:updated,receipt}
    }

    if(m.op==='cancel_auction'){
      if(typeof m.auctionId!=='string'||!/^auc-[0-9a-f-]{36}$/.test(m.auctionId))return {error:'Auction not found.'}
      if(typeof m.idempotencyKey!=='string'||!IDEM_RE.test(m.idempotencyKey))return {error:'Invalid idempotency key.'}
      const row=first('SELECT * FROM shop_auctions WHERE auction_id=?',m.auctionId)
      if(!row||row.seller!==actor)return {error:'Auction not found.'}
      if(row.status==='cancelled'){
        return {status:'cancelled',auction:formatAuctionForActor(row,actor)}
      }
      if(row.status!=='open')return {error:'Auction is '+row.status+'.'}
      if(row.bid_count>0||row.highest_bidder!==null)return {error:'Cannot cancel an auction with bids.'}
      creditEscrow(row.seller,JSON.parse(row.seller_items),now)
      run("UPDATE shop_auctions SET status='cancelled',updated_at=? WHERE auction_id=? AND status='open'",now,row.auction_id)
      return {status:'cancelled',auction:formatAuctionForActor(first('SELECT * FROM shop_auctions WHERE auction_id=?',row.auction_id),actor)}
    }

    return {error:'Invalid shop request.'}
  }

  function dispatch(ws,m,now=Date.now()){
    if(ws.readyState!==1||!Number.isSafeInteger(m?.request)||m.request<1)return
    let reply
    try{
      const a=ws.deserializeAttachment()
      reply=storage.transactionSync(()=>handle(a,m,now))
    }catch{
      // Never leak SQL errors or private balances into socket logs.
      reply={error:'Shop unavailable.'}
    }
    try{ws.send(JSON.stringify({type:'shop',request:m.request,...reply}))}catch{/* peer closed */}
  }

  return {dispatch,expire,creditItem,catalog,inventory,readReceipt,auctions:listPublicAuctions}
}
