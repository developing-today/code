// The owner's choices when he sends something to be done: how soon,
// how much it matters, the day it is wanted by, and (folded away) what
// it waits for, a note for whoever takes it, and names of his own.
// Left alone, it goes in at the top of the queue: now, critical.
//
// These are the server's choices and checks (src/filing.ts), so that a
// prompt kept in the outbox while offline is never refused when it is
// finally sent. test/ask-options.test.ts holds the two together: the
// same choices, the same claim number for each, and the same answer
// (taken or refused) for the same input.

/** The queue's claim order (lower is taken sooner). */
export const ASK_SCALE = [10, 20, 30, 40, 50, 70, 90];

/** How soon. */
export const URGENCIES = [
  { id: "now", label: "Now", said: "picked up next" },
  { id: "today", label: "Today", said: "picked up today" },
  { id: "week", label: "This week", said: "picked up this week" },
  { id: "later", label: "Whenever", said: "picked up when there is room" },
];

/** How much it matters. */
export const IMPORTANCES = [
  { id: "critical", label: "Critical" },
  { id: "high", label: "High" },
  { id: "normal", label: "Normal" },
  { id: "low", label: "Low" },
];

export const ASK_LIMITS = { blockers: 8, note: 2000, names: 12, value: 200, bytes: 6000 };

/** The composer's choices as he finds them: nothing to do but send. */
export function askForm() {
  return { urgency: "now", importance: "critical", due: "", blockers: "", note: "", names: [["", ""]] };
}

/** The claim number urgency and importance give: each moves it a step
 * down the scale. */
export function askPriority(urgency, importance) {
  const u = Math.max(
    0,
    URGENCIES.findIndex((x) => x.id === urgency),
  );
  const i = Math.max(
    0,
    IMPORTANCES.findIndex((x) => x.id === importance),
  );
  return ASK_SCALE[u + i];
}

/** The queue's word for a claim number. */
export function askCategory(priority) {
  if (priority <= 10) return "critical";
  if (priority <= 30) return "high";
  if (priority <= 50) return "normal";
  return "low";
}

/** Whether a line names something to wait for: `#123`, `owner/repo#123`,
 * `PR #45`, `task 6789`, or an issue's or pull request's address. */
export function askBlocker(line) {
  const s = String(line).trim();
  return (
    /^task\s*#?\s*[1-9]\d{0,8}$/i.test(s) ||
    /^https:\/\/github\.com\/[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+\/(issues|pull)\/[1-9]\d{0,8}\/?(?:[?#].*)?$/.test(s) ||
    /^(?:(?:pr|pull request)\s*)?(?:[A-Za-z0-9_.-]+\/[A-Za-z0-9_.-]+)?#[1-9]\d{0,8}$/i.test(s)
  );
}

const isDay = (s) => /^\d{4}-\d{2}-\d{2}$/.test(s) && new Date(`${s}T00:00:00Z`).toISOString().slice(0, 10) === s;

/** What is sent for his choices: only what is not as he found it, so a
 * plain send is sent as it always was. Or, where something cannot be
 * taken, what is wrong with it (and nothing is sent).
 * @returns {{ args: Record<string, unknown> } | { problem: string }} */
export function askChoices(form) {
  const f = { ...askForm(), ...(form || {}) };
  const args = {};
  if (!URGENCIES.some((u) => u.id === f.urgency)) return { problem: "Choose how soon" };
  if (!IMPORTANCES.some((u) => u.id === f.importance)) return { problem: "Choose how much it matters" };
  if (f.urgency !== "now") args.urgency = f.urgency;
  if (f.importance !== "critical") args.importance = f.importance;
  const due = String(f.due || "").trim();
  if (due) {
    if (!isDay(due)) return { problem: "The day it is wanted by is not a day" };
    args.due = due;
  }
  const lines = String(f.blockers || "")
    .split(/[\n,]+/)
    .map((l) => l.trim())
    .filter(Boolean);
  const unique = [...new Set(lines)];
  if (unique.length > ASK_LIMITS.blockers) {
    return { problem: `It can wait for at most ${ASK_LIMITS.blockers} things` };
  }
  const odd = unique.find((l) => !askBlocker(l));
  if (odd !== undefined) return { problem: `“${odd.slice(0, 40)}” is not an issue, pull request or task` };
  if (unique.length) args.blockers = unique;
  const note = String(f.note || "").trim();
  if (note.length > ASK_LIMITS.note) return { problem: `The note is over ${ASK_LIMITS.note} characters` };
  if (note) args.note = note;
  const names = {};
  for (const [rawKey, rawValue] of f.names || []) {
    const key = String(rawKey || "").trim();
    const value = String(rawValue || "").trim();
    if (!key && !value) continue;
    if (!/^[A-Za-z0-9_.-]{1,40}$/.test(key)) {
      return { problem: key ? `“${key.slice(0, 40)}” is not a name (letters, digits, . _ -)` : "Each value needs a name" };
    }
    if (value.length > ASK_LIMITS.value) return { problem: `${key} is over ${ASK_LIMITS.value} characters` };
    names[key] = value;
  }
  if (Object.keys(names).length > ASK_LIMITS.names) return { problem: `At most ${ASK_LIMITS.names} names` };
  if (Object.keys(names).length) args.metadata = names;
  // The note and the names together have to fit on the task.
  const bytes = new TextEncoder().encode(JSON.stringify({ note, metadata: names })).length;
  if (bytes > ASK_LIMITS.bytes) return { problem: "The note and the names are too long together" };
  return { args };
}

/** One line saying where it goes in, under the choices. */
export function askWhere(form) {
  const f = { ...askForm(), ...(form || {}) };
  const p = askPriority(f.urgency, f.importance);
  const u = URGENCIES.find((x) => x.id === f.urgency) || URGENCIES[0];
  const top = p === ASK_SCALE[0] ? ", ahead of everything waiting" : "";
  return `Queue priority ${p} (${askCategory(p)}), ${u.said}${top}`;
}

/** How many of the folded-away choices are set, for the fold's title. */
export function askMoreSet(form) {
  const f = { ...askForm(), ...(form || {}) };
  return (
    (String(f.blockers || "").trim() ? 1 : 0) +
    (String(f.note || "").trim() ? 1 : 0) +
    ((f.names || []).some(([k, v]) => String(k || "").trim() || String(v || "").trim()) ? 1 : 0)
  );
}
