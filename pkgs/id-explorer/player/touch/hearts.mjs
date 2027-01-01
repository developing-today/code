import { visibleHand } from "../club/parlor.mjs";
import { createToolForm } from "./tool-form.mjs";
import { semanticFallbackTools } from "./semantic-fallback.mjs";

// Only the guest's Table panel grants card actions. Records are public
// and the save contains every hand, so neither supplies card choices.
export function heartsAction({ viewer, phase, turn }, { faces, legal, passing, quit }) {
  if (quit) return { status: "Game ended." };
  if (phase === "over") return { status: "Match over." };
  if (!["n", "e", "s", "w"].includes(viewer)) return { status: "Choose a seat to see your hand." };
  const held = [...new Set(faces.filter(card => /^[2-9TJQKA][CDHS]$/.test(card)))];
  if (phase === "pass") {
    if (!passing) return { status: "Cards passed. Waiting for the other seats." };
    if (held.length >= 3) return { verb: "pass", cards: held, status: passing };
  }
  if (phase === "play") {
    if (turn !== viewer) return { status: "Waiting for " + turn.toUpperCase() + " to play." };
    const cards = held.filter(card => legal?.includes("[" + card + "]"));
    if (cards.length) return { verb: "play", cards, status: "Your turn. Choose a legal card." };
  }
  return { status: "Waiting for the table." };
}

const projections = new WeakMap();

export function syncHeartsForm(previous, records, view, send) {
  const hand = visibleHand(view);
  const { verb, cards, status } = heartsAction(records, hand);
  const key = JSON.stringify([records.viewer, records.commitment, records.hand, hand.buttons, verb, cards, status]);
  if (projections.get(previous) === key) return previous;

  const schema = [...semanticFallbackTools.hearts];
  if (verb) {
    const pass = verb === "pass";
    const labels = pass ? ["First card", "Second card", "Third card"] : ["Card"];
    // Rotate the lists so the three initial selections are distinct.
    const fields = labels.map((label, i) =>
      "{" + label + "|=" + [...cards.slice(i), ...cards.slice(0, i)].join(" ") + "}");
    schema.unshift((pass ? "Pass three" : "Play card") + ": " + verb + " " + fields.join(" "));
  }
  const form = createToolForm("hearts", ([command]) => {
    if (!form.isConnected) return;
    const [action, ...values] = command.split(" ");
    if (action !== "new") {
      if (action !== verb || values.length !== (verb === "pass" ? 3 : 1) ||
          values.some(value => !cards.includes(value))) throw new Error("Choose a listed card.");
      if (new Set(values).size !== values.length) throw new Error("Choose three different cards.");
    }
    send(command);
  }, { schema, title: "Hearts" });
  const message = document.createElement("p");
  message.setAttribute("role", "status");
  message.textContent = status;
  form.prepend(message);
  const shortcuts = document.createElement("div");
  shortcuts.className = "tool-quick-actions";
  for (const [command, label] of [
    ["hint", "Hint (+1 debt)"], ["auto", "Auto (+2 debt)"],
    ["solo", "Solo (play as North)"], ["cpu off", "Turn off CPU"],
  ]) {
    if (!hand.buttons.includes("[" + command + "]")) continue;
    const button = document.createElement("button");
    button.type = "button";
    button.textContent = label;
    button.addEventListener("click", () => { if (form.isConnected) send(command); });
    shortcuts.append(button);
  }
  if (shortcuts.childElementCount) message.after(shortcuts);
  projections.set(form, key);
  previous.replaceWith(form);
  return form;
}
