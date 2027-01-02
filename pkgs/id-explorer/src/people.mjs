import {decodePortrait,validPortrait,portraitSVG} from "../community/portraits.mjs";
import {symbols,pickedColor} from "../player/club/identity.mjs";
import { BoundedBodyError, readBoundedJson } from "./bounded-body.mjs";
import {contactResponse} from "./social.mjs";
import { readFeed } from "./graph.mjs";
import { visiblePageActivity } from "./pages.mjs";
import { defaultAlias, personID, trueColor, validAbout, validAvatar, validHue, validName } from "../player/club/identity.mjs";
import { invalidateLeagueCache } from "./league.mjs";
import { getUserUsage } from "./catalog.mjs";

export const peoplePath="/try/community/profiles";
export const MAX_NICKNAMES=12;
export const MAX_NICKNAME_APPS=32;
const APP_ID_RE=/^[a-z0-9][a-z0-9._-]{0,47}$/;
const UNSAFE_KEYS=new Set(["__proto__","constructor","prototype"]);

const reply=(data,status=200)=>Response.json(data,{status,headers:{"cache-control":"private, no-store"}});
const problem=(error,status=400)=>reply({error},status);
const exact=(data,keys)=>Object.keys(data).every(k=>keys.includes(k));
const name=value=>typeof value==="string" && value.length<=48 ? value.normalize("NFC").trim() : null;
const UNSAFE_DESC_RE=/[\p{Cc}\p{Cs}\p{Bidi_Control}\u200B\u2060\uFEFF\u2028\u2029]/u;
export const MAX_DESCRIPTION=1000;
export function normalizeDescription(value){
  if(typeof value!=="string")return {ok:false,error:"Description must be text."};
  const clean=value.normalize("NFC").replaceAll("\r\n","\n").trim();
  if(clean.length>MAX_DESCRIPTION)return {ok:false,error:"Use up to "+MAX_DESCRIPTION+" characters for your description."};
  if(UNSAFE_DESC_RE.test(clean.replaceAll("\n","")))return {ok:false,error:"Remove control or hidden direction characters from your description."};
  return {ok:true,value:clean};
}

export function maskId(){ return ""; }
export function maskName(){ return "Player"; }

export function normalizeNicknames(input){
  if(!Array.isArray(input))return {ok:false,error:"Nicknames must be a list."};
  if(input.length>MAX_NICKNAMES)return {ok:false,error:"Use up to "+MAX_NICKNAMES+" nicknames."};
  const out=[],seen=new Set();
  for(const raw of input){
    const value=name(raw);
    if(value===null || value==="" || !validName(value)){
      return {ok:false,error:"Each nickname must be 1 to 20 letters, numbers, spaces, periods, underscores or dashes."};
    }
    if(seen.has(value))continue;
    seen.add(value);
    out.push(value);
  }
  return {ok:true,value:out};
}

export function normalizeShowTrueNameByApp(input){
  if(!input || typeof input!=="object" || Array.isArray(input)){
    return {ok:false,error:"App visibility settings must be a map."};
  }
  const keys=Object.keys(input);
  if(keys.length>MAX_NICKNAME_APPS){
    return {ok:false,error:"Configure up to "+MAX_NICKNAME_APPS+" apps."};
  }
  const out=Object.create(null);
  for(const key of keys){
    if(UNSAFE_KEYS.has(key) || !APP_ID_RE.test(key)){
      return {ok:false,error:"Invalid app identifier."};
    }
    const val=input[key];
    if(typeof val!=="boolean"){
      return {ok:false,error:"App visibility values must be true or false."};
    }
    out[key]=val;
  }
  return {ok:true,value:{...out}};
}

export function resolveDisplayIdentity(profile,{appId=null,streamerMode=false}={}){
  const id=typeof profile?.id==="string"?profile.id:"";
  if(streamerMode){
    const name=profile?.pet?.trim() || profile?.defaultNickname?.trim() ||
      (personID(id)?defaultAlias(trueColor(id)):"Player");
    return {name,id:"",masked:true,source:"streamer",showTrueName:false};
  }
  const pet=typeof profile?.pet==="string"?profile.pet.trim():"";
  if(pet)return {name:pet,id,masked:false,source:"pet",showTrueName:false};
  const alias=typeof profile?.alias==="string"?profile.alias.trim():"";
  const generated=personID(id)?defaultAlias(trueColor(id)):"";
  const trueName=(typeof profile?.trueName==="string" && profile.trueName.trim()) || alias || generated;
  const map=profile?.showTrueNameByApp && typeof profile.showTrueNameByApp==="object" ? profile.showTrueNameByApp : null;
  const showTrueName=Boolean(appId && map && Object.hasOwn(map,appId) && map[appId]===true);
  if(showTrueName && trueName){
    return {name:trueName,id,masked:false,source:"true-name",showTrueName:true};
  }
  const defaultNickname=typeof profile?.defaultNickname==="string"?profile.defaultNickname.trim():"";
  if(defaultNickname){
    return {name:defaultNickname,id,masked:false,source:"nickname",showTrueName:false};
  }
  if(alias)return {name:alias,id,masked:false,source:"alias",showTrueName:false};
  return {name:generated,id,masked:false,source:"generated",showTrueName:false};
}

function parseJsonField(raw,fallback){
  if(typeof raw!=="string" || !raw)return fallback;
  try{
    const parsed=JSON.parse(raw);
    return parsed ?? fallback;
  }catch{return fallback;}
}

const viewerFor=actor=>!actor.guest && personID(actor.id) ? actor.id : null;
const changed=()=>problem("Your active ID changed. Reopen the profile.",409);

// The public D1 feed contains only published events. Never use subject as
// authority over private data. After D1, recheck the live session, then
// perform all membership tests and private projections in the same turn.
async function activity(request,storage,accounts,graph,viewer,subject,visible){
  const withheld=()=>reply({viewer,items:[],publicUnavailable:true});
  if (!visible(subject)) return withheld();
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
  if (!visible(subject)) return withheld();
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
export async function peopleResponse(request,storage,accounts,admit,graph=null,notify=null,profileVisible=null) {
  if (request.method!=="POST") return problem("Use POST.",405);
  if (request.headers.get("origin")!==new URL(request.url).origin ||
      request.headers.get("content-type")?.split(";")[0]!=="application/json")
    return problem("Use Launchpad to edit names.",403);
  let data;
  try {
    data = await readBoundedJson(request, 16384);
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
  // The private host can suppress discovery without destroying profile
  // data, the owner's own editor or a viewer's private nicknames.
  const visible = id => id===viewer || profileVisible===null || profileVisible(id)===true;
  if (op==="activity") {
    if (owner!==viewer) return changed();
    return activity(request,storage,accounts,graph,viewer,subject,visible);
  }
  if (op!=="lookup" && (!viewer || owner!==viewer)) return changed();
  if (op==="social") return contactResponse(storage,viewer,admit,data,reply,problem,notify);
  const sql=profileTables(storage);
  if (op==="contacts") {
    // Only this ID's explicit nicknames. The pasted URI never leaves the client.
    const contacts=sql("SELECT subject AS id,pet FROM private_names WHERE owner=? ORDER BY subject LIMIT 501",viewer);
    return reply({viewer,contacts:contacts.slice(0,500),more:contacts.length>500});
  }
  let targets;
  if (op==="lookup") targets=[...new Set(ids)];
  else if (op==="profile") {
    const alias=name(data.alias);
    if (!exact(data,["op","owner","alias","hue","avatar","about","description","nicknames","defaultNickname","showTrueNameByApp"]) ||
        (alias!=="" && !validName(alias)) || !(hue===null || validHue(hue)))
      return problem("Use up to 20 letters, numbers, spaces, periods, underscores or dashes and a valid hue.");
    const {avatar,about,description,nicknames,defaultNickname,showTrueNameByApp}=data;
    if (avatar!==undefined && !validAvatar(avatar)) return problem("Choose a valid picture.");
    if (about!==undefined && !validAbout(about)) return problem("Use up to 180 characters on one line.");
    let parsedDescription;
    if (description!==undefined) {
      const checked=normalizeDescription(description);
      if (!checked.ok) return problem(checked.error);
      parsedDescription=checked.value;
    }
    let parsedNicknames,parsedDefault,parsedVisibility;
    if (nicknames!==undefined) {
      const checked=normalizeNicknames(nicknames);
      if (!checked.ok) return problem(checked.error);
      parsedNicknames=checked.value;
    }
    if (defaultNickname!==undefined) {
      const trimmed=name(defaultNickname);
      if (trimmed===null || (trimmed!=="" && !validName(trimmed))) {
        return problem("Choose a valid default nickname.");
      }
      parsedDefault=trimmed;
    }
    if (showTrueNameByApp!==undefined) {
      const checked=normalizeShowTrueNameByApp(showTrueNameByApp);
      if (!checked.ok) return problem(checked.error);
      parsedVisibility=checked.value;
    }
    if (!admit(viewer)) return problem("Please wait a minute before editing again.",429);
    // Validate and persist optional multi-nickname and per-app true-name visibility fields.
    if (parsedNicknames!==undefined || parsedDefault!==undefined || parsedVisibility!==undefined) {
      const prior=sql("SELECT * FROM profile_identities WHERE id=?",viewer)[0];
      const nextNicknames=parsedNicknames ?? parseJsonField(prior?.nicknames,[]);
      let nextDefault=parsedDefault ?? prior?.default_nickname ?? "";
      const nextVisibility=parsedVisibility ?? parseJsonField(prior?.show_true_name_by_app,{});
      if (parsedDefault!==undefined && nextDefault!=="" && !nextNicknames.includes(nextDefault)) {
        return problem("Default nickname must be one of your saved nicknames.");
      }
      if (nextDefault!=="" && !nextNicknames.includes(nextDefault)) {
        nextDefault=nextNicknames[0]??"";
      }
      if (!nextNicknames.length && !nextDefault && !Object.keys(nextVisibility).length) {
        sql("DELETE FROM profile_identities WHERE id=?",viewer);
      } else {
        sql("INSERT OR REPLACE INTO profile_identities VALUES(?,?,?,?)",
          viewer,JSON.stringify(nextNicknames),nextDefault,JSON.stringify(nextVisibility));
      }
    }
    // Games edit only the public name and hue. Preserve fields absent
    // from older clients, and allow each field to be cleared explicitly.
    if (avatar!==undefined || about!==undefined) {
      const prior=sql("SELECT * FROM profile_cards WHERE id=?",viewer)[0];
      const image=avatar??prior?.avatar??"",bio=about?.trim()??prior?.about??"";
      if (!image && !bio) sql("DELETE FROM profile_cards WHERE id=?",viewer);
      else sql("INSERT OR REPLACE INTO profile_cards VALUES(?,?,?)",viewer,image,bio);
    }
    if (parsedDescription!==undefined) {
      if (parsedDescription==="") sql("DELETE FROM profile_descriptions WHERE id=?",viewer);
      else sql("INSERT INTO profile_descriptions VALUES(?,?) ON CONFLICT(id) DO UPDATE SET description=excluded.description",viewer,parsedDescription);
    }
    if (alias==="" && hue===null) sql("DELETE FROM display_profiles WHERE id=?",viewer);
    else sql("INSERT INTO display_profiles VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET alias=excluded.alias,hue=excluded.hue",viewer,alias,hue);
    invalidateLeagueCache(storage);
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
  const descriptions=new Map(sql("SELECT * FROM profile_descriptions WHERE id IN ("+where+")",...targets).map(r=>[r.id,r.description]));
  const identities=new Map(sql("SELECT * FROM profile_identities WHERE id IN ("+where+")",...targets).map(r=>[r.id,r]));
  const privateNames=viewer ? new Map(sql("SELECT subject,pet FROM private_names WHERE owner=? AND subject IN ("+where+")",
    viewer,...targets).map(r=>[r.subject,r.pet])) : new Map();
  return reply({viewer,people:targets.map(id=>{
    if (!visible(id)) return {id,alias:"",hue:null,...(privateNames.has(id)?{pet:privateNames.get(id)}:{})};
    const identity=identities.get(id);
    const nicknames=identity?parseJsonField(identity.nicknames,[]):[];
    const defaultNickname=identity?.default_nickname||"";
    const showTrueNameByApp=identity?parseJsonField(identity.show_true_name_by_app,{}):{};
    const description=descriptions.get(id)||"";
    const usage=getUserUsage(storage,id);
    const hasUsage=usage.usageMs>0 || usage.totalOpens>0;
    return {
      id,alias:profiles.get(id)?.alias||"",hue:profiles.get(id)?.hue??null,
      ...(cards.get(id)?.avatar?{avatar:cards.get(id).avatar}:{}),
      ...(cards.get(id)?.about?{about:cards.get(id).about}:{}),
      ...(description?{description}:{}),
      ...(nicknames.length?{nicknames}:{}),
      ...(defaultNickname?{defaultNickname}:{}),
      ...(Object.keys(showTrueNameByApp).length?{showTrueNameByApp}:{}),
      ...(privateNames.has(id)?{pet:privateNames.get(id)}:{}),
      ...(hasUsage?{usageMs:usage.usageMs,usageHours:usage.usageHours,topApps:usage.topApps}:{}),
    };
  })});
}

function profileTables(storage){
  const sql=(q,...args)=>storage.sql.exec(q,...args).toArray();
  sql("CREATE TABLE IF NOT EXISTS display_profiles(id TEXT PRIMARY KEY, alias TEXT NOT NULL, hue INTEGER)");
  sql("CREATE TABLE IF NOT EXISTS private_names(owner TEXT, subject TEXT, pet TEXT NOT NULL, PRIMARY KEY(owner,subject))");
  sql("CREATE TABLE IF NOT EXISTS profile_cards(id TEXT PRIMARY KEY, avatar TEXT NOT NULL, about TEXT NOT NULL)");
  sql("CREATE TABLE IF NOT EXISTS profile_descriptions(id TEXT PRIMARY KEY, description TEXT NOT NULL)");
  sql("CREATE TABLE IF NOT EXISTS profile_identities(id TEXT PRIMARY KEY, nicknames TEXT NOT NULL DEFAULT '[]', default_nickname TEXT NOT NULL DEFAULT '', show_true_name_by_app TEXT NOT NULL DEFAULT '{}')");
  return sql;
}

// Only called for the authenticated viewer. The Android toolbar never needs
// private names, visibility maps, or the full profile editor payload.
export function accountBadge(storage,id){
  const sql=profileTables(storage);
  const row=sql("SELECT alias,hue FROM display_profiles WHERE id=?",id)[0];
  const nickname=sql("SELECT default_nickname FROM profile_identities WHERE id=?",id)[0]?.default_nickname;
  const avatar=sql("SELECT avatar FROM profile_cards WHERE id=?",id)[0]?.avatar;
  const name=nickname || row?.alias || defaultAlias(trueColor(id));
  if(symbols.includes(avatar))return {name,symbol:avatar};
  if(validAvatar(avatar)&&avatar.length===4096)return {name,rgb:avatar};
  const traits=validPortrait(avatar||"")?decodePortrait(avatar):undefined;
  return {name,svg:portraitSVG(id,traits,pickedColor(id,row?.hue,false),"standard")};
}
