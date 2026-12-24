// Both hosts expose the same Roc frame. Landmarks move every two game
// years and use only that frame. Visiting one never mutates a checkpoint.
const SIZE = 4096;
const PERIOD = 96;
const RADIUS = 64;
const titles = ["Scout", "Exchange", "Council"];
const hues = ["#80f1c6", "#ffce7f", "#d2b5ff"];
const landmarks = [
  ["Moth Tower", "Glass Spire", "Lantern Arch", "Ember Lookout"],
  ["Copper Pier", "Saffron Wharf", "Salt Bazaar", "Amber Quay"],
  ["Star Vault", "Violet Court", "Echo Chamber", "Amethyst Hall"],
];
const goals = [
  "Travel here and send Rally here from Banner.",
  "Meet another crew. One sends Request aid and the other sends Offering supplies from Banner.",
  "Gather two halls of the same guild here. One of them must send Share plan from Banner.",
];
const wrap = n => (n % SIZE + SIZE) % SIZE;
const axis = (a, b) => Math.min(wrap(a - b), wrap(b - a));
const distance = (a, b) => Math.max(axis(a.x, b.x), axis(a.y, b.y));
const days = n => n + (n === 1 ? " day" : " days");

export function journeySites({world, day}) {
  const cycle = Math.floor(day / PERIOD);
  // First stop is three days from the founding hall. The other two
  // occupy different quadrants, even when the map wraps at a seam.
  const x = cycle ? 32 + 64 * ((world * 7 + cycle * 23) % 64) : world * 173 + 96;
  const y = cycle ? 32 + 64 * ((world * 17 + cycle * 13) % 64) : world * 263 + 96;
  const turn = (cycle + world) % 4;
  const [dx, dy] = [[1,0], [0,1], [-1,0], [0,-1]][turn];
  const east = 1056 + 64 * ((world + cycle) % 9);
  const north = 1120 + 64 * ((world * 3 + cycle) % 9);
  const points = [[x, y], [x + dx * east, y + dy * east], [x - dy * north, y + dx * north]];
  return points.map(([tx, ty], i) => ({
    number: i + 1, name: landmarks[i][(world + cycle + i) % 4],
    x: wrap(tx), y: wrap(ty), radius: RADIUS, color: hues[i],
  }));
}

function objective(point, halls, day) {
  const active = (h, code) => h.signal === code && h.signalUntil > day;
  if (point.number === 1) {
    const scout = halls.find(h => active(h, 3));
    return {
      count: Number(halls.length > 0) + Number(!!scout), total: 2,
      status: scout ? "Rally lit by #" + scout.id : halls.length ? "Awaiting rally" : "No scouts here",
    };
  }
  if (point.number === 2) {
    // Two live complementary signals. Neither implies a completed trade.
    const ask = halls.find(h => active(h, 1));
    const offer = halls.find(h => active(h, 2));
    return {
      count: Number(!!ask) + Number(!!offer), total: 2,
      status: ask && offer ? "#" + ask.id + " and #" + offer.id + " matched"
        : ask ? "#" + ask.id + " needs supplies"
        : offer ? "#" + offer.id + " offers supplies" : "No requests or offers here",
    };
  }
  // Report the best single guild. An unrelated signal in the same
  // square cannot finish a council, even if another guild has a quorum.
  const crews = Array.from({ length: 9 }, () => ({ halls: 0, sharing: false }));
  for (const hall of halls) {
    if (!hall.guild) continue;
    const crew = crews[hall.guild];
    crew.halls++;
    crew.sharing ||= active(hall, 4);
  }
  let count = 0, status = "Awaiting a guild";
  for (let id = 1; id < crews.length; id++) {
    const { halls: size, sharing } = crews[id];
    const score = Math.min(2, size) + Number(sharing);
    if (score <= count) continue;
    count = score;
    status = "Guild " + id + (size < 2 ? " needs a second hall"
      : sharing ? " is sharing plans" : " needs a plan signal");
  }
  return { count, total: 3, status };
}

export function journeyReport(data, mine) {
  const left = PERIOD - data.day % PERIOD;
  return journeySites(data).map(point => {
    const halls = data.sites.filter(h => distance(h, point) <= point.radius);
    const { count, total, status } = objective(point, halls, data.day);
    // A hall travels 32 steps per axis per day. Measure entry to the
    // square, not the longer distance to its center.
    const travel = mine ? Math.ceil(Math.max(0, distance(mine, point) - point.radius) / 32) : null;
    return { ...point, count, total, status, left, travel, complete: count === total, present: halls.length };
  });
}

export function mountJourneys(root, {preview}) {
  root.setAttribute("aria-label", "Field journeys");
  root.innerHTML = `
    <div class="journey-head"><h2>Field journeys</h2><small class="journey-clock"></small></div>
    <div class="journey-picks" role="group" aria-label="Choose a landmark"></div>
    <div class="journey-detail">
      <div class="journey-copy">
        <div class="journey-name"><strong></strong> <span role="status"></span></div>
        <p class="journey-goal"></p>
        <p class="journey-hint">Stay within 64 steps on each axis. Progress lasts while crews and signals remain.</p>
      </div>
      <button type="button" id="journeyPreview"><span>Preview on map</span><span class="journey-pos"></span></button>
    </div>
    <div id="journeyRange"></div>`;
  const find = selector => root.querySelector(selector);
  const show = find("#journeyPreview");
  const picks = find(".journey-picks");
  const status = find(".journey-name span");
  let selected = 0, report;
  const buttons = titles.map((title, i) => {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.journey = i + 1;
    const marker = document.createElement("b");
    marker.textContent = i + 1;
    button.append(marker, title, document.createElement("span"));
    button.onclick = () => {
      selected = i;
      draw();
    };
    picks.append(button);
    return button;
  });

  function draw() {
    const point = report[selected];
    root.dataset.selected = point.number;
    find(".journey-clock").textContent = "Moves in " + days(point.left);
    for (const [i, button] of buttons.entries()) {
      const item = report[i];
      button.setAttribute("aria-pressed", String(i === selected));
      button.dataset.complete = item.complete;
      button.lastChild.textContent = item.complete ? "✓" : item.count + "/" + item.total;
      button.setAttribute("aria-label", titles[i] + " at " + item.name + " · " +
        (item.complete ? "complete" : item.count + " of " + item.total));
    }
    find(".journey-name strong").textContent = point.name;
    const activity = point.status + " · " + point.present + (point.present === 1 ? " hall" : " halls");
    if (status.textContent !== activity) status.textContent = activity;
    find(".journey-goal").textContent = goals[selected];
    show.dataset.x = point.x;
    show.dataset.y = point.y;
    find(".journey-pos").textContent = point.x + ", " + point.y;
    find("#journeyRange").textContent = point.travel === null ? "Watch the map or claim a hall to travel."
      : point.travel === 0 ? "On site · Signals last 12 days. Renew yours in Banner."
      : point.travel >= point.left ? "This site moves before you can arrive. Try a closer landmark."
      : days(point.travel) + " to reach the site. Preview, then choose Set course.";
  }
  show.onclick = () => {
    const { x, y } = report[selected];
    preview({ x, y });
  };
  return (data, mine) => {
    report = journeyReport(data, mine);
    draw();
    root.hidden = false;
  };
}
