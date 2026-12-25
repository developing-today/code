"use strict";
// Pure browser `IDFLOCK1` recording player and canvas renderer;
// invokes no Wasm guest ABI exports (see `../roc-web-wasm/ABI.md` for ABI v1).

const el = id => document.getElementById(id);
const canvas = el("sky");
const ctx = canvas.getContext("2d", { alpha: false });
const reduce = matchMedia("(prefers-reduced-motion: reduce)");
const limit = 512 * 1024 * 1024;
const fmt = new Intl.NumberFormat("en-US");
let flight, frame, bird, playing, last, fraction, request = 0;
let background, points;

// Validate the entire replacement before publishing it. Positions remain in
// the original byte buffer, so seeking does not allocate per-bird objects.
function decode(buffer) {
  const bytes = new DataView(buffer);
  if (bytes.byteLength < 20 ||
      new TextDecoder().decode(new Uint8Array(buffer, 0, 8)) !== "IDFLOCK1") {
    throw Error("Expected an IDFLOCK1 recording.");
  }
  const count = bytes.getUint32(8, true);
  const frames = bytes.getUint32(12, true);
  const side = bytes.getUint32(16, true);
  if (!count || count > 1e6 || !frames || frames > 1e6 || !side ||
      side > 0x80000000 || bytes.byteLength !== 20 + count * frames * 8) {
    throw Error("Invalid recording dimensions or file length.");
  }
  for (let pos = 20; pos < bytes.byteLength; pos += 4) {
    const value = bytes.getInt32(pos, true);
    if (value < 0 || value >= side) throw Error("A bird is outside the recorded world.");
  }
  return { count, frames, side, at: i => bytes.getInt32(20 + 4 * i, true) };
}

// A deterministic illustration for first launch. It uses the same packed
// representation as a capture, but has no steering or physics of its own.
function example() {
  const count = 3072, frames = 240, side = 16384;
  const buffer = new ArrayBuffer(20 + frames * count * 8);
  const bytes = new DataView(buffer);
  new Uint8Array(buffer).set(new TextEncoder().encode("IDFLOCK1"));
  [count, frames, side].forEach((v, i) => bytes.setUint32(8 + i * 4, v, true));
  let seed = 7123;
  const rand = () => ((seed = (Math.imul(1664525, seed) + 1013904223) >>> 0) / 4294967296);
  for (let i = 0; i < count; i++) {
    const group = i % 5;
    const phase = group * 1.257 + (rand() + rand() - 1) * 1.1;
    const r = .3 + .045 * (rand() + rand() + rand() - 1.5);
    const offset = (rand() + rand() - 1) * .1;
    for (let t = 0; t < frames; t++) {
      const a = t * 2 * Math.PI / frames;
      const u = phase + a;
      const x = .5 + r * Math.cos(u) + .08 * Math.cos(3 * u - a) + .035 * Math.sin(4 * u + group);
      const y = .5 + r * Math.sin(u) + (.115 + offset) * Math.sin(2 * u - a);
      const pos = 20 + (t * count + i) * 8;
      bytes.setInt32(pos, Math.floor((1 + x) % 1 * side), true);
      bytes.setInt32(pos + 4, Math.floor((1 + y) % 1 * side), true);
    }
  }
  return decode(buffer);
}

function resize() {
  const size = Math.max(1, Math.min(1800, Math.round(canvas.clientWidth * devicePixelRatio)));
  canvas.width = canvas.height = size;
  const grad = ctx.createRadialGradient(size / 2, size / 2, 0, size / 2, size / 2, size * .7);
  grad.addColorStop(0, "#102738");
  grad.addColorStop(1, "#06101d");
  ctx.fillStyle = grad;
  ctx.fillRect(0, 0, size, size);
  ctx.fillStyle = "#89b8ce16";
  for (let i = 1; i < 8; i++) {
    const p = Math.round(i * size / 8);
    ctx.fillRect(p, 0, 1, size);
    ctx.fillRect(0, p, size, 1);
  }
  background = ctx.getImageData(0, 0, size, size);
  points = ctx.createImageData(size, size);
  if (flight) draw();
}

function draw() {
  const { side, count, frames, at } = flight;
  const width = canvas.width, k = width / side;
  const px = width / Math.max(1, canvas.clientWidth);
  const start = frame * count * 2;
  const tail = Math.min(frame, Number(el("tail").value));
  // Cap trail samples only. Every bird in the current frame is rendered.
  const step = 2 * Math.max(1, Math.ceil(tail * count / 80000));
  const data = points.data;
  data.set(background.data);
  for (let age = tail; age > 0; age--) {
    const offset = start - age * count * 2;
    const fade = 1 - age / (tail + 1);
    for (let i = offset; i < offset + 2 * count; i += step) {
      const p = 4 * (Math.floor(k * at(i)) + width * Math.floor(k * at(i + 1)));
      data[p] = 40;
      data[p + 1] = 68 + 90 * fade;
      data[p + 2] = 112 + 80 * fade;
    }
  }
  const pointSize = count > 20000 ? 1 : Math.max(1, Math.round(2 * px));
  for (let i = start; i < start + 2 * count; i += 2) {
    const x = Math.floor(k * at(i)), y = Math.floor(k * at(i + 1));
    for (let dy = 0; dy < pointSize && y + dy < width; dy++) {
      const end = Math.min(width, x + pointSize);
      for (let cx = x; cx < end; cx++) {
        const p = 4 * (cx + width * (y + dy));
        data[p] = 117;
        data[p + 1] = 235;
        data[p + 2] = 217;
      }
    }
  }
  ctx.putImageData(points, 0, 0);
  const j = start + bird * 2, x = at(j), y = at(j + 1);
  ctx.strokeStyle = ctx.fillStyle = "#ffc76f";
  ctx.lineWidth = 2 * px;
  ctx.beginPath();
  let prevX, prevY;
  for (let t = Math.max(0, frame - 36); t <= frame; t++) {
    const i = 2 * (count * t + bird), bx = at(i), by = at(i + 1);
    // Break at a toroidal wrap rather than drawing across the whole map.
    if (prevX === undefined || Math.abs(bx - prevX) > side / 2 || Math.abs(by - prevY) > side / 2) {
      ctx.moveTo(k * bx, k * by);
    } else ctx.lineTo(k * bx, k * by);
    prevX = bx;
    prevY = by;
  }
  ctx.stroke();
  for (const r of [4, 10]) {
    ctx.beginPath();
    ctx.arc(k * x, k * y, r * px, 0, Math.PI * 2);
    if (r === 4) ctx.fill();
    else ctx.stroke();
  }
  el("x").textContent = fmt.format(x);
  el("y").textContent = fmt.format(y);
  el("frame").textContent = fmt.format(frame + 1) + " / " + fmt.format(frames);
  el("scrub").value = frame;
  el("scrub").setAttribute("aria-valuetext", el("frame").textContent);
}

function toggle(value) {
  playing = value && flight.frames > 1;
  last = performance.now();
  fraction = 0;
  el("play").setAttribute("aria-label", playing ? "Pause" : "Play");
  el("play").querySelector("path").setAttribute("d", playing ? "M7 5h3v14H7ZM15 5h3v14h-3Z" : "m7 4 13 8-13 8Z");
}
function seek(t) {
  toggle(false);
  frame = (t + flight.frames) % flight.frames;
  draw();
}
function tick(time) {
  if (playing) {
    fraction += Math.max(0, Math.min(time - last, 200)) * .03 * Number(el("speed").value);
    last = time;
    const steps = Math.floor(fraction);
    if (steps) {
      frame = (frame + steps) % flight.frames;
      fraction -= steps;
      draw();
    }
  }
  requestAnimationFrame(tick);
}

function show(recording, name, preview) {
  flight = recording;
  frame = preview ? 36 : 0;
  bird = 0;
  el("bird").value = 1;
  el("bird").max = recording.count;
  el("scrub").max = recording.frames - 1;
  for (const id of ["play", "prev", "next", "scrub"]) el(id).disabled = recording.frames === 1;
  el("title").textContent = name;
  el("badge").textContent = preview ? "Synthetic preview" : "IDFLOCK1";
  el("count").textContent = fmt.format(recording.count);
  el("duration").textContent = fmt.format(recording.frames);
  el("side").textContent = fmt.format(recording.side);
  el("scale").textContent = fmt.format(recording.side / 8);
  el("status").textContent = "";
  toggle(preview && !reduce.matches);
  draw();
}

async function openFile(file) {
  if (!file) return;
  const current = ++request;
  try {
    if (file.size > limit) throw Error("Recording exceeds 512 MiB.");
    el("status").textContent = "Reading recording…";
    const bytes = await file.arrayBuffer();
    if (request === current) show(decode(bytes), file.name, false);
  } catch (error) {
    if (request === current) el("status").textContent = error.message;
  }
}

el("open").onclick = () => el("file").click();
el("file").onchange = event => {
  openFile(event.target.files[0]);
  event.target.value = "";
};
document.ondragover = event => event.preventDefault();
document.ondrop = event => {
  event.preventDefault();
  openFile(event.dataTransfer.files[0]);
};
el("demo").onclick = () => {
  ++request;
  show(example(), "Tidal spiral", true);
};
el("scrub").oninput = event => seek(Number(event.target.value));
el("play").onclick = () => toggle(!playing);
el("prev").onclick = () => seek(frame - 1);
el("next").onclick = () => seek(frame + 1);
el("tail").onchange = draw;
el("bird").onchange = event => {
  const value = event.target.valueAsNumber;
  if (Number.isInteger(value) && value >= 1 && value <= flight.count) bird = value - 1;
  event.target.value = bird + 1;
  draw();
};
canvas.onclick = event => {
  const rect = canvas.getBoundingClientRect();
  const { count, side, at } = flight;
  const x = (event.clientX - rect.left) / rect.width * side;
  const y = (event.clientY - rect.top) / rect.height * side;
  let nearest = Infinity;
  for (let i = 0; i < count; i++) {
    const pos = 2 * (frame * count + i);
    const distance = (x - at(pos)) ** 2 + (y - at(pos + 1)) ** 2;
    if (distance < nearest) {
      nearest = distance;
      bird = i;
    }
  }
  el("bird").value = bird + 1;
  draw();
};
document.onkeydown = event => {
  if (event.altKey || event.metaKey || event.ctrlKey || event.target.closest("input,select,button")) return;
  if (event.code === "Space") toggle(!playing);
  else if (event.key === "ArrowLeft") seek(frame - 1);
  else if (event.key === "ArrowRight") seek(frame + 1);
  else return;
  event.preventDefault();
};
reduce.onchange = () => { if (reduce.matches) toggle(false); };
resize();
new ResizeObserver(resize).observe(canvas);
show(example(), "Tidal spiral", true);
requestAnimationFrame(tick);
