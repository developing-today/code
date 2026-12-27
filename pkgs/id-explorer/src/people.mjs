import { personID, validHue, validName } from "../player/club/identity.mjs";

export const peoplePath="/try/community/profiles";
const reply=(data,status=200)=>Response.json(data,{status,headers:{"cache-control":"private, no-store"}});
const problem=(error,status=400)=>reply({error},status);
const exact=(data,keys)=>Object.keys(data).every(k=>keys.includes(k));
const name=value=>typeof value==="string" && value.length<=48 ? value.normalize("NFC").trim() : null;

// The current session supplies the viewer. Linked accounts never inherit
// names, colors or private nicknames. Graph objects only store canonical IDs.
export async function peopleResponse(request,storage,accounts,admit) {
  if (request.method!=="POST") return problem("Use POST.",405);
  if (request.headers.get("origin")!==new URL(request.url).origin ||
      request.headers.get("content-type")?.split(";")[0]!=="application/json")
    return problem("Use Launchpad to edit names.",403);
  const size=Number(request.headers.get("content-length"));
  if (!(size>0 && size<=8192)) return problem("Request is too large.",413);
  let data;
  try { data=await request.json(); } catch { return problem("Invalid request."); }
  if (!data || typeof data!=="object" || Array.isArray(data)) return problem("Invalid request.");
  const {op,ids,owner,subject,hue}=data;
  if (op==="lookup") {
    if (!exact(data,["op","ids"]) || !Array.isArray(ids) || !ids.length || ids.length>48 || !ids.every(personID))
      return problem("Choose up to 48 IDs.");
  } else if (op!=="profile" && op!=="pet") return problem("Unknown profile action.");

  // Resolve the short-lived session after reading the entire command. SQL below
  // runs without awaiting any other I/O between authorization and persistence.
  const actor=await accounts.actor(request);
  const viewer=!actor.guest && personID(actor.id) ? actor.id : null;
  if (op!=="lookup" && (!viewer || owner!==viewer))
    return problem("Your active ID changed. Reopen the profile.",409);
  const sql=(q,...args)=>storage.sql.exec(q,...args).toArray();
  sql("CREATE TABLE IF NOT EXISTS display_profiles(id TEXT PRIMARY KEY, alias TEXT NOT NULL, hue INTEGER)");
  sql("CREATE TABLE IF NOT EXISTS private_names(owner TEXT, subject TEXT, pet TEXT NOT NULL, PRIMARY KEY(owner,subject))");
  let targets;
  if (op==="lookup") targets=[...new Set(ids)];
  else if (op==="profile") {
    const alias=name(data.alias);
    if (!exact(data,["op","owner","alias","hue"]) || (alias!=="" && !validName(alias)) || !(hue===null || validHue(hue)))
      return problem("Use up to 20 letters, numbers, spaces, periods, underscores or dashes and a valid hue.");
    if (!admit(viewer)) return problem("Please wait a minute before editing again.",429);
    if (alias==="" && hue===null) sql("DELETE FROM display_profiles WHERE id=?",viewer);
    else sql("INSERT INTO display_profiles VALUES(?,?,?) ON CONFLICT(id) DO UPDATE SET alias=excluded.alias,hue=excluded.hue",viewer,alias,hue);
    targets=[viewer];
  } else {
    const pet=name(data.pet);
    if (!exact(data,["op","owner","subject","pet"]) || !personID(subject) || subject===viewer ||
        (pet!=="" && !validName(pet))) return problem("Choose another ID and a valid nickname.");
    if (!admit(viewer)) return problem("Please wait a minute before editing again.",429);
    if (pet==="") sql("DELETE FROM private_names WHERE owner=? AND subject=?",viewer,subject);
    else sql("INSERT INTO private_names VALUES(?,?,?) ON CONFLICT(owner,subject) DO UPDATE SET pet=excluded.pet",viewer,subject,pet);
    targets=[subject];
  }
  const where=targets.map(()=>"?").join(",");
  const profiles=new Map(sql("SELECT * FROM display_profiles WHERE id IN ("+where+")",...targets).map(r=>[r.id,r]));
  const privateNames=viewer ? new Map(sql("SELECT subject,pet FROM private_names WHERE owner=? AND subject IN ("+where+")",
    viewer,...targets).map(r=>[r.subject,r.pet])) : new Map();
  return reply({viewer,people:targets.map(id=>({
    id,alias:profiles.get(id)?.alias||"",hue:profiles.get(id)?.hue??null,...(privateNames.has(id)?{pet:privateNames.get(id)}:{}),
  }))});
}
