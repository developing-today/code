// Representative complete traces, with independent final-state checks from
// the standalone Roc smoke, calendar-free checklist and board-game contracts.
const joined = { cap: "players", event: "joined", participant: { id: 1, name: "web-p1" } };
export const workloads = [
  {
    id: "checklist",
    events: ["add m1 Milk", "add e1 Eggs", "edit m1 Oat milk", "check m1", "uncheck m1", "check e1"],
    expected: { items: 2, ops: 6 },
  },
  { id: "tic-tac-toe", events: ["0", "3", "1", "4", "2"], expected: { winner: "X", plays: 5 } },
  {
    id: "space-invaders",
    events: ["d", " ", ...Array.from({ length: 5 }, (_, i) => ({ cap: "time.tick", interval: 500, now: i + 1 }))],
    expected: { score: 10, aliens_left: 31, ticks: 5, phase: "playing" },
  },
  {
    id: "checkers", events: [joined, "a", " wd "],
    expected: { plies: 2, turn: "red", red_player: "web-p1", black_player: "AI" },
  },
  {
    id: "chess", events: [joined, "x", " ww "],
    expected: { plies: 2, turn: "white", white_player: "web-p1", black_player: "AI" },
  },
];

export function play(app, event) {
  if (typeof event === "string") app.update(1, event);
  else app.sendHostEvent(event);
}

export function state(app) {
  return JSON.stringify([app.recordsRaw(), app.snapshot(), app.view()]);
}
