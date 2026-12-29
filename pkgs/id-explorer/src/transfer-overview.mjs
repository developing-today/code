// Aggregate one actor window. Do not forward decision inputs, individual
// samples, event times, bundle hashes or the principal's partition.
import { distribution } from "../player/run-metering.mjs";

const natural = value => Number.isSafeInteger(value) && value >= 0;
const ratio = () => ({ n: 0, numerator: 0, denominator: 0 });

function add(row, a, b) {
  row.n++;
  row.numerator += a;
  row.denominator += b;
}

function result({ n, numerator, denominator }) {
  const overflow = !natural(numerator) || !natural(denominator);
  return { n, overflow, numerator: overflow ? null : numerator, denominator: overflow ? null : denominator,
    ratio: !overflow && denominator ? numerator / denominator : null };
}

export function transferOverview(rows, publicBundle) {
  const samples = { load: [], assemblyMs: [], assembledBytes: [], latencyMs: [], bandwidth: [], diffBytes: [] };
  const rates = { edge: ratio(), waste: ratio(), bloom: ratio(), diff: ratio() };
  const compression = new Map();
  // Preserve the assembly/load relationship without returning individual
  // observations. These ten reporting bands never affect the planner.
  const assembly = Array.from({ length: 10 }, () => ({ time: [], bytes: [] }));
  // One cursor, one ingestion cutoff. Never build an array of potentially
  // thousands of large decision records just to extract numeric counters.
  for (const { data } of rows) {
    const row = JSON.parse(data);
    for (const key of Object.keys(samples))
      if (row[key] !== undefined) samples[key].push(row[key]);
    if (row.assemblyMs !== undefined && row.load !== undefined && row.assembledBytes !== undefined) {
      const band = assembly[Math.min(9, Math.floor(row.load * 10))];
      band.time.push(row.assemblyMs);
      band.bytes.push(row.assembledBytes);
    }
    if (row.bundle !== undefined && publicBundle(row.bundle) === true)
      add(rates.edge, row.edgeHit ? 1 : 0, 1);
    if (row.reusableBytes !== undefined) add(rates.waste, row.wasteBytes, row.reusableBytes);
    if (row.probes !== undefined) add(rates.bloom, row.falseHits, row.probes);
    if (row.diffBytes !== undefined) add(rates.diff, row.diffBytes, row.objectBytes);
    for (const { type, codec, original, packed } of row.compression ?? []) {
      const key = type + "-" + codec;
      const group = compression.get(key) ?? { type, codec, ...ratio() };
      add(group, packed, original);
      compression.set(key, group);
    }
  }
  const metrics = Object.fromEntries(Object.entries(samples).map(([k, values]) => [k, distribution(values)]));
  const totals = Object.fromEntries(Object.entries(rates).map(([k, row]) => [k, result(row)]));
  const assemblyByLoad = assembly.flatMap(({ time, bytes }, band) => time.length
    ? [{ band, assemblyMs: distribution(time), assembledBytes: distribution(bytes) }] : []);
  return { metrics, rates: totals, assemblyByLoad, compression: [...compression.values()].map(row =>
    ({ type: row.type, codec: row.codec, ...result(row) })) };
}
