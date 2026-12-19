import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";
import {contactResponse} from "./social.mjs";
import { readFeed } from "./graph.mjs";
import { visiblePageActivity } from "./pages.mjs";
import { personID, validAbout, validAvatar, validHue, validName } from "../player/club/identity.mjs";

export const peoplePath="/try/community/profiles";
const reply=(data,status=200)=>Response.json(data,{status,headers:{"cache-control":"private, no-store"}});
const problem=(error,status=400)=>reply({error},status);
const exact=(data,keys)=>Object.keys(data).every(k=>keys.includes(k));
const name=value=>typeof value==="string" && value.length<=48 ? value.normalize("NFC").trim() : null;

const viewerFor=actor=>!actor.guest && personID(actor.id) ? actor.id : null;
const changed=()=>problem("Your active ID changed. Reopen the profile.",409);

// The public D1 feed contains only published events. Never use subject as
// authority over private data. After D1, recheck the live session, then
// perform all membership tests and private projections in the same turn.
async function activity(request,storage,accounts,graph,viewer,subject){
  const items=[];
  let publicUnavailable=!graph;
  if(graph){
    try {
      const query=new URLSearchParams({feed:"mine",limit:"12"});
      const feed=await readFeed(graph,query,subject);
      for(const row of feed.items){
        if(row.actor!==subject)continue;
        items.push({kind:"post",id:row.id,created:row.created,room:row.room,
          text:(row.label||row.text||"").slice(0,180),target:row.target});
      }
    } catch {publicUnavailable=true;}
  }
  if(viewerFor(await accounts.actor(request))!==viewer)return changed();
  const sql=(q,...args)=>storage.sql.exec(q,...args).toArray();
  if(viewer && sql("SELECT 1 FROM sqlite_master WHERE type='table' AND name='circle_posts'").length){
    sql("CREATE INDEX IF NOT EXISTS circle_profile ON circle_posts(circle,actor,created)");
    const rows=sql(`SELECT c.name AS name, substr(p.text,1,180) AS text, p.created AS created
      FROM circle_members m JOIN circles c ON c.id=m.circle
      JOIN circle_posts p ON p.circle=m.circle
      WHERE m.actor=? AND p.actor=? ORDER BY p.created DESC LIMIT 12`,viewer,subject);
    for(const row of rows)items.push({kind:"group",...row});
  }
  for(const page of visiblePageActivity(storage,viewer,subject)){
    const {id,title,scope,verb,updated}=page;
    items.push({kind:"page",id,title,scope,verb,created:updated});
  }
  items.sort((a,b)=>b.created-a.created);
  return reply({viewer,items:items.slice(0,12),publicUnavailable});
}

// The current session supplies the viewer. Linked accounts never inherit
// names, colors or private nicknames. Graph objects only store canonical IDs.
export async function peopleResponse(request,storage,accounts,admit,graph=null,notify=null) {
  if (request.method!=="POST") return problem("Use POST.",405);
  if (request.headers.get("origin")!==new URL(request.url).origin ||
      request.headers.get("content-type")?.split(";")[0]!=="application/json")
    return problem("Use Launchpad to edit names.",403);
  let data;
  try {
    data = await readBoundedJson(request, 8192);
  } catch (err) {
    if (err instanceof BoundedBodyError && err.status === 413) return problem("Request is too large.", 413);
    return problem("Invalid request.");
  }
  if (!data || typeof data!=="object" || Array.isArray(data)) return problem("Invalid request.");
  const {op,ids,owner,subject,hue}=data;
  if (op==="lookup") {
    if (!exact(data,["op","ids"]) || !Array.isArray(ids) || !ids.length || ids.length>48 || !ids.every(personID))
      return problem("Choose up to 48 IDs.");
  } else if (op==="contacts") {
    if (!exact(data,["op","owner"])) return problem("Only request your own nicknames.");
  } else if (op==="activity") {
    if (!exact(data,["op","owner","subject"]) || !personID(subject)) return problem("Choose a profile.");
  } else if (op!=="profile" && op!=="pet" && op!=="social") return problem("Unknown profile action.");

  // Resolve the short-lived session after reading the entire command. SQL below
  // runs without awaiting any other I/O between authorization and persistence.
  const viewer=viewerFor(await accounts.actor(request));
  if (op==="activity") {
    if (owner!==viewer) return changed();
    return activity(request,storage,accounts,graph,viewer,subject);
  }
  if (op!=="lookup" && (!viewer || owner!==viewer)) return changed();
  if (op==="social") return contactResponse(storage,viewer,admit,data,reply,problem,notify);
  const sql=(q,...args)=>storage.sql.exec(q,...args).toArray();
  sql("CREATE TABLE IF NOT EXISTS display_profiles(id TEXT PRIMARY KEY, alias TEXT NOT NULL, hue INTEGER)");
  sql("CREATE TABLE IF NOT EXISTS private_names(owner TEXT, subject TEXT, pet TEXT NOT NULL, PRIMARY KEY(owner,subject))");
  sql("CREATE TABLE IF NOT EXISTS profile_cards(id TEXT PRIMARY KEY, avatar TEXT NOT NULL, about TEXT NOT NULL)");
  if (op==="contacts") {
    // Only this ID's explicit nicknames. The pasted URI never leaves the client.
    const contacts=sql("SELECT subject AS id,pet FROM private_names WHERE owner=? ORDER BY subject LIMIT 501",viewer);
    return reply({viewer,contacts:contacts.slice(0,500),more:contacts.length>500});
  }
  let targets;
  if (op==="lookup") targets=[...new Set(ids)];
  else if (op==="profile") {
    const alias=name(data.alias);
    if (!exact(data,["op","owner","alias","hue","avatar","about"]) || (alias!=="" && !validName(alias)) || !(hue===null || validHue(hue)))
      return problem("Use up to 20 letters, numbers, spaces, periods, underscores or dashes and a valid hue.");
    const {avatar,about}=data;
    if (avatar!==undefined && !validAvatar(avatar)) return problem("Choose a valid picture.");
    if (about!==undefined && !validAbout(about)) return problem("Use up to 180 characters on one line.");
    if (!admit(viewer)) return problem("Please wait a minute before editing again.",429);
    // Games edit only the public name and hue. Preserve fields absent
    // from older clients, and allow each field to be cleared explicitly.
    if (avatar!==undefined || about!==undefined) {
      const prior=sql("SELECT * FROM profile_cards WHERE id=?",viewer)[0];
      const image=avatar??prior?.avatar??"",bio=about?.trim()??prior?.about??"";
      if (!image && !bio) sql("DELETE FROM profile_cards WHERE id=?",viewer);
      else sql("INSERT OR REPLACE INTO profile_cards VALUES(?,?,?)",viewer,image,bio);
    }
    if (alias==="" && hue===null) sql("DELETE FROM display_profiles WHERE id=?",viewer);
    else sql("INSERT INTO display_profiles VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET alias=excluded.alias,hue=excluded.hue",viewer,alias,hue);
    targets=[viewer];
  } else {
    const pet=name(data.pet);
    if (!exact(data,["op","owner","subject","pet"]) || !personID(subject) || subject===viewer ||
        (pet!=="" && !validName(pet))) return problem("Choose another ID and a valid nickname.");
    if (!admit(viewer)) return problem("Please wait a minute before editing again.",429);
    if (pet==="") sql("DELETE FROM private_names WHERE owner=? AND subject=?",viewer,subject);
    else {
      const exists=sql("SELECT 1 FROM private_names WHERE owner=? AND subject=?",viewer,subject).length>0;
      if (!exists && sql("SELECT count(*) AS n FROM private_names WHERE owner=?",viewer)[0].n>=500) {
        return problem("Contact nickname limit reached. Clear an entry first.",422);
      }
      sql("INSERT INTO private_names VALUES(?,?,?) ON CONFLICT(owner,subject) DO UPDATE SET pet=excluded.pet",viewer,subject,pet);
    }
    targets=[subject];
  }
  const where=targets.map(()=>"?").join(",");
  const profiles=new Map(sql("SELECT * FROM display_profiles WHERE id IN ("+where+")",...targets).map(r=>[r.id,r]));
  const cards=new Map(sql("SELECT * FROM profile_cards WHERE id IN ("+where+")",...targets).map(r=>[r.id,r]));
  const privateNames=viewer ? new Map(sql("SELECT subject,pet FROM private_names WHERE owner=? AND subject IN ("+where+")",
    viewer,...targets).map(r=>[r.subject,r.pet])) : new Map();
  return reply({viewer,people:targets.map(id=>({
    id,alias:profiles.get(id)?.alias||"",hue:profiles.get(id)?.hue??null,
    ...(cards.get(id)?.avatar?{avatar:cards.get(id).avatar}:{}),
    ...(cards.get(id)?.about?{about:cards.get(id).about}:{}),
    ...(privateNames.has(id)?{pet:privateNames.get(id)}:{}),
  }))});
}
