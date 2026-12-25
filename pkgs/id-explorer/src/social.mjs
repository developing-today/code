// Only called by peopleResponse after validating origin, body size and the
// unlinked session viewer. Nothing here participates in public activity or feeds.
import {personID} from "../player/club/identity.mjs";

const uuid = x => typeof x === "string" && /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/.test(x);
const fields = {
  directory: [], status: ["subject"], follow: ["subject"], unfollow: ["subject"],
  invite: ["subject"], accept: ["subject","ticket"], dismiss: ["subject","ticket"],
  block: ["subject"], unblock: ["subject"], disconnect: ["subject","ticket"],
  read: ["subject","ticket","before"], send: ["subject","ticket","text","nonce"],
};

export function contactResponse(storage,viewer,admit,data,reply,problem,notify){
  const {action,subject,ticket,nonce,text,before}=data;
  if (typeof action!=="string" || !Object.hasOwn(fields,action) ||
      !Object.keys(data).every(k=>["op","owner","action",...fields[action]].includes(k)) ||
      (action!=="directory" && (!personID(subject) || subject===viewer)) ||
      (fields[action].includes("ticket") && !uuid(ticket)) ||
      (before!==undefined && !(Number.isSafeInteger(before) && before>0)))
    return problem("Choose a valid contact and action.");
  if (action==="send" && (!uuid(nonce) || typeof text!=="string" || !text.trim() ||
      text.length>1500 || new TextEncoder().encode(text).length>4096 || /[\0-\x08\x0b\x0c\x0e-\x1f]/.test(text)))
    return problem("Write a message of up to 1,500 characters and 4 KiB.");
  if (!["directory","status","read"].includes(action) && !admit(viewer))
    return problem("Too many actions. Try again in a minute.",429);
  const sql=(q,...args)=>storage.sql.exec(q,...args).toArray();
  let notice=null;
  const result=storage.transactionSync(()=>{
    sql(`CREATE TABLE IF NOT EXISTS social_edges(
      owner TEXT, peer TEXT, blocked INTEGER NOT NULL, PRIMARY KEY(owner,peer))`);
    sql(`CREATE TABLE IF NOT EXISTS social_pairs(
      a TEXT, b TEXT, sender TEXT, ticket TEXT NOT NULL, accepted INTEGER NOT NULL,
      recent INTEGER NOT NULL, PRIMARY KEY(a,b))`);
    sql("CREATE INDEX IF NOT EXISTS social_recipient ON social_pairs(b)");
    sql(`CREATE TABLE IF NOT EXISTS social_messages(
      id INTEGER PRIMARY KEY AUTOINCREMENT, a TEXT, b TEXT, sender TEXT, nonce TEXT, text TEXT,
      created INTEGER NOT NULL, UNIQUE(a,b,sender,nonce))`);
    sql("CREATE INDEX IF NOT EXISTS social_history ON social_messages(a,b,id)");
    if (action==="directory"){
      const edges=sql("SELECT peer AS id,blocked FROM social_edges WHERE owner=? ORDER BY peer",viewer);
      const pairs=sql(`SELECT CASE WHEN a=? THEN b ELSE a END AS id, sender,accepted,ticket,recent
        FROM social_pairs WHERE a=? OR b=? ORDER BY recent DESC`,viewer,viewer,viewer);
      return reply({viewer,edges,pairs});
    }
    const [a,b]=[viewer,subject].sort();
    const pair=()=>sql("SELECT sender,ticket,accepted FROM social_pairs WHERE a=? AND b=?",a,b)[0];
    const edge=()=>sql("SELECT blocked FROM social_edges WHERE owner=? AND peer=?",viewer,subject)[0];
    const state=()=>reply({viewer,subject,following:edge()?.blocked===0,blocked:edge()?.blocked===1,pair:pair()??null});
    if (action==="status")return state();
    const denied=()=>problem("This action is unavailable. Refresh the profile.",403);
    const full=()=>problem("Contact limit reached. Remove an entry first.",422);
    const link=pair();
    if (action==="unfollow" || action==="unblock"){
      sql("DELETE FROM social_edges WHERE owner=? AND peer=? AND blocked=?",viewer,subject,Number(action==="unblock"));
      return state();
    }
    if (action==="block"){
      if (!edge()?.blocked && sql("SELECT count(*) AS n FROM social_edges WHERE owner=? AND blocked=1",viewer)[0].n>=500)return full();
      const subjectBlockedViewer=sql("SELECT 1 FROM social_edges WHERE owner=? AND peer=? AND blocked=1",subject,viewer).length>0;
      const hadPair=Boolean(link);
      sql("INSERT OR REPLACE INTO social_edges VALUES(?,?,1)",viewer,subject);
      sql("DELETE FROM social_pairs WHERE a=? AND b=?",a,b);
      // Never disclose a private block action to the blocked target or allow a
      // blocked sender to harass the blocker via repeated block/unblock events.
      notice=[{actors:[viewer],event:{type:"social",action:"block",from:viewer,subject}}];
      if (hadPair && !subjectBlockedViewer) {
        notice.push({actors:[subject],event:{type:"social",action:"disconnect",subject:viewer}});
      }
      return state();
    }
    if (edge()?.blocked)return denied();
    // A private bookmark conveys no access and never reveals another person's block list.
    if (action==="follow"){
      if (!edge() && sql("SELECT count(*) AS n FROM social_edges WHERE owner=? AND blocked=0",viewer)[0].n>=250)return full();
      sql("INSERT OR IGNORE INTO social_edges VALUES(?,?,0)",viewer,subject);
      return state();
    }
    if (sql("SELECT 1 FROM social_edges WHERE owner=? AND peer=? AND blocked=1",subject,viewer).length)return denied();
    if (action==="invite"){
      if (link)return state();
      const count=id=>sql("SELECT count(*) AS n FROM social_pairs WHERE a=? OR b=?",id,id)[0].n;
      if (count(viewer)>=250)return full();
      if (count(subject)>=250)return denied();
      sql("INSERT INTO social_pairs VALUES(?,?,?,?,0,?)",a,b,viewer,crypto.randomUUID(),Date.now());
      notice={actors:[viewer,subject],event:{type:"social",action:"invite",from:viewer,subject}};
      return state();
    }
    // Accept and remove only the exact request that was displayed. A stale
    // tab cannot accept a replacement request or post to a new friendship.
    if (!link || ticket!==link.ticket)return denied();
    if (action==="accept"){
      if (link.sender===viewer || link.accepted)return denied();
      sql("UPDATE social_pairs SET accepted=1,recent=? WHERE a=? AND b=?",Date.now(),a,b);
      notice={actors:[viewer,subject],event:{type:"social",action:"accept",from:viewer,subject,ticket}};
      return state();
    }
    if (action==="dismiss" || action==="disconnect"){
      if (Boolean(link.accepted)!==(action==="disconnect"))return denied();
      sql("DELETE FROM social_pairs WHERE a=? AND b=?",a,b);
      notice={actors:[viewer,subject],event:{type:"social",action,from:viewer,subject,ticket}};
      return state();
    }
    if (!link.accepted)return denied();
    if (action==="send"){
      const prior=sql("SELECT text FROM social_messages WHERE a=? AND b=? AND sender=? AND nonce=?",a,b,viewer,nonce)[0];
      if (prior && prior.text!==text)return problem("Choose a new message.",422);
      if (!prior){
        const now=Date.now();
        sql("INSERT INTO social_messages(a,b,sender,nonce,text,created) VALUES(?,?,?,?,?,?)",a,b,viewer,nonce,text,now);
        sql(`DELETE FROM social_messages WHERE a=? AND b=? AND id NOT IN (
          SELECT id FROM social_messages WHERE a=? AND b=? ORDER BY id DESC LIMIT 500)`,a,b,a,b);
        sql("UPDATE social_pairs SET recent=? WHERE a=? AND b=?",now,a,b);
        notice={actors:[viewer,subject],event:{type:"social",action:"send",from:viewer,subject,ticket}};
      }
    }
    const rows=sql(`SELECT id,sender,text,created FROM social_messages WHERE a=? AND b=?
      AND id<? ORDER BY id DESC LIMIT 41`,a,b,before??Number.MAX_SAFE_INTEGER);
    const messages=rows.slice(0,40).reverse();
    return reply({viewer,subject,ticket,messages,before:rows.length>40?messages[0].id:null});
  });
  if (notice && notify) {
    for (const item of Array.isArray(notice) ? notice : [notice]) {
      try { notify(item.actors, item.event); } catch { /* Best-effort live notification. */ }
    }
  }
  return result;
}
