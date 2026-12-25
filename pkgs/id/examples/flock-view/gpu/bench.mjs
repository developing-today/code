// Browser WebGPU-vs-CPU parity benchmark driving `probe.mjs` over text trace rows;
// invokes no Wasm guest ABI exports directly (see `../../roc-web-wasm/ABI.md`).
import { Probe } from "./probe.mjs";

const $ = selector => document.querySelector(selector);
const status = $("output");
const download = $("#download");
const controls = document.querySelectorAll("button,select,input");

const canvas = $("canvas");
const context = canvas.getContext("2d", { alpha: false });
function draw(flock) {
  const scale = canvas.width / flock.side;
  context.fillStyle = "#112943";
  context.fillRect(0, 0, canvas.width, canvas.height);
  context.fillStyle = "#90f5d9";
  const size = flock.positions.length > 20000 ? 1 : 2;
  for (let i = 0; i < flock.positions.length; i += 2) {
    context.fillRect(Math.floor(flock.positions[i] * scale),
      Math.floor(flock.positions[i + 1] * scale), size, size);
  }
}

function summarize(rows) {
  const matched = rows.filter(r => r.matched).length;
  $("#done").textContent = rows.length;
  $("#match").textContent = matched;
  $("#cpu").textContent = rows.length - matched;
  const labels = {
    prepare: "Pack state", uploadWait: "Upload and wait", submit: "Encode and submit",
    queueWait: "Wait for compute", gpu: "Device timer (overlap)",
    readback: "Read checkpoint", cpu: "CPU step", total: "Elapsed with checks",
    draw: "Preview draw calls", frame: "Preview frame gap",
  };
  $("tbody").replaceChildren();
  for (const [key, name] of Object.entries(labels)) {
    const values = rows.map(row => row[key]).filter(Number.isFinite);
    const tr = $("tbody").insertRow();
    const th = document.createElement("th");
    th.scope = "row";
    th.textContent = name;
    tr.append(th);
    tr.insertCell().textContent = values.length ?
      (values.reduce((a, b) => a + b) / values.length).toFixed(3) : "—";
  }
}

async function run(lines) {
  const count = Number($("#birds").value);
  const lanes = Number($("#lanes").value);
  const ticks = Number($("#ticks").value);
  const preview = $("#preview").checked;
  canvas.hidden = !preview;
  const probe = new Probe(count, lanes);
  const rows = [];
  summarize(rows);
  if (!download.hidden) URL.revokeObjectURL(download.href);
  download.hidden = true;
  try {
    status.textContent = "Preparing device…";
    await probe.resume();
    const adapter = probe.backend?.adapter ?? null;
    const size = probe.backend?.size ?? null;
    const label = adapter ? (adapter.fallback ? "Fallback adapter" : "WebGPU") +
      " · " + (adapter.description || "adapter details unavailable") : "CPU only";
    let lastFrame;
    for (const line of lines.slice(0, ticks)) {
      const sample = await probe.step(line);
      if (preview) {
        const frame = await new Promise(requestAnimationFrame);
        if (lastFrame !== undefined) sample.frame = frame - lastFrame;
        lastFrame = frame;
        const start = performance.now();
        draw(probe.flock);
        sample.draw = performance.now() - start;
      }
      rows.push(sample);
      if (rows.length % 8 === 0) {
        status.textContent = label + " · " + rows.length + " of " + ticks;
        if (!preview) await new Promise(requestAnimationFrame);
      }
    }
    summarize(rows);
    status.textContent = label + (probe.reason ? " · CPU fallback · " + probe.reason : " · All components matched");
    const report = { count, lanes, seed: 7, ticks, adapter, size, preview, rows };
    download.href = URL.createObjectURL(new Blob([JSON.stringify(report, null, 2)], { type: "application/json" }));
    download.hidden = false;
  } finally {
    probe.disconnect();
  }
}

summarize([]);
try {
  let trace = $("#plan")?.textContent;
  if (!trace) {
    const response = await fetch("../../flock-roc/migration.flock");
    if (!response.ok) throw new Error("Missing Roc plan");
    trace = await response.text();
  }
  const lines = trace.trim().split(/\r?\n/);
  if (lines.length < 120) throw new Error("Incomplete Roc plan");
  $("form").onsubmit = async event => {
    event.preventDefault();
    if ($("button").disabled) return;
    controls.forEach(c => c.disabled = true);
    try {
      await run(lines);
    } catch (error) {
      status.textContent = "Run stopped. " + error.message;
    } finally {
      controls.forEach(c => c.disabled = false);
    }
  };
  $("button").disabled = false;
  status.textContent = "Ready to compare on this device.";
} catch (error) {
  status.textContent = error.message + ". Serve the examples directory over localhost.";
}
