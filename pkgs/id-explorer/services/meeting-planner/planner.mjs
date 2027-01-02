// Browser port of pkgs/id/apps/meeting-planner/meeting.py. All instants
// use UTC milliseconds. Wall time is converted with the browser's IANA data.
import {
  MEETING_PLANNER_BRIDGE,
  buildDateSelectionEnvelope,
} from "../../player/non-roc-bridge.mjs";
import { attachAutoHints } from "../../player/auto-hints.mjs";
import { attachLinkPreviews } from "../../player/link-preview.mjs";
import { recordAppGraphSnapshot } from "../../player/graph-sync.mjs";

const $ = id => document.getElementById(id);
const form = $("plan");
const field = name => form.elements.namedItem(name);
const minute = 60000;

function zone(name) {
  let formatter;
  try {
    if (!name || /^[+-]/.test(name)) throw new Error();
    formatter = new Intl.DateTimeFormat("en-GB", {
      timeZone:name, year:"numeric", month:"2-digit", day:"2-digit",
      hour:"2-digit", minute:"2-digit", second:"2-digit", hourCycle:"h23",
    });
  } catch {
    throw new Error("Unknown IANA time zone · " + name);
  }
  return { name, wall(time) {
    const parts = Object.fromEntries(formatter.formatToParts(time).map(p => [p.type, p.value]));
    return Date.UTC(parts.year, Number(parts.month)-1, parts.day, parts.hour, parts.minute, parts.second);
  }};
}

function resolve(at, origin, occurrence) {
  const wall = Date.parse(at + ":00Z");
  if (!Number.isFinite(wall) || new Date(wall).toISOString().slice(0,16) !== at) {
    throw new Error("Choose a valid local date and time.");
  }
  // Sample offsets on both sides of a transition, including half-hour changes.
  // Round-trip each candidate to distinguish a skipped time from a repeated one.
  const matches = new Set();
  for (let h = -36; h <= 36; h += 3) {
    const nearby = wall + h * 60 * minute;
    const candidate = wall - (origin.wall(nearby) - nearby);
    if (origin.wall(candidate) === wall) matches.add(candidate);
  }
  if (!matches.size) throw new Error("That local time does not exist. Choose a time outside the clock change.");
  if (matches.size > 1 && occurrence === "ask") {
    throw new Error("That local time occurs twice. Choose the earlier or later occurrence.");
  }
  return occurrence === "later" ? Math.max(...matches) : Math.min(...matches);
}

const utc = time => new Date(time).toISOString().slice(0,19).replace(/[:-]/g, "") + "Z";
const iso = ms => new Date(ms).toISOString();
function describe({name,wall}, start, duration) {
  const local = wall(start), end = wall(start + duration);
  const from = iso(local), to = iso(end), day = new Date(local).getUTCDay();
  const sameDate = from.slice(0,10) === to.slice(0,10);
  const offset = (local - start) / minute;
  const sign = offset < 0 ? "−" : "+";
  const pad = n => String(Math.floor(n)).padStart(2,"0");
  return {
    name,
    label: from.slice(0,16).replace("T"," ") + " – " + to.slice(sameDate ? 11 : 0,16).replace("T"," ") +
      " · UTC" + sign + pad(Math.abs(offset)/60) + ":" + pad(Math.abs(offset)%60),
    fits: sameDate && day > 0 && day < 6 && from.slice(11,19) >= "09:00:00" && to.slice(11,19) <= "17:00:00",
  };
}

// Match the Python host's UUIDv5 event identity and 75-byte UTF-8 folding.
const encoder = new TextEncoder();
async function eventId(name) {
  const namespace = Uint8Array.from("6ba7b8119dad11d180b400c04fd430c8".match(/../g), hex => parseInt(hex,16));
  const input = new Uint8Array([...namespace, ...encoder.encode(name)]);
  const id = new Uint8Array(await crypto.subtle.digest("SHA-1",input)).slice(0,16);
  id[6] = (id[6] & 15) | 80;
  id[8] = (id[8] & 63) | 128;
  const hex = Array.from(id, n => n.toString(16).padStart(2,"0")).join("");
  return [hex.slice(0,8),hex.slice(8,12),hex.slice(12,16),hex.slice(16,20),hex.slice(20)].join("-");
}
function fold(text) {
  let line = "", length = 0;
  for (const c of text) {
    const n = encoder.encode(c).length;
    if (n + length > 75) { line += "\r\n "; length = 1; }
    line += c;
    length += n;
  }
  return line;
}
async function download(start, duration, title) {
  const begin = utc(start), end = utc(start + duration);
  const uid = await eventId("id:meeting-planner/" + begin + "/" + end + "/" + title);
  const fields = ["BEGIN:VCALENDAR","VERSION:2.0","PRODID:-//developing.today//ID Meeting Planner//EN",
    "BEGIN:VEVENT","UID:"+uid+"@meeting-planner.id","DTSTAMP:"+utc(Date.now()),
    "DTSTART:"+begin,"DTEND:"+end,"SUMMARY:"+title.replace(/[\\,;]/g,"\\$&"),"END:VEVENT","END:VCALENDAR",""];
  const link = document.createElement("a");
  link.href = URL.createObjectURL(new Blob([fields.map(fold).join("\r\n")], {type:"text/calendar;charset=utf-8"}));
  link.download = "meeting.ics";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href),10000);
}

function node(tag, text) {
  const n = document.createElement(tag);
  n.textContent = text;
  return n;
}
function clear() {
  $("error").textContent = "";
  $("requested").hidden = $("shared").hidden = true;
  $("requested").replaceChildren();
  $("slots").replaceChildren();
}
function plan() {
  clear();
  const {at, origin, zones, occurrence, minutes, title:rawTitle} = Object.fromEntries(new FormData(form));
  const title = rawTitle.trim(), duration = Number(minutes)*minute;
  if (!title || /[\p{C}\p{Zl}\p{Zp}]/u.test(title)) throw new Error("Use a printable meeting title.");
  const names = [origin.trim(), ...zones.split(",").map(z => z.trim()).filter(Boolean)];
  if (names.length > 9) throw new Error("Choose up to eight other zones.");
  const clocks = [...new Set(names)].map(zone);
  const first = resolve(at,clocks[0],occurrence);
  $("requested").append(node("h2",title));
  for (let step = 0; step <= 48; step++) {
    const start = first + step * 30 * minute;
    const times = clocks.map(clock => describe(clock,start,duration));
    function slot(label) {
      const article = document.createElement("article");
      for (const {name,label} of times) {
        const line = document.createElement("div");
        line.className = "slot";
        line.append(node("strong",name),node("span",label));
        article.append(line);
      }
      const button = node("button",label);
      button.onclick = () => download(start,duration,title).catch(() => {
        $("error").textContent = "Could not create a calendar file in this browser.";
      });
      article.append(button);
      return article;
    }
    if (!step) $("requested").append(slot("Download requested time (.ics)"));
    if (times.every(t => t.fits)) $("slots").append(slot("Download event"));
  }
  if (!$("slots").childElementCount) $("slots").append(node("p","No shared working hours in the next 24 hours."));
  $("requested").hidden = $("shared").hidden = false;
  try {
    const selectedDate = String(at || "").slice(0, 10);
    if (/^\d{4}-\d{2}-\d{2}$/.test(selectedDate)) {
      const envelope = buildDateSelectionEnvelope({
        selectedDate,
        timeZone: clocks[0]?.name || "UTC",
        participants: names.slice(1),
        sourceApp: MEETING_PLANNER_BRIDGE.id,
      });
      localStorage.setItem("id.meeting-planner.last-envelope/v1", JSON.stringify(envelope));
      const meetingId = `${selectedDate}-${title.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 32) || "meeting"}`;
      const subj = `id.meeting-planner/v1:meeting:${meetingId}`;
      const triples = [
        `${subj}\ttitle\t${JSON.stringify(title)}`,
        `${subj}\tref\t${JSON.stringify(MEETING_PLANNER_BRIDGE.refPrefix + meetingId)}`,
      ].join("\n");
      recordAppGraphSnapshot("meeting-planner", "local", triples);
    }
  } catch {}
}
form.oninput = clear;
form.onsubmit = event => {
  event.preventDefault();
  try { plan(); } catch (e) { $("error").textContent = e.message; }
};

function initial() {
  const date = new Date();
  date.setUTCDate(date.getUTCDate() + 1);
  while ([0,6].includes(date.getUTCDay())) date.setUTCDate(date.getUTCDate() + 1);
  field("at").value = iso(date).slice(0,10) + "T08:30";
  const query = new URLSearchParams(location.search);
  if (query.has("date") || query.has("expires_at")) {
    const chosen = query.get("date");
    const hasExpiry = query.has("expires_at");
    if (hasExpiry) {
      const raw = query.get("expires_at") || "", expiry = Date.parse(raw);
      if (!/^\d{4}-\d\d-\d\d$/.test(chosen) || !/(Z|[+-]\d\d:\d\d)$/.test(raw) ||
          !Number.isFinite(expiry) || (query.has("recipient") && query.get("recipient") !== "meeting-planner")) {
        throw new Error("Invalid meeting draft.");
      }
      if (expiry <= Date.now()) throw new Error("Selection has expired.");
    } else if (!/^\d{4}-\d\d-\d\d$/.test(chosen || "")) {
      throw new Error("Invalid meeting draft.");
    }
    field("at").value = chosen + "T09:00";
    field("origin").value = query.get("origin") || "UTC";
    field("zones").value = "";
    $("cancel").hidden = false;
    $("cancel").onclick = () => {
      // Discard only the draft. Keep any explicitly selected destination.
      const next = new URL(location.href);
      for (const field of ["date", "expires_at", "recipient", "origin"]) next.searchParams.delete(field);
      location.replace(next.href);
    };
  }
  if (form.checkValidity()) plan();
  else throw new Error("Choose a valid meeting date.");
}
for (const name of ["UTC", ...(Intl.supportedValuesOf?.("timeZone") ?? [])]) {
  $("cities").append(new Option(name,name));
}
if (field("title")) {
  attachAutoHints(field("title"), { useGraphClient: true });
}
if ($("requested")) {
  attachLinkPreviews($("requested"), {});
}
try { initial(); } catch (e) { $("error").textContent = e.message; }
