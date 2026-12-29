import {lastDock} from "../haven/address.mjs";
// Crew Calls v1. Share the proposal and each person's own choices only.
// Names identify rows for the organizer. No server verifies the sender.
export const maxGuests = 32;
export const maxSlots = 5;
export const durations = [30, 60, 90, 120, 180];
const utf8 = new TextEncoder();
const decode = new TextDecoder("utf-8", {fatal:true});
function check(condition, message) {
  if (!condition) throw new Error(message);
}
function clean(value, max, what) {
  check(typeof value === "string" && value.trim() && value.length <= max &&
    !/[\p{Cc}\p{Cs}\p{Zl}\p{Zp}\u202a-\u202e\u2066-\u2069]/u.test(value),
    "Use one line of up to " + max + " characters for " + what + ".");
  const text = value.trim().normalize("NFC");
  check(text.length <= max && /[^\s\p{Cf}]/u.test(text), "Choose visible text for " + what + ".");
  return text;
}
function fields(item, keys) {
  check(item && typeof item === "object" && !Array.isArray(item) &&
    Object.keys(item).length === keys.length && keys.every(key => Object.hasOwn(item, key)),
    "This is not a complete Crew Calls record.");
}
export function localSlot(text) {
  const match = typeof text === "string" && /^(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d)$/.exec(text);
  const message = "Choose a valid local date and time. The clock may skip this time.";
  check(match, message);
  const [y,m,d,h,min] = match.slice(1).map(Number);
  const date = new Date(y,m-1,d,h,min);
  check(y >= 2000 && y <= 2099 && date.getFullYear()===y && date.getMonth()===m-1 &&
    date.getDate()===d && date.getHours()===h && date.getMinutes()===min, message);
  return date.getTime();
}
export function proposal(value) {
  fields(value, ["id","title","dock","minutes","times"]);
  const {id,dock,minutes,times} = value;
  check(typeof id==="string" && /^[0-9a-f]{32}$/.test(id), "This invite is missing its event ID.");
  check(Number.isInteger(dock) && dock >= 0 && dock <= lastDock, "Choose a dock between 1 and "+lastDock+" or no dock.");
  check(durations.includes(minutes), "Choose a duration from the list.");
  check(Array.isArray(times) && times.length >= 1 && times.length <= maxSlots &&
    times.every(t => Number.isSafeInteger(t) && t % 60000 === 0 && t >= Date.UTC(1999,11,31) && t < Date.UTC(2100,0,2)),
    "Choose one to five dates between 2000 and 2099.");
  check(new Set(times).size === times.length, "Choose different start times.");
  return {id,title:clean(value.title,60,"the event title"),dock,minutes,times:[...times]};
}
function pack(data) {
  return btoa(String.fromCharCode(...utf8.encode(JSON.stringify(data))))
    .replaceAll("+","-").replaceAll("/","_").replace(/=+$/,"");
}
function unpack(text, prefix) {
  const message = prefix==="#crew1." ? "This invite is incomplete. Ask for the full link." :
    "Paste a complete reply code on each line, starting with rsvp1.";
  check(typeof text==="string" && text.length <= 1200 && text.startsWith(prefix),message);
  const encoded = text.slice(prefix.length);
  check(/^[a-zA-Z0-9_-]+$/.test(encoded),message);
  try {
    const bytes = atob(encoded.replaceAll("-","+").replaceAll("_","/"));
    return JSON.parse(decode.decode(Uint8Array.from(bytes, c=>c.charCodeAt(0))));
  } catch { throw new Error(message); }
}
export function invitation(call) {
  return "#crew1."+pack(proposal(call));
}
export function openInvite(hash) {
  return proposal(unpack(hash,"#crew1."));
}
function checkedVote(call, data) {
  fields(data,["name","votes"]);
  check(Array.isArray(data.votes) && data.votes.length===call.times.length &&
    data.votes.every(x=>x===0 || x===1 || x===2), "Choose Yes, Maybe or No for each time.");
  return {name:clean(data.name,24,"a guest name"),votes:[...data.votes]};
}
export function replyCode(call, vote) {
  return "rsvp1."+pack({call:proposal(call),vote:checkedVote(call,vote)});
}
const same = (a,b)=>a.toLowerCase()===b.toLowerCase();
export function mergeReplies(call, existing, raw) {
  check(typeof raw==="string" && raw.length<=40000, "Paste up to 32 reply codes at a time.");
  const lines=raw.trim().split(/\r?\n/).filter(s=>s.trim());
  check(lines.length>0 && lines.length<=maxGuests, "Paste 1 to 32 reply codes, one per line.");
  const next = existing.slice();
  const changed = [];
  for (const line of lines) {
    const item = unpack(line.trim(),"rsvp1.");
    fields(item,["call","vote"]);
    check(invitation(item.call)===invitation(call), "That reply is for a different invitation. No changes made.");
    const answer = checkedVote(call,item.vote);
    const index = next.findIndex(row=>same(row.name,answer.name));
    if (index<0) next.push(answer);
    else {
      if (next[index].votes.join("") !== answer.votes.join("")) changed.push(next[index].name);
      next[index]=answer;
    }
  }
  check(next.length<=maxGuests, "Keep up to 32 guests per call.");
  return {next,changed};
}
export function openSaved(text) {
  check(typeof text==="string" && text.length <= 16000, "No readable saved call here.");
  let item;
  try { item = JSON.parse(text); } catch { throw new Error("This saved call is damaged."); }
  fields(item,["call","guests"]);
  const call = proposal(item.call);
  check(Array.isArray(item.guests) && item.guests.length<=maxGuests,"Invalid saved guest list.");
  const guests = item.guests.map(g=>checkedVote(call,g));
  check(new Set(guests.map(g=>g.name.toLowerCase())).size===guests.length, "Invalid repeated guest name.");
  return {call,guests};
}
export function rank(call,guests) {
  return call.times.map((time,index)=>({
    time,index,
    yes:guests.filter(g=>g.votes[index]===2).length,
    maybe:guests.filter(g=>g.votes[index]===1).length,
  })).sort((a,b)=>b.yes-a.yes || b.maybe-a.maybe || a.time-b.time);
}

function stamp(time) {
  return new Date(time).toISOString().slice(0,19).replace(/[-:]/g,"")+"Z";
}
// RFC 5545 lines wrap at 75 octets, including the continuation space.
function fold(line) {
  let output="", n=0;
  for (const char of line) {
    const bytes = utf8.encode(char).length;
    if (n+bytes>75) { output+="\r\n "; n=1; }
    output+=char;
    n+=bytes;
  }
  return output;
}
export function calendar(data, index, origin, now=Date.now()) {
  const call=proposal(data);
  const t=call.times[index];
  check(Number.isInteger(index) && Number.isSafeInteger(t),"Choose a time from this call.");
  const lines = ["BEGIN:VCALENDAR","VERSION:2.0","PRODID:-//ID//Crew Calls//EN","BEGIN:VEVENT",
    "UID:"+call.id+"-"+index+"@crew.id", "DTSTAMP:"+stamp(now),
    "DTSTART:"+stamp(t),"DTEND:"+stamp(t+call.minutes*60000),
    "SUMMARY:"+call.title.replace(/[\\;,]/g,"\\$&")];
  if (call.dock) {
    const href=new URL("/try/haven/?dock="+call.dock,origin);
    check(href.protocol==="https:" || href.protocol==="http:","Choose a valid site.");
    lines.push("LOCATION:Drift Haven Dock "+call.dock,"URL:"+href.href);
  }
  return [...lines,"END:VEVENT","END:VCALENDAR",""].map(fold).join("\r\n");
}
