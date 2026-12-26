const search = document.querySelector("#search");
const query = document.querySelector("#query");
const reader = document.querySelector("#reader");
const publish = document.querySelector("#publish");
const author = document.querySelector("#author");
const editor = document.querySelector("#editor");
const draft = document.querySelector("#draft");
const grant = document.querySelector("#grant");
const revoke = document.querySelector("#revoke");
const status = document.querySelector("#status");
const results = document.querySelector("#results");
const list = results.querySelector("ol");
const opened = document.querySelector("#opened");

const cite = document.querySelector("#cite");
const citation = document.querySelector("#citation");
const passage = document.querySelector("#passage");
const info = document.querySelector("#passage-info");
let selected;
let quoteRequest;
let sessionAttempt;
let currentRequest;
let activeToken;
let session;
grant.disabled = true;
revoke.disabled = true;

async function openSession(account) {
  const attempt = {};
  sessionAttempt = attempt;
  session = undefined;
  study.hidden = true;
  forgetStudy();
  activeToken = undefined;
  list.replaceChildren();
  results.hidden = true;
  draft.value = "";
  clearOpened();
  const result = await post("session", { account });
  if (attempt !== sessionAttempt) throw new Error("session changed");

  session = result.session;
  const local = result.local_notebook === true;
  publish.hidden = local;
  study.hidden = !local;
  author.hidden = !local;
  editor.hidden = account !== "reader-a";
  draft.value = "";
  if (local) {
    grant.textContent = "Grant current Note A to Reader B";
    revoke.textContent = "Revoke Reader B grant";
  }
  publish.disabled = account !== "reader-a";
  grant.disabled = account !== "reader-a";
  revoke.disabled = account !== "reader-a";
}

reader.addEventListener("change", async () => {
  currentRequest?.abort();
  status.textContent = "Opening ID session…";
  try {
    await openSession(reader.value);
    status.textContent = reader.value === "reader-a"
      ? "Reader A session active."
      : "Reader B session active; only granted revisions are searchable.";
  } catch {
    status.textContent = "Could not open the ID session.";
  }
});

editor.addEventListener("submit", async (event) => {
  event.preventDefault();
  if (!session || reader.value !== "reader-a") return;
  const current = session;
  const text = draft.value;
  if (!text.trim() || new TextEncoder().encode(text).length > 1024) {
    status.textContent = "Enter note text of at most 1,024 UTF-8 bytes.";
    return;
  }
  const source = document.querySelector("#source").value;
  try {
    const result = await post("publish", { session, source, text });
    if (session !== current) return;
    if (draft.value === text) draft.value = "";
    activeToken = undefined;
    list.replaceChildren();
    results.hidden = true;
    clearOpened();
    status.textContent = "Published " + result.published[0] + ". Search again.";
  } catch {
    status.textContent = "Could not publish. Check the note length and current account.";
  }
});

grant.addEventListener("click", async () => {
  if (!session || reader.value !== "reader-a") return;
  status.textContent = "Granting Reader B access…";
  try {
    const result = await post("grant", { session });
    status.textContent = result.already_active
      ? "Reader B already has the " + result.granted + " grant."
      : "Granted Reader B access to " + result.granted + ".";
  } catch {
    status.textContent = "Reader A's current ID session could not grant access.";
  }
});

revoke.addEventListener("click", async () => {
  if (!session || reader.value !== "reader-a") return;
  status.textContent = "Revoking Reader B access…";
  try {
    const result = await post("revoke", { session });
    if (result.revoked) {
      clearStudy();
      clearDate();
    }
    status.textContent = result.revoked
      ? "Revoked Reader B's " + result.scope + " grant."
      : "Reader B has no active " + result.scope + " grant.";
  } catch {
    status.textContent = "Reader A's current ID session could not revoke access.";
  }
});

publish.addEventListener("click", async () => {
  if (!session || reader.value !== "reader-a") return;
  status.textContent = "Publishing two notes through Reader A's ID session…";
  try {
    const result = await post("publish", { session });
    status.textContent = "Created " + result.published.join(" and ") + ". Search as Reader A or switch to Reader B.";
  } catch {
    status.textContent = "Reader A's current ID session could not publish the sample notes.";
  }
});

function clearQuote() {
  clearStudy();
  quoteRequest?.abort();
  passage.textContent = "";
  info.textContent = "";
}

function clearOpened() {
  clearDate();
  meetingDate.replaceChildren();
  meeting.hidden = true;
  clearQuote();
  citation.value = "";
  cite.reset();
  selected = undefined;
  opened.hidden = true;
  for (const id of ["identity", "provenance", "text"]) {
    document.getElementById(id).textContent = "";
  }
}

function startRequest() {
  currentRequest?.abort();
  currentRequest = new AbortController();
  clearOpened();
  return currentRequest.signal;
}

async function post(action, body, signal) {
  const response = await fetch("/api/atlas-notes/" + action, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    cache: "no-store",
    body: JSON.stringify(body),
    signal,
  });
  if (!response.ok) throw new Error("request failed");
  return action === "export" ? response.blob() : response.json();
}

function addText(parent, tag, text) {
  const element = document.createElement(tag);
  element.textContent = text;
  parent.append(element);
  return element;
}

function revisionLabel(source) {
  return source.source_id + " · " + source.revision_id;
}

async function openHit(token, index) {
  if (token !== activeToken) return;
  const signal = startRequest();
  status.textContent = "Opening the permitted revision…";
  try {
    const revision = await post("open", { token, index, session }, signal);
    if (signal.aborted) return;
    document.querySelector("#identity").textContent = revisionLabel(revision.source);
    document.querySelector("#provenance").textContent = "Provenance: " + revision.provenance_id;
    document.querySelector("#text").textContent = revision.text;
    selected = { token, index };
    offerDates(revision.text);
    opened.hidden = false;
    document.querySelector("#opened-title").focus();
    status.textContent = "Revision opened.";
  } catch {
    if (signal.aborted) return;
    activeToken = undefined;
    list.replaceChildren();
    results.hidden = true;
    status.textContent = "This revision could not be opened. Search again to check current access.";
    query.focus();
  }
}

const meeting = document.querySelector("#meeting");
const meetingDate = document.querySelector("#meeting-date");
const dateReview = document.querySelector("#date-review");
const dateSummary = document.querySelector("#date-summary");
const dateStatus = document.querySelector("#date-status");
let dateRequest;
let dateID;

function clearDate() {
  dateRequest?.abort();
  dateID = undefined;
  dateReview.hidden = true;
  dateSummary.textContent = "";
  dateStatus.textContent = "";
}

function offerDates(text) {
  const matches = text.matchAll(/(?:^|[^\p{L}\p{N}_-])(\d{4}-\d{2}-\d{2})(?![\p{L}\p{N}_-])/gu);
  const dates = new Set();
  for (const [, value] of matches) {
    const day = new Date(value + "T00:00:00Z");
    if (day.getUTCFullYear() > 0 && day.toISOString().startsWith(value)) dates.add(value);
  }
  if (!dates.size) return;
  meetingDate.add(new Option("Choose a date", ""));
  for (const value of dates) meetingDate.add(new Option(value, value));
  meeting.hidden = false;
}

async function dateAction(op) {
  if (!session || !selected || (op !== "preview" && !dateID)) return;
  const fields = op === "preview" ? { ...selected, date: meetingDate.value } : { id: dateID };
  clearDate();
  dateRequest = new AbortController();
  const { signal } = dateRequest;
  try {
    const data = await post("date", { op, session, ...fields }, signal);
    if (signal.aborted) return;
    if (op === "preview") {
      dateID = data.id;
      dateSummary.textContent = "Meeting Planner · " + data.date + " · expires " + data.expires_at;
      dateReview.hidden = false;
      dateSummary.focus();
    } else {
      if (op === "export") saveJSONFile(data, "meeting-date.json");
      dateStatus.textContent = op === "export"
        ? "Open meeting-date.json in Meeting Planner before " + data.expires_at + "."
        : "Date preview cancelled.";
      meetingDate.focus();
    }
  } catch {
    if (!signal.aborted) dateStatus.textContent = "Date unavailable. Search again and check access or expiry.";
  }
}

meetingDate.addEventListener("change", clearDate);
document.querySelector("#date-form").addEventListener("submit", event => {
  event.preventDefault();
  dateAction("preview");
});
document.querySelector("#save-date").addEventListener("click", () => dateAction("export"));
document.querySelector("#cancel-date").addEventListener("click", () => dateAction("cancel"));
window.addEventListener("pagehide", clearDate);

async function requestQuote(action, data) {
  clearQuote();
  if (!session) return;
  quoteRequest = new AbortController();
  const { signal } = quoteRequest;
  try {
    const result = await post(action, { session, ...data }, signal);
    if (signal.aborted) return;
    if (result.kind !== "matched") {
      status.textContent = {
        ambiguous: "Ambiguous passage. Add text immediately before or after it.",
        missing: "Passage missing. Check the exact text and context.",
        unavailable: "Cited revision unavailable for this reader.",
      }[result.kind];
      return;
    }
    citation.value = JSON.stringify(result.citation);
    info.textContent = revisionLabel(result.citation.source) + " · " + result.citation.provenance_id
      + " · Unicode code points [" + result.start + ", " + result.end + ")";
    passage.textContent = result.text;
    status.textContent = "Passage opened. Citation ready to copy.";
    info.focus();
  } catch {
    if (!signal.aborted) status.textContent = "Check the citation and current revision access.";
  }
}

cite.addEventListener("input", () => {
  clearQuote();
  citation.value = "";
});
cite.addEventListener("submit", (event) => {
  event.preventDefault();
  if (!selected) return;
  const selector = { type: "TextQuoteSelector" };
  for (const [key, value] of new FormData(cite)) {
    if (value) selector[key] = value;
  }
  requestQuote("cite", { ...selected, selector });
});

citation.addEventListener("input", clearQuote);
document.querySelector("#resolve").addEventListener("submit", (event) => {
  event.preventDefault();
  clearQuote();
  try {
    requestQuote("resolve", { citation: JSON.parse(citation.value) });
  } catch {
    status.textContent = "Paste a complete citation JSON object.";
  }
});
document.querySelector("#copy").addEventListener("click", async () => {
  if (!citation.value) {
    status.textContent = "Create or paste a citation first.";
    return;
  }
  citation.select();
  try {
    await navigator.clipboard.writeText(citation.value);
    status.textContent = "Citation copied.";
  } catch {
    status.textContent = "Copy the selected citation using your device controls.";
  }
});

function showHit(hit, index, token) {
  const item = document.createElement("li");
  const details = document.createElement("details");
  item.append(details);
  addText(details, "summary", revisionLabel(hit.source));
  addText(details, "p", "Matched terms: " + hit.matched_terms.join(", "));
  addText(details, "p", "Provenance: " + hit.provenance_id);
  if (hit.permitted_links.length > 0) {
    addText(details, "h3", "Permitted one-hop links");
    const links = document.createElement("ul");
    details.append(links);
    for (const link of hit.permitted_links) {
      addText(links, "li", revisionLabel(link.target) + " · " + link.edge_id + " · " + link.provenance_id);
    }
  }
  const open = addText(details, "button", "Open exact revision");
  open.addEventListener("click", () => openHit(token, index));
  const download = addText(details, "button", "Export revision as JSON");
  download.addEventListener("click", async () => {
    if (token !== activeToken) return;
    const signal = startRequest();
    const requestingSession = session;
    try {
      const data = await post("export", { token, index, session }, signal);
      if (signal.aborted || token !== activeToken || session !== requestingSession) return;
      const url = URL.createObjectURL(data);
      const link = document.createElement("a");
      link.href = url;
      link.download = "atlas-note.json";
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      status.textContent = "Revision exported.";
    } catch {
      if (!signal.aborted) status.textContent = "Export refused. Search again to check current access.";
    }
  });
  list.append(item);
}

search.addEventListener("submit", async (event) => {
  event.preventDefault();
  const signal = startRequest();
  activeToken = undefined;
  results.hidden = true;
  list.replaceChildren();
  status.textContent = "Searching…";
  try {
    if (!session) await openSession(reader.value);
    const { response, token } = await post("search", { query: query.value, session }, signal);
    if (signal.aborted) return;
    if (response.status.kind === "unavailable") {
      status.textContent = "Search unavailable: " + response.status.reason;
      return;
    }
    if (response.status.kind !== "ready") throw new Error("unknown search status");
    if (response.hits.length === 0) {
      status.textContent = "No matching notes.";
      return;
    }
    activeToken = token;
    response.hits.forEach((hit, index) => showHit(hit, index, token));
    results.hidden = false;
    status.textContent = response.hits.length + (response.hits.length === 1 ? " result." : " results.");
    list.querySelector("summary").focus();
  } catch {
    if (signal.aborted) return;
    list.replaceChildren();
    activeToken = undefined;
    status.textContent = "Search unavailable. Try again when the provider is online.";
  }
});


// Keep questions and answers out of browser storage, history and URL parameters.
const study = document.querySelector("#study");
const studyStatus = document.querySelector("#study-status");
const question = document.querySelector("#question");
const handoff = document.querySelector("#handoff");
const review = document.querySelector("#study-review");
const reviewText = document.querySelector("#review-text");
const cardList = document.querySelector("#card-list");
const answer = document.querySelector("#answer");
const hideAnswer = document.querySelector("#hide-answer");
const grade = document.querySelector("#study-grade");
const nextDay = document.querySelector("#study-day");
let previewID;
let cardRequest;
let expiry;

function clearStudy() {
  cardRequest?.abort();
  clearTimeout(expiry);
  previewID = undefined;
  review.hidden = true;
  reviewText.textContent = "";
  answer.textContent = "";
  hideAnswer.hidden = true;
  grade.hidden = true;
  document.querySelector("#remember").onclick = null;
  document.querySelector("#miss").onclick = null;
  studyStatus.textContent = "";
}

function resetCards() {
  cardList.replaceChildren();
  nextDay.hidden = true;
  nextDay.onclick = null;
}

function forgetStudy() {
  clearStudy();
  resetCards();
  question.value = "";
  handoff.value = "";
}

function saveJSONFile(data, name) {
  const url = URL.createObjectURL(new Blob([JSON.stringify(data)], { type: "application/json" }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

async function studyAction(op, fields = {}, download = false) {
  if (!session || study.hidden) return;
  clearStudy();
  const active = session;
  cardRequest = new AbortController();
  const { signal } = cardRequest;
  try {
    const data = await post("study", { session, op, ...fields }, signal);
    if (signal.aborted || active !== session) return;
    switch (data.kind) {
      case "preview": {
        previewID = data.id;
        handoff.value = previewID;
        const { prefix, exact, suffix } = data.selector;
        reviewText.textContent = [
          "Study Cards · " + revisionLabel(data.source),
          data.question, "Before: " + (prefix || ""), "Answer: " + exact, "After: " + (suffix || ""),
          "Reference only. Expires in " + data.expires_in + " seconds.",
        ].join("\n");
        review.hidden = false;
        expiry = setTimeout(() => {
          clearStudy();
          studyStatus.textContent = "Preview expired. Start again from the citation.";
        }, data.expires_in * 1000);
        document.querySelector("#study-review-title").focus();
        break;
      }
      case "saved":
        question.value = "";
        handoff.value = "";
        resetCards();
        studyStatus.textContent = "Saved reference " + data.id + ". List your cards to review.";
        break;
      case "forgotten":
        resetCards();
        studyStatus.textContent = "Reference removed. Your exported files are unchanged.";
        break;
      case "cancelled":
        question.value = "";
        handoff.value = "";
        studyStatus.textContent = "Preview cancelled. No card saved.";
        break;
      case "revealed":
        answer.textContent = data.text;
        hideAnswer.hidden = false;
        if (data.attempt) {
          grade.hidden = false;
          for (const mark of ["remember", "miss"]) {
            document.querySelector("#" + mark).onclick = () =>
              studyAction("grade", { id: fields.id, attempt: data.attempt, mark });
          }
          expiry = setTimeout(() => {
            clearStudy();
            studyStatus.textContent = "Review expired. Reveal the answer again.";
          }, data.expires_in * 1000);
          document.querySelector("#remember").focus();
          studyStatus.textContent = "Answer opened. Grade within five minutes.";
        } else {
          studyStatus.textContent = "Answer opened. No grade due.";
        }
        break;
      case "graded":
        resetCards();
        studyStatus.textContent = "Grade saved. Box " + data.box + ", due day " + data.due_day + ".";
        document.querySelector("#show-cards").focus();
        break;
      case "full":
        studyStatus.textContent = "Limit reached. Cancel a preview or remove a saved reference.";
        break;
      case "answer_in_question":
        studyStatus.textContent = "Keep the selected answer out of the question.";
        break;
      case "unavailable":
        studyStatus.textContent = "Card, preview or source unavailable for this reader.";
        break;
      case "cards":
        resetCards();
        for (const card of data.cards) {
          const row = document.createElement("li");
          addText(row, "p", card.front);
          addText(row, "p", "Box " + card.review.box + ", due day " + card.review.due_day +
            (card.review.due_day <= data.day ? " · Due now" : ""));
          const reveal = addText(row, "button", "Reveal with current access");
          reveal.addEventListener("click", () => studyAction("reveal", { id: card.id }));
          const copy = addText(row, "button", "Download with answer");
          copy.addEventListener("click", () => {
            if (window.confirm("Save a separate card with the answer in plaintext? Revoking the source cannot remove this copy.")) {
              studyAction("copy", { id: card.id }, true);
            }
          });
          const forget = addText(row, "button", "Remove reference");
          forget.addEventListener("click", () => {
            if (window.confirm("Remove this saved question and reference from this notebook?")) {
              studyAction("forget", { id: card.id });
            }
          });
          cardList.append(row);
        }
        studyStatus.textContent = data.cards.length + " saved of 16. Day " + data.day + ".";
        if (data.cards.length && data.day < 365000) {
          nextDay.hidden = false;
          nextDay.onclick = () => studyAction("day", { day: data.day + 1 });
        }
        break;
      default:
        if (op === "progress" && data.v === 1 && Array.isArray(data.reviews)) {
          saveJSONFile(data, "study-progress.json");
          studyStatus.textContent = "Downloaded private progress. Keep it with your reference deck.";
          return;
        }
        if (data.v !== 2 || !Array.isArray(data.cards)) throw new Error("Invalid deck");
        if (download) {
          saveJSONFile(data, op === "copy" ? "study-plaintext.json" : "study-references.json");
          studyStatus.textContent = op === "copy" ? "Downloaded one plaintext answer." : "Downloaded reference deck.";
          return;
        }
    }
  } catch {
    if (!signal.aborted && active === session) {
      if (op === "grade" || op === "day") {
        resetCards();
        studyStatus.textContent = "Reply unavailable. List your cards to check the day and grade.";
        return;
      }
      studyStatus.textContent = op === "confirm"
        ? "Save response unavailable. Check your card list before retrying."
        : "Check the citation, question, handoff ID and local service.";
    }
  }
}

document.querySelector("#study-form").addEventListener("submit", event => {
  event.preventDefault();
  try {
    studyAction("preview", { citation: JSON.parse(citation.value), question: question.value });
  } catch {
    clearStudy();
    studyStatus.textContent = "Create or paste a citation first.";
  }
});
document.querySelector("#study-open").addEventListener("submit", event => {
  event.preventDefault();
  studyAction("review", { id: handoff.value.trim() });
});
document.querySelector("#confirm-card").addEventListener("click", () => studyAction("confirm", { id: previewID }));
document.querySelector("#cancel-card").addEventListener("click", () => studyAction("cancel", { id: previewID }));
document.querySelector("#show-cards").addEventListener("click", () => studyAction("cards"));
document.querySelector("#save-progress").addEventListener("click", () => studyAction("progress"));
document.querySelector("#save-deck").addEventListener("click", () => studyAction("deck", {}, true));
hideAnswer.addEventListener("click", clearStudy);
question.addEventListener("input", clearStudy);
handoff.addEventListener("input", clearStudy);
window.addEventListener("pagehide", forgetStudy);

openSession(reader.value).then(() => {
  status.textContent = author.hidden
    ? "Reader A ID session active. Create the sample notes to begin."
    : "Reader A ID session active. Write a note or search this local notebook.";
}).catch(() => {
  status.textContent = "Could not open the ID session.";
});

// Arcade challenge: mirrors challenge.py. Local only; no session or note access.
// Button labels are the verbatim typed commands from the Buttons: row.
const CHALLENGE_ROUNDS = [
  ["Round 1: Which word finds both sample notes when you search?", ["orchard"], "It appears in both sample sentences."],
  ["Round 2: Which note can Reader A grant to Reader B? (note-a or note-b)", ["note-a", "a"], "One note always stays with Reader A."],
  ["Round 3: After the grant, which revision of note-a can Reader B open? (like r2)", ["r2", "note-a@r2", "note-a r2"], "Think of the current, granted revision."],
  ["Round 4: Reader B downloaded a copy, then Reader A revoked. Can revocation recall that copy? (yes or no)", ["no", "cannot", "can't", "never"], "Copies and grants have different lifetimes."],
  ["Round 5: What selector type does a citation use to quote a passage?", ["textquoteselector", "text quote selector"], "From the Web Annotation model."],
  ["Round 6: Revealing a Study Card rechecks what before showing the answer?", ["access", "current access", "permission", "grant"], "Several identifiers are checked again at reveal time."],
  ["Round 7 DANGER: A copy-answer file holds the answer in plaintext. Does revoking the source remove that copy? (yes or no)", ["no", "cannot", "can't", "never"], "Plaintext files answer to whoever holds them."],
  ["Round 8 DANGER: A note is replaced with identical words. Is an earlier card reference still available? (available or unavailable)", ["unavailable", "no", "not available"], "Identity is more than the words on the page."],
];
const HINT_LIMIT = 3, HINT_COST = 25, MAX_LEVEL = 9;
const challengeStatus = document.querySelector("#challenge-status");
const challengeAnswer = document.querySelector("#challenge-answer");
const challengeSnapshot = document.querySelector("#challenge-snapshot");
let game = null;
const livesForLevel = level => Math.max(1, 3 - (level - 1));
const challengeMax = level => level * CHALLENGE_ROUNDS.reduce((sum, _r, i) => sum + 100 + 75 * i, 0);
const challengeGrade = () => {
  const ratio = game.score / challengeMax(game.level);
  return ratio >= 0.9 ? "S" : ratio >= 0.75 ? "A" : ratio >= 0.55 ? "B"
    : ratio >= 0.35 ? "C" : ratio >= 0.15 ? "D" : "F";
};
const challengeButtons = () => game.phase === "playing"
  ? "answer | hint | challenge-snapshot | restart"
  : game.phase === "feedback" ? "next | challenge-snapshot | restart"
  : "challenge | restart | challenge-snapshot";
function showChallenge(extra) {
  if (!game) {
    challengeStatus.textContent = "GOAL: survive all 8 rounds. Type challenge to start.\nButtons: challenge";
    return;
  }
  const head = "GOAL: survive all 8 rounds at level " + game.level + " (" +
    livesForLevel(game.level) + " lives, points x" + game.level +
    "); a wrong answer costs a life.\nScore " + game.score + " · Streak " +
    game.streak + " · Lives " + game.lives + " · Round " +
    Math.min(game.round + 1, 8) + "/8 · Hints " + game.hints_used + "/" + HINT_LIMIT +
    (game.hint_debt ? " · Hint debt " + game.hint_debt : "");
  let body;
  if (game.phase === "won") body = "You win! Grade " + challengeGrade() +
    ". Type challenge for level " + Math.min(game.level + 1, MAX_LEVEL) +
    ", or restart to replay this level.";
  else if (game.phase === "lost") body = "Out of lives — you lose. Grade " +
    challengeGrade() + ". Type challenge or restart to retry this level.";
  else if (game.phase === "feedback") body = game.last + "\nType next to continue.";
  else body = CHALLENGE_ROUNDS[game.round][0] + "\nAnswer with: answer TEXT";
  const danger = game.lives === 1 && (game.phase === "playing" || game.phase === "feedback")
    ? " DANGER: one life left — one more wrong answer loses!" : "";
  challengeStatus.textContent = head + danger + "\n" + (extra ? extra + "\n" : "") +
    body + "\nButtons: " + challengeButtons();
}
function startChallenge(level, debt) {
  game = { round: 0, score: -debt, streak: 0, best_streak: 0,
           lives: livesForLevel(level), correct: 0, phase: "playing",
           hint_used: false, last: "", level, hints_used: 0, hint_debt: debt };
  challengeAnswer.value = "";
  showChallenge();
}
document.querySelector("#challenge-start").addEventListener("click", () => {
  if (!game) startChallenge(1, 0);
  else if (game.phase === "won") startChallenge(Math.min(game.level + 1, MAX_LEVEL), game.hint_debt);
  else if (game.phase === "lost") startChallenge(game.level, game.hint_debt);
  else showChallenge("A game is already running (restart replays this level).");
});
document.querySelector("#challenge-restart").addEventListener("click", () => {
  if (!game) { showChallenge(); return; }
  startChallenge(game.level, game.hint_debt); // level and hint debt preserved
});
document.querySelector("#challenge-submit").addEventListener("click", () => {
  if (!game) { showChallenge(); return; }
  if (game.phase !== "playing") { showChallenge("No round is open — nothing was answered."); return; }
  const given = challengeAnswer.value.trim().toLowerCase().replace(/’/g, "'")
    .replace(/\s+/g, " ").replace(/\s*@\s*/g, "@").replace(/^[ .!?]+|[ .!?]+$/g, "");
  if (!given) { showChallenge("Type an answer first. No life lost."); return; }
  if (CHALLENGE_ROUNDS[game.round][1].includes(given)) {
    let points = game.level * (100 + 50 * game.round + 25 * game.streak);
    if (game.hint_used) points = Math.floor(points / 2);
    game.score += points; game.streak += 1; game.correct += 1;
    game.best_streak = Math.max(game.best_streak, game.streak);
    game.last = "Correct! +" + points + " points.";
  } else {
    game.lives -= 1; game.streak = 0;
    game.last = "Wrong — that costs a life."; // accepted answer never revealed
  }
  game.hint_used = false;
  challengeAnswer.value = "";
  if (game.lives <= 0) { game.phase = "lost"; game.last += " No lives remain."; }
  else game.phase = "feedback";
  showChallenge();
});
document.querySelector("#challenge-hint").addEventListener("click", () => {
  if (!game) { showChallenge(); return; }
  if (game.phase !== "playing") { showChallenge("No hint now — hints only work while a round is open."); return; }
  if (game.hint_used) { showChallenge("Hint already shown for this round (not charged again)."); return; }
  if (game.hints_used >= HINT_LIMIT) { showChallenge("No hints left: the limit is " + HINT_LIMIT + " per game."); return; }
  game.hint_used = true; game.hints_used += 1;
  game.hint_debt += HINT_COST; game.score -= HINT_COST;
  showChallenge("Hint (-" + HINT_COST + " points, this round is worth half; " +
    (HINT_LIMIT - game.hints_used) + " left): " + CHALLENGE_ROUNDS[game.round][2]);
});
document.querySelector("#challenge-next").addEventListener("click", () => {
  if (!game) { showChallenge(); return; }
  if (game.phase === "won" || game.phase === "lost") {
    showChallenge("The game is finished — type challenge or restart."); return;
  }
  if (game.phase !== "feedback") { showChallenge("Answer the current round first."); return; }
  game.round += 1; game.last = "";
  if (game.round >= 8) { game.round = 7; game.phase = "won"; } else game.phase = "playing";
  showChallenge();
});
document.querySelector("#challenge-save").addEventListener("click", () => {
  if (!game) { showChallenge(); return; }
  const snap = { format: "id.atlas-challenge.v2", round: game.round, score: game.score,
    streak: game.streak, best_streak: game.best_streak, lives: game.lives,
    correct: game.correct, phase: game.phase, hint_used: game.hint_used, last: game.last };
  if (game.level !== 1) snap.level = game.level;
  if (game.hints_used) snap.hints_used = game.hints_used;
  if (game.hint_debt) snap.hint_debt = game.hint_debt;
  challengeSnapshot.value = JSON.stringify(snap);
});
document.querySelector("#challenge-restore").addEventListener("click", () => {
  // Mirror challenge.py restore(): repair into the reachable-state envelope.
  try {
    const data = JSON.parse(challengeSnapshot.value);
    if (!data || typeof data !== "object" || Array.isArray(data)) throw new Error("bad snapshot");
    const int = (v, d, lo, hi) => Number.isInteger(v) ? Math.max(lo, Math.min(hi, v)) : d;
    const level = int(data.level, 1, 1, MAX_LEVEL);
    const startLives = livesForLevel(level);
    const round = int(data.round, 0, 0, 7);
    let phase = ["playing", "feedback", "won", "lost"].includes(data.phase) ? data.phase : "playing";
    if (phase === "won" && round !== 7) phase = "feedback";
    const answered = phase === "playing" ? round : round + 1;
    let correct = int(data.correct, answered, 0, answered);
    let wrong = answered - correct;
    if (wrong >= startLives) { correct = answered - startLives; wrong = startLives;
      if (phase !== "lost") phase = "lost"; }
    const lives = startLives - wrong;
    if (phase === "lost" && lives > 0) phase = answered ? "feedback" : "playing";
    if (phase === "won" && (answered < 8 || lives <= 0)) phase = "feedback";
    let hintsUsed = int(data.hints_used, 0, 0, HINT_LIMIT);
    const hintUsed = data.hint_used === true && phase === "playing";
    if (hintUsed) hintsUsed = Math.max(1, hintsUsed);
    let debt = int(data.hint_debt, HINT_COST * hintsUsed, 0, HINT_COST * HINT_LIMIT * 10);
    debt = Math.max(debt, HINT_COST * hintsUsed);
    debt = Math.ceil(debt / HINT_COST) * HINT_COST;
    const best = Array.from({ length: answered }, (_v, i) => 100 + 75 * i)
      .sort((a, b) => b - a).slice(0, correct).reduce((s, v) => s + v, 0);
    const cap = level * best - debt;
    const streak = int(data.streak, 0, 0, correct);
    game = { round, score: int(data.score, -debt, -debt, cap), streak,
      best_streak: int(data.best_streak, streak, streak, correct), lives, correct,
      phase, hint_used: hintUsed,
      last: /^(Correct! \+\d+ points\.|Wrong — that costs a life\.( No lives remain\.)?)$/.test(data.last)
        ? data.last : "",
      level, hints_used: hintsUsed, hint_debt: debt };
    showChallenge("Snapshot restored.");
  } catch {
    if (game) showChallenge("That snapshot is not valid challenge JSON — nothing changed.");
    else challengeStatus.textContent = "That snapshot is not valid challenge JSON — nothing changed.";
  }
});
challengeAnswer.addEventListener("keydown", event => {
  if (event.key === "Enter") document.querySelector("#challenge-submit").click();
});
