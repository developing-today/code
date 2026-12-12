// Only repeat cursor travel and steering that preserves queued boosts/jumps.
// Other directions may spend air, fuel or an entire turn in a Roc guest.
const movement = new Map([
  ["delta-works", "wasd"], ["glass-orchard", "wasd"], ["cairn", "wasd"],
  ["prism-quay", "wasd"], ["tide-lines", "wasd"], ["cistern-keep", "wasd"],
  ["switchback", "ad"], ["lantern-karts", "adjl"], ["dockyard-dash", "adjl"],
]);

// Install once on the pad after its buttons have been created. The original
// click stays available for keyboard, assistive tech and pointerless browsers.
export function installHold(pad, id, send, active) {
  const keys = movement.get(id);
  if (!keys) return () => {};
  const doc = pad.ownerDocument;
  const win = doc.defaultView;
  const held = new Map();
  const steering = !keys.includes("w");

  function stop(lane) {
    const entry = held.get(lane);
    if (!entry) return;
    win.clearTimeout(entry.timer);
    delete entry.button.dataset.held;
    held.delete(lane);
  }
  function cancel() {
    for (const lane of held.keys()) stop(lane);
  }

  for (const button of pad.querySelectorAll("button[data-key]")) {
    const key = button.dataset.key;
    if (key.length !== 1 || !keys.includes(key) || !button.setPointerCapture) continue;
    const lane = "jl".includes(key) ? 2 : 1;
    button.dataset.hold = "";
    let handled = false;
    button.addEventListener("pointerdown", event => {
      if (event.button !== 0) return;
      handled = false;
      if (doc.hidden || !active()) return;
      try { button.setPointerCapture(event.pointerId); }
      catch { return; } // A UA without capture can still click normally.
      handled = true;
      event.preventDefault();
      // The most recent direction wins for this player. Player two can
      // steer independently with a second finger on the same screen.
      stop(lane);
      const entry = {button, pointer:event.pointerId};
      held.set(lane, entry);
      button.dataset.held = "";
      function press(delay) {
        if (held.get(lane) !== entry) return;
        if (doc.hidden || !active() || !button.isConnected) return stop(lane);
        // Never catch up a backlog of orders after a slow frame.
        entry.timer = win.setTimeout(() => press(steering ? 160 : 110), delay);
        send(key);
      }
      press(steering ? 210 : 320);
    });
    for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
      button.addEventListener(type, event => {
        const entry = held.get(lane);
        if (entry?.button === button && entry.pointer === event.pointerId) stop(lane);
      });
    }
    // A click may still follow a captured pointerup. Skip just that click.
    button.addEventListener("click", event => {
      if (handled && event.detail > 0) {
        handled = false;
        event.stopImmediatePropagation();
      }
    }, true);
  }

  win.addEventListener("blur", cancel);
  win.addEventListener("pagehide", cancel);
  doc.addEventListener("visibilitychange", cancel);
  return cancel;
}
