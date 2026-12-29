// Optional projection for an append-only, public ID events database.
// Resolve the authenticated viewer and normalize the target before querying.
// Never use a request parameter as the authenticated actor.
const positive=n=>Number.isSafeInteger(n)&&n>0
const names=v=>typeof v==='string' && v.length>0 && v.length<=1024
const check=ok=>{if(!ok)throw Error('Invalid actor-target cursor')}

// Build under a write lock only in a disposable database or a maintenance
// window. Public events exist before post_context is attached by the Worker.
export function indexActorTargets(db) {
  db.exec('BEGIN IMMEDIATE')
  try {
    db.exec(`
      CREATE TABLE IF NOT EXISTS super_actor_target(
        actor TEXT NOT NULL,target TEXT NOT NULL,seq INTEGER NOT NULL,
        PRIMARY KEY(actor,target,seq)
      ) WITHOUT ROWID;
      CREATE TRIGGER IF NOT EXISTS super_actor_target_append
        AFTER INSERT ON post_context WHEN new.target IS NOT NULL BEGIN
          INSERT OR IGNORE INTO super_actor_target(actor,target,seq)
            SELECT actor,new.target,seq FROM events WHERE seq=new.seq;
        END;
      INSERT OR IGNORE INTO super_actor_target(actor,target,seq)
        SELECT e.actor,c.target,e.seq FROM post_context c JOIN events e ON c.seq=e.seq
        WHERE c.target IS NOT NULL;
      COMMIT;`)
  } catch(error) {
    db.exec('ROLLBACK')
    throw error
  }
}

export function intersectionQuery({actor,target,before,after,through,limit=25},indexed=true) {
  check(names(actor)&&names(target)&&positive(through)&&positive(limit)&&limit<=50)
  check(before===undefined||after===undefined)
  check(before===undefined||positive(before))
  check(after===undefined||positive(after))
  const forward=after!==undefined
  const order=forward?'ASC':'DESC'
  const first=forward?after:0
  const last=before===undefined?through:Math.min(through,before-1)
  const filter=indexed?`SELECT seq FROM super_actor_target
    WHERE actor=? AND target=? AND seq>? AND seq<=?`:
    `SELECT e.seq FROM events e INDEXED BY event_actor
      CROSS JOIN post_context c ON c.seq=e.seq
      WHERE e.actor=? AND c.target=? AND e.seq>? AND e.seq<=?`
  // Recheck both original predicates before returning any result. A stale
  // projection cannot substitute another actor, even on an interrupted refresh.
  const sql=`SELECT e.seq,e.room,e.id,e.actor,e.created,c.target
    FROM (${filter} ORDER BY 1 ${order} LIMIT ?) AS hit
    CROSS JOIN events e ON e.seq=hit.seq
    CROSS JOIN post_context c ON c.seq=hit.seq
    WHERE e.actor=? AND c.target=? ORDER BY e.seq ${order}`
  return {sql,args:[actor,target,first,last,limit+1,actor,target],limit,forward,through}
}
export function intersectionPage(db,query,indexed=true) {
  const {sql,args,limit,forward,through}=intersectionQuery(query,indexed)
  const rows=db.prepare(sql).all(...args)
  const items=rows.slice(0,limit)
  const cursor=rows.length>limit ? {...query,through,[forward?'after':'before']:items.at(-1).seq}:null
  return {items,cursor}
}

export function hasActorTargetIndex(db) {
  const row=db.prepare("SELECT 1 FROM sqlite_master WHERE type='table' AND name='super_actor_target' LIMIT 1").get()
  return Boolean(row)
}

export function countActorTarget(db,{actor,target,through},indexed=true) {
  check(names(actor)&&names(target)&&positive(through))
  const filter=indexed?`SELECT seq FROM super_actor_target
    WHERE actor=? AND target=? AND seq<=?`:
    `SELECT e.seq FROM events e INDEXED BY event_actor
      CROSS JOIN post_context c ON c.seq=e.seq
      WHERE e.actor=? AND c.target=? AND e.seq<=?`
  const sql=`SELECT COUNT(*) AS n
    FROM (${filter}) AS hit
    CROSS JOIN events e ON e.seq=hit.seq
    CROSS JOIN post_context c ON c.seq=hit.seq
    WHERE e.actor=? AND c.target=?`
  const row=db.prepare(sql).get(actor,target,through,actor,target)
  return Number(row?.n??0)
}
