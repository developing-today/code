// Host resource observations for the Node benchmark process. Samples are
// outside the timed guest loop. A sensor that cannot be read stays null.
// No filesystem paths, device serials, inputs or external cart names leave here.
import fs from "node:fs";
import path from "node:path";

function entries(dir, filter) {
  try {
    return fs.readdirSync(dir).filter((name) => filter.test(name)).sort();
  } catch {
    return [];
  }
}

function read(file) {
  try {
    return fs.readFileSync(file, "utf8").trim();
  } catch {
    return null;
  }
}

function number(file) {
  const raw = read(file);
  if (!raw || !/^-?\d+$/.test(raw)) return null;
  const n = Number(raw);
  return Number.isSafeInteger(n) ? n : null;
}

export function sensors(root = "/sys/class") {
  const thermal = path.join(root, "thermal");
  const power = path.join(root, "power_supply");
  // Report the hottest CPU/SoC sensor. Do not substitute ambient, GPU or
  // battery temperature for a CPU measurement, or infer throttling from it.
  let cpuTempC = null;
  for (const zone of entries(thermal, /^thermal_zone\d+$/)) {
    const dir = path.join(thermal, zone);
    if (!/^(?:cpu|soc|x86_pkg_temp|package)(?:$|[-_0-9])/i.test(read(path.join(dir, "type")) ?? "")) continue;
    const t = number(path.join(dir, "temp"));
    if (t === null || t < -40000 || t > 150000) continue;
    cpuTempC = Math.max(cpuTempC ?? -40, t / 1000);
  }
  // Linux power_supply exposes power_now in microwatts. It is whole-device
  // discharge power, never the power attributable to this workload alone.
  const batteries = entries(power, /^[a-z0-9_.-]+$/i)
    .map((name) => path.join(power, name))
    .filter((dir) => read(path.join(dir, "type")) === "Battery" && read(path.join(dir, "scope")) !== "Device");
  let batteryDischargeW = null;
  if (batteries.length) {
    const values = batteries.map((dir) =>
      read(path.join(dir, "status")) === "Discharging" ? number(path.join(dir, "power_now")) : null,
    );
    if (values.every((n) => n !== null && n >= 0)) {
      batteryDischargeW = values.reduce((a, b) => a + b, 0) / 1e6;
    }
  }
  return { cpuTempC, batteryDischargeW };
}

export function cpuWallRatio(samples) {
  const cpu = samples.reduce((n, s) => n + s.processCpuUs, 0);
  const wall = samples.reduce((n, s) => n + s.elapsedUs, 0);
  return wall > 0 ? cpu / wall : null;
}

export function summarizeHostSensors(samples = [], root = "/sys/class") {
  let cpuTempC = null;
  let batteryDischargeW = null;
  let sawReading = false;
  for (const s of samples) {
    for (const reading of [s?.before, s?.after]) {
      if (!reading || typeof reading !== "object") continue;
      sawReading = true;
      if (typeof reading.cpuTempC === "number" && Number.isFinite(reading.cpuTempC)) {
        cpuTempC = cpuTempC === null ? reading.cpuTempC : Math.max(cpuTempC, reading.cpuTempC);
      }
      if (typeof reading.batteryDischargeW === "number" && Number.isFinite(reading.batteryDischargeW)) {
        batteryDischargeW = reading.batteryDischargeW;
      }
    }
  }
  if (!sawReading) {
    const reading = sensors(root);
    cpuTempC = reading.cpuTempC;
    batteryDischargeW = reading.batteryDischargeW;
  }
  // Linux sysfs thermal zones do not expose Android PowerManager thermal status;
  // never synthesize or infer throttling from CPU temperature.
  return {
    cpuTempC,
    batteryDischargeW,
    thermalStatus: null,
  };
}

export async function observedIteration(run, samples, includeSensors) {
  const before = includeSensors ? sensors() : null;
  const cpu = process.cpuUsage();
  const start = process.hrtime.bigint();
  const result = await run();
  const elapsedUs = Number(process.hrtime.bigint() - start) / 1000;
  const { user, system } = process.cpuUsage(cpu);
  samples.push({
    elapsedUs,
    processCpuUs: user + system,
    before,
    after: includeSensors ? sensors() : null,
  });
  return result;
}
