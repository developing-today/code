// Pure computations shared by the Cost Explorer browser client and Bun tests.
// Keep this file browser-safe: it is served as-is and has no DOM dependencies.

export function pctRank(vals, v, higherBetter) {
  var xs = vals.filter(function (x) { return x != null; });
  if (xs.length < 2 || v == null) return null;
  var worse = 0, ties = 0;
  xs.forEach(function (x) {
    if (x === v) ties++;
    else if (higherBetter ? x < v : x > v) worse++;
  });
  return Math.round((100 * (worse + 0.5 * (ties - 1))) / (xs.length - 1));
}

export function paretoSet(rows, dims) {
  var pool = rows.filter(function (p) { return dims.every(function (d) { return d.get(p) != null; }); });
  return pool.filter(function (p) {
    return !pool.some(function (q) {
      if (q === p) return false;
      var allGe = true, anyGt = false;
      dims.forEach(function (d) {
        var a = d.get(q), b = d.get(p);
        if (d.better === "high") { if (a < b) allGe = false; if (a > b) anyGt = true; }
        else { if (a > b) allGe = false; if (a < b) anyGt = true; }
      });
      return allGe && anyGt;
    });
  });
}

export function gapMetrics(rows) {
  var map = {};
  rows.forEach(function (p) {
    var g = { score: p.score, cost: p.cost, time: p.time, tps: p.tps, gapScore: null, gapCost: null, gapSpeed: null };
    if (p.cost != null && p.score != null) {
      var best = null, minCost = null;
      rows.forEach(function (q) {
        if (q.cost == null || q.score == null) return;
        if (q.cost <= p.cost && (best == null || q.score > best)) best = q.score;
        if (q.score >= p.score && (minCost == null || q.cost < minCost)) minCost = q.cost;
      });
      if (best != null) g.gapScore = best - p.score;
      if (minCost != null && minCost > 0) g.gapCost = p.cost / minCost;
    }
    if (p.time != null && p.score != null) {
      var bestT = null;
      rows.forEach(function (q) {
        if (q.time == null || q.score == null) return;
        if (q.time <= p.time && (bestT == null || q.score > bestT)) bestT = q.score;
      });
      if (bestT != null) g.gapSpeed = bestT - p.score;
    }
    map[p.key] = g;
  });
  return map;
}

var INEQ_OPS = {
  "<": function (a, b) { return a < b; },
  "<=": function (a, b) { return a <= b; },
  "=": function (a, b) { return a === b; },
  ">=": function (a, b) { return a >= b; },
  ">": function (a, b) { return a > b; },
};

export function applyInequalityFilters(rows, mode, combine, conditions) {
  if (mode === "off") return rows;
  var active = conditions.filter(function (c) { return c.value !== "" && !isNaN(Number(c.value)); });
  if (!active.length) return rows;
  var gaps = gapMetrics(rows);
  return rows.filter(function (p) {
    var g = gaps[p.key];
    var results = active.map(function (c) {
      var v = g ? g[c.metric] : null;
      if (v == null || !INEQ_OPS[c.op]) return false;
      return INEQ_OPS[c.op](v, Number(c.value));
    });
    var match = combine === "or" ? results.some(Boolean) : results.every(Boolean);
    return mode === "reject" ? !match : match;
  });
}

export function logEdges(vals, n) {
  var xs = vals.filter(function (v) { return v != null && v > 0; });
  if (!xs.length) return [];
  var mn = Math.min.apply(null, xs), mx = Math.max.apply(null, xs);
  if (mn === mx) return [mn, mx];
  var edges = [];
  for (var i = 0; i <= n; i++) edges.push(mn * Math.pow(mx / mn, i / n));
  return edges;
}

export function normalizeBandFractions(value) {
  if (!Array.isArray(value) || value.length < 2 || value.length > 9) return null;
  var fractions = value.map(Number);
  if (fractions[0] !== 0 || fractions[fractions.length - 1] !== 1) return null;
  for (var i = 0; i < fractions.length; i++) {
    if (!isFinite(fractions[i]) || fractions[i] < 0 || fractions[i] > 1) return null;
    if (i > 0 && fractions[i] <= fractions[i - 1]) return null;
  }
  return fractions;
}

export function uniformBandFractions(count) {
  var n = Math.max(1, Math.min(8, Math.floor(Number(count) || 3)));
  var fractions = [];
  for (var i = 0; i <= n; i++) fractions.push(i / n);
  return fractions;
}

export function scoreEdges(rows, n, bandFractions) {
  var xs = rows.map(function (p) { return p.score; }).filter(function (v) { return v != null; });
  if (!xs.length) return [];
  var mn = Math.min.apply(null, xs), mx = Math.max.apply(null, xs);
  var fractions = normalizeBandFractions(bandFractions);
  if (fractions) return fractions.map(function (fraction) { return mn + ((mx - mn) * fraction); });
  var edges = [];
  for (var i = 0; i <= n; i++) edges.push(mn + ((mx - mn) * i) / n);
  return edges;
}

export function bandIndex(v, edges) {
  for (var i = 0; i < edges.length - 1; i++) {
    if (v >= edges[i] && (i === edges.length - 2 ? v <= edges[i + 1] : v < edges[i + 1])) return i;
  }
  return -1;
}

/**
 * Split a populated score band at the median gap between distinct visible
 * scores. The reference partitioner is `bandIndex`: both sides must still
 * contain at least one visible score after the new boundary is inserted.
 */
export function splitScoreBand(rows, bandFractions, index) {
  var fractions = normalizeBandFractions(bandFractions);
  if (!fractions) return { ok: false, reason: "Score-band boundaries are invalid." };
  var count = fractions.length - 1;
  if (!Number.isInteger(index) || index < 0 || index >= count) {
    return { ok: false, reason: "Select a score band to split." };
  }
  if (count >= 8) return { ok: false, reason: "A maximum of 8 score bands is supported." };

  var scores = rows
    .filter(function (row) { return row.score != null && isFinite(Number(row.score)); })
    .map(function (row) { return Number(row.score); });
  if (scores.length < 2) return { ok: false, reason: "This band needs at least two visible scores to split." };
  var minimum = Math.min.apply(null, scores), maximum = Math.max.apply(null, scores);
  if (!(maximum > minimum)) return { ok: false, reason: "This band has no distinct visible scores to split." };

  var edges = scoreEdges(rows, count, fractions);
  var selected = scores
    .filter(function (score) { return bandIndex(score, edges) === index; })
    .sort(function (a, b) { return a - b; });
  var unique = selected.filter(function (score, position) { return position === 0 || score !== selected[position - 1]; });
  if (unique.length < 2) return { ok: false, reason: "This band needs two distinct visible scores to split." };

  var gap = Math.floor((unique.length - 1) / 2);
  var lower = unique[gap], upper = unique[gap + 1];
  var cut = lower + (upper - lower) / 2;
  // Adjacent floating-point values may have no representable midpoint;
  // placing the cut at the upper value is still non-empty under bandIndex's
  // left-inclusive/right-exclusive partition rule.
  if (!(cut > lower && cut < upper)) cut = upper;
  var fraction = (cut - minimum) / (maximum - minimum);
  if (!(fraction > fractions[index] && fraction < fractions[index + 1])) {
    return { ok: false, reason: "No interior score boundary keeps both bands non-empty." };
  }
  var nextFractions = fractions.slice(0, index + 1).concat([fraction], fractions.slice(index + 1));
  var nextEdges = scoreEdges(rows, count + 1, nextFractions);
  var leftCount = scores.filter(function (score) { return bandIndex(score, nextEdges) === index; }).length;
  var rightCount = scores.filter(function (score) { return bandIndex(score, nextEdges) === index + 1; }).length;
  if (!leftCount || !rightCount) {
    return { ok: false, reason: "That boundary would make one of the score bands empty." };
  }
  return { ok: true, fractions: nextFractions, cut: cut, leftCount: leftCount, rightCount: rightCount };
}

/** Remove the shared boundary between adjacent bands, keeping at least two. */
export function mergeScoreBands(bandFractions, boundaryIndex) {
  var fractions = normalizeBandFractions(bandFractions);
  if (!fractions || fractions.length <= 3) return null;
  if (!Number.isInteger(boundaryIndex) || boundaryIndex <= 0 || boundaryIndex >= fractions.length - 1) return null;
  return fractions.slice(0, boundaryIndex).concat(fractions.slice(boundaryIndex + 1));
}

function cmpDesc(a, b) {
  if (a == null && b == null) return 0;
  if (a == null) return 1;
  if (b == null) return -1;
  return b - a;
}

function cmpAsc(a, b) {
  if (a == null && b == null) return 0;
  if (a == null) return 1;
  if (b == null) return -1;
  return a - b;
}

function fmtN(v, d) {
  return v == null ? "—" : String(Math.round(v * Math.pow(10, d)) / Math.pow(10, d));
}

// Site 1's "Tune this band" (#1400): the recommendation settings a band
// may override. An override applies only to its own score tier; an empty
// value inherits the global setting, and "none" on an absolute limit
// lifts that limit inside the band. An unknown key or an unreadable
// number is ignored.
export var BAND_OVERRIDE_KEYS = ["allow", "speedPriority", "priceAllow", "slowAllow", "altWindow", "diversity", "dominance", "perBand", "maxCost", "maxSec"];

export function bandSettings(R, overrides, tier) {
  var out = {};
  Object.keys(R || {}).forEach(function (k) { out[k] = R[k]; });
  var o = overrides && Object.prototype.hasOwnProperty.call(overrides, String(tier)) ? overrides[String(tier)] : null;
  var changed = [];
  if (o && typeof o === "object") {
    BAND_OVERRIDE_KEYS.forEach(function (k) {
      if (!Object.prototype.hasOwnProperty.call(o, k)) return;
      var v = o[k];
      if (v === "" || v == null) return;
      if (v === "none") {
        if (k !== "maxCost" && k !== "maxSec") return;
        v = "";
      } else if (k !== "diversity" && k !== "dominance") {
        // A numeric setting takes only a finite, non-negative number; an
        // unreadable value is ignored rather than silently disabling a gate.
        var num = Number(v);
        if (!isFinite(num) || num < 0) return;
      }
      out[k] = v;
      changed.push(k);
    });
  }
  return { settings: out, overridden: changed };
}

export function computeRecommendations(rows, R0, bandCount, scoreName, overrides, bandFractions, planPerspective) {
  var scored = rows.filter(function (p) { return p.score != null; });
  if (!scored.length) return { bands: [], empty: "No scored configurations are visible under the current filters." };
  var lo = Math.min.apply(null, scored.map(function (p) { return p.score; }));
  var hi = Math.max.apply(null, scored.map(function (p) { return p.score; }));
  var customFractions = normalizeBandFractions(bandFractions);
  var n = customFractions ? customFractions.length - 1 : Math.max(2, Math.min(8, Number(bandCount) || 3));
  var edges = customFractions ? scoreEdges(scored, n, customFractions) : null;
  var w = (hi - lo) / n || 1;
  var bands = [];
  for (var i = 0; i < n; i++) {
    var bLo = customFractions ? edges[i] : lo + i * w;
    var bHi = customFractions ? edges[i + 1] : (i === n - 1 ? hi : lo + (i + 1) * w);
    var members = scored.filter(function (p) {
      return customFractions
        ? bandIndex(p.score, edges) === i
        : p.score >= bLo && (i === n - 1 ? p.score <= bHi : p.score < bHi);
    });
    if (!members.length) {
      if (customFractions) {
        var emptyTuned = bandSettings(R0, overrides, i);
        bands.push({
          label: "Score band " + (i + 1) + " · " + scoreName + " " + fmtN(bLo, 2) + (i === n - 1 ? " to ≤ " : " to < ") + fmtN(bHi, 2),
          members: [], best: null, ref: null, picks: [], decision: {},
          priceCeil: null, timeCeil: null, floor: null,
          tier: i, settings: emptyTuned.settings, overridden: emptyTuned.overridden,
        });
      }
      continue;
    }
    var tuned = bandSettings(R0, overrides, i);
    var R = tuned.settings;
    var best = Math.max.apply(null, members.map(function (p) { return p.score; }));
    var decision = {};
    var candidates = [];
    members.forEach(function (p) {
      if (p.time == null || (!planPerspective && p.cost == null)) decision[p.key] = planPerspective ? "Missing selected speed" : "Missing selected cost or speed";
      else candidates.push(p);
    });
    var ref = candidates.slice().sort(function (a, b) { return cmpDesc(a.score, b.score) || (planPerspective ? 0 : cmpAsc(a.cost, b.cost)); })[0] || null;
    var maxCost = planPerspective || R.maxCost === "" || R.maxCost == null ? null : Number(R.maxCost);
    var maxTime = R.maxSec === "" || R.maxSec == null ? null : Number(R.maxSec);
    var nearTop = [];
    candidates.forEach(function (p) {
      if (p.score < best - Number(R.allow)) decision[p.key] = "Below near-top score floor";
      else if (maxCost != null && p.cost > maxCost) decision[p.key] = "Above the absolute price limit";
      else if (maxTime != null && p.time > maxTime) decision[p.key] = "Above the absolute time limit";
      else nearTop.push(p);
    });
    var picks = [];
    var cheapest = null, fastest = null, priceCeil = null, timeCeil = null;
    if (nearTop.length) {
      if (!planPerspective) cheapest = Math.min.apply(null, nearTop.map(function (p) { return p.cost; }));
      fastest = Math.min.apply(null, nearTop.map(function (p) { return p.time; }));
      if (!planPerspective) priceCeil = cheapest * (1 + Number(R.priceAllow) / 100);
      timeCeil = fastest * Number(R.slowAllow);
      var survivors = [];
      nearTop.forEach(function (p) {
        if (!planPerspective && p.cost > priceCeil) decision[p.key] = "Above relative price allowance";
        else if (p.time > timeCeil) decision[p.key] = "Slower than relative speed limit";
        else survivors.push(p);
      });
      var kept = survivors.filter(function (p) {
        if (R.dominance === "none") return true;
        var dominated = survivors.some(function (q) {
          if (q === p) return false;
          if (R.dominance === "lab" && q.creator !== p.creator) return false;
          return planPerspective
            ? q.score >= p.score && q.time <= p.time && (q.score > p.score || q.time < p.time)
            : q.score >= p.score && q.cost <= p.cost && q.time <= p.time && (q.score > p.score || q.cost < p.cost || q.time < p.time);
        });
        if (dominated) decision[p.key] = planPerspective
          ? (R.dominance === "lab" ? "Dominated within its lab" : "Dominated on score and speed")
          : (R.dominance === "lab" ? "Dominated within its lab" : "Dominated on score, price and speed");
        return !dominated;
      });
      var sw = Number(R.speedPriority) / 100;
      var bestScorePerSecond = planPerspective ? Math.max.apply(null, kept.map(function (p) { return p.score / p.time; })) : null;
      var ranked = kept.map(function (p) {
        return { p: p, factor: planPerspective
          ? bestScorePerSecond / (p.score / p.time)
          : Math.pow(p.time / fastest, sw) * Math.pow(p.cost / cheapest, 1 - sw) };
      }).sort(function (a, b) { return a.factor - b.factor || cmpDesc(a.p.score, b.p.score); });
      var bestFactor = ranked.length ? ranked[0].factor : null;
      var pickedLabs = {};
      var passes = R.diversity === "labsfirst" ? 2 : 1;
      for (var pass = 0; pass < passes && picks.length < Number(R.perBand); pass++) {
        ranked.forEach(function (r) {
          if (picks.length >= Number(R.perBand)) return;
          if (picks.some(function (x) { return x.p.key === r.p.key; })) return;
          if (bestFactor != null && r.factor > bestFactor * Number(R.altWindow)) return;
          if (R.diversity === "lab" && pickedLabs[r.p.creator]) return;
          if (R.diversity === "labsfirst" && pass === 0 && pickedLabs[r.p.creator]) return;
          picks.push(r);
          pickedLabs[r.p.creator] = true;
        });
      }
      ranked.forEach(function (r) {
        if (picks.some(function (x) { return x.p.key === r.p.key; })) { decision[r.p.key] = "Recommended"; return; }
        if (decision[r.p.key]) return;
        if (bestFactor != null && r.factor > bestFactor * Number(R.altWindow)) decision[r.p.key] = "Outside the alternative window";
        else if (R.diversity === "lab" && pickedLabs[r.p.creator]) decision[r.p.key] = "Not selected — one choice per lab";
        else decision[r.p.key] = "Not selected — band cap reached";
      });
    }
    var displayBandNumber = customFractions ? i + 1 : bands.length + 1;
    bands.push({
      label: "Score band " + displayBandNumber + " · " + scoreName + " " + fmtN(bLo, 2) + (i === n - 1 ? " to ≤ " : " to < ") + fmtN(bHi, 2),
      members: members, best: best, ref: ref, picks: picks, decision: decision,
      priceCeil: priceCeil, timeCeil: timeCeil, floor: best - Number(R.allow),
      tier: i, settings: R, overridden: tuned.overridden,
    });
  }
  return { bands: bands, empty: null };
}

export function normName(s) {
  var t = String(s || "").toLowerCase().replace(/[^a-z0-9]+/g, " ").trim();
  for (var i = 0; i < 3; i++) t = t.replace(/(\d) (\d)/g, "$1.$2");
  return t.replace(/\s+/g, " ");
}

export function fastestPercentileThreshold(times, percentile) {
  var sorted = (times || []).filter(function (time) { return time != null && isFinite(Number(time)); })
    .map(Number).sort(function (a, b) { return a - b; });
  if (!sorted.length) return null;
  var q = Math.max(0, Math.min(100, Number(percentile) || 0));
  var index = Math.max(0, Math.ceil(((100 - q) / 100) * sorted.length) - 1);
  return sorted[index];
}

function pjBand(e, settings) {
  if (!e.rate || !e.rate.bands.length) return null;
  var bands = e.rate.bands;
  var win = bands.filter(function (b) { return b.window === settings.window; });
  var pool = win.length ? win : bands.filter(function (b) { return b.window == null || b.window === "flat"; });
  if (!pool.length) pool = bands;
  var input = Number(settings.inputTokens) || 0;
  for (var i = 0; i < pool.length; i++) {
    var b = pool[i];
    if ((b.minTokens == null || input >= b.minTokens) && (b.maxTokens == null || input < b.maxTokens)) return b;
  }
  return null;
}

function pjTiming(e, aaPoints, caiPoints) {
  var norm = normName(e.name);
  var sets = [aaPoints, caiPoints];
  for (var si = 0; si < sets.length; si++) {
    var cands = sets[si].filter(function (p) { return normName(p.family) === norm; });
    for (var i = 0; i < cands.length; i++) if (cands[i].tps != null) return { tps: cands[i].tps, ttft: cands[i].ttft };
  }
  return null;
}

export function projectTask(e, settings, aaPoints, caiPoints) {
  var band = pjBand(e, settings);
  if (!band) return { cost: null, time: null, band: null };
  var input = Number(settings.inputTokens) || 0, answer = Number(settings.answerTokens) || 0, thinking = Number(settings.thinkingTokens) || 0;
  var turns = Number(settings.turns) || 0;
  var cacheShare = (Number(settings.cacheReadPct) || 0) / 100;
  var writesShare = (Number(settings.writesPct) || 0) / 100;
  var uncached = input * (1 - cacheShare);
  var reads = input * cacheShare;
  var writes = uncached * writesShare;
  var missing = band.input == null || band.output == null || (reads > 0 && band.cacheRead == null) || (writes > 0 && band.cacheWrite == null);
  var cost = null;
  if (!missing) {
    var perTurn = (uncached * band.input + reads * (band.cacheRead || 0) + writes * (band.cacheWrite || 0) + (answer + thinking) * band.output) / 1000000;
    cost = turns * perTurn;
  }
  var timing = pjTiming(e, aaPoints, caiPoints);
  var time = null;
  if (timing && timing.tps) {
    var throughputFactor = Number(settings.throughputFactor) || 1;
    var latencyFactor = Number(settings.latencyFactor) || 1;
    time = turns * (((timing.ttft || 0) * latencyFactor) + answer / (timing.tps * throughputFactor) + (Number(settings.overheadSec) || 0));
  }
  return { cost: cost, time: time, band: band };
}


// --- plan views: baselines, sorting, dominance (#9852 items 1-3) ----------
// Pure computations for the /aa plan views, shared by the browser
// client (render.ts delegates — no inline copies) and Bun tests.

// baselineRatios(rows, baselineKeys): per row, its score-per-cost and
// score-per-second ("speed" = score / time-per-task) alongside the same
// ratios expressed as multiples of each selected baseline row. A ratio
// is null when any input is missing or a denominator is zero, and a
// baseline multiple is null when either side's ratio is null.
export function baselineRatios(rows, baselineKeys) {
  var byKey = {};
  rows.forEach(function (p) { byKey[p.key] = p; });
  function eff(p) {
    if (!p) return { perCost: null, perSpeed: null };
    return {
      perCost: p.score != null && p.cost != null && p.cost > 0 ? p.score / p.cost : null,
      perSpeed: p.score != null && p.time != null && p.time > 0 ? p.score / p.time : null,
    };
  }
  var bases = (baselineKeys || []).filter(function (k) { return byKey[k]; })
    .map(function (k) { return { key: k, e: eff(byKey[k]) }; });
  var out = {};
  rows.forEach(function (p) {
    var e = eff(p);
    var entry = { scorePerCost: e.perCost, scorePerSpeed: e.perSpeed, vs: {} };
    bases.forEach(function (b) {
      entry.vs[b.key] = {
        scorePerCost: e.perCost != null && b.e.perCost ? e.perCost / b.e.perCost : null,
        scorePerSpeed: e.perSpeed != null && b.e.perSpeed ? e.perSpeed / b.e.perSpeed : null,
      };
    });
    out[p.key] = entry;
  });
  return out;
}

// sortRows(rows, key, dir): stable, null-safe ordering. `key` is a row
// field name or a getter function; `dir` is "asc" or "desc". Nulls sort
// last in BOTH directions (the module's cmpAsc/cmpDesc convention);
// string values compare lexically, also nulls-last. Remaining ties
// break on row key so the order is fully deterministic.
export function sortRows(rows, key, dir) {
  var out = rows.slice();
  if (!key) return out;
  var get = typeof key === "function" ? key : function (p) { return p[key]; };
  out.sort(function (a, b) {
    var va = get(a), vb = get(b);
    var c;
    if (typeof va === "string" || typeof vb === "string") {
      if (va == null && vb == null) c = 0;
      else if (va == null) c = 1;
      else if (vb == null) c = -1;
      else c = (dir === "asc" ? 1 : -1) * (va < vb ? -1 : va > vb ? 1 : 0);
    } else {
      c = dir === "asc" ? cmpAsc(va, vb) : cmpDesc(va, vb);
    }
    if (c !== 0) return c;
    return a.key < b.key ? -1 : a.key > b.key ? 1 : 0;
  });
  return out;
}

// applyDominanceFilters(rows, opts): opts = { dominated, slower,
// dumber, pricier } booleans. "dominated" keeps only the Pareto
// frontier over (score high, cost low, time low) — the semantics of
// computeRecommendations' dominance decision. The single-dimension
// toggles hide a row when another row is no worse on all three
// dimensions and strictly better on the toggled one ("slower" = time,
// "dumber" = score, "pricier" = cost). Rows with a missing dimension
// are never hidden: no complete comparison exists for them.
export function applyDominanceFilters(rows, opts) {
  opts = opts || {};
  var out = rows.slice();
  function complete(p) { return p.score != null && p.cost != null && p.time != null; }
  if (opts.dominated) {
    var frontier = paretoSet(out, [
      { get: function (p) { return p.score; }, better: "high" },
      { get: function (p) { return p.cost; }, better: "low" },
      { get: function (p) { return p.time; }, better: "low" },
    ]);
    var keep = {};
    frontier.forEach(function (p) { keep[p.key] = true; });
    out = out.filter(function (p) { return keep[p.key] || !complete(p); });
  }
  var toggles = [
    { on: opts.slower, strict: function (q, p) { return q.time < p.time; } },
    { on: opts.dumber, strict: function (q, p) { return q.score > p.score; } },
    { on: opts.pricier, strict: function (q, p) { return q.cost < p.cost; } },
  ];
  toggles.forEach(function (t) {
    if (!t.on) return;
    var pool = out.slice();
    out = pool.filter(function (p) {
      if (!complete(p)) return true;
      return !pool.some(function (q) {
        return q !== p && complete(q) && q.score >= p.score && q.cost <= p.cost && q.time <= p.time && t.strict(q, p);
      });
    });
  });
  return out;
}

// --- provider-level selection/filtering (#9853 item 4) ---------------------
// Provider multi-select for the plan/model tables, as pure computations
// so the Muse Spaces (AI Benchmarks / AI Plans & Usage) run exactly the
// code the PM-stack views run (#9852 item 4 shipped provider selection
// only inside render.ts's inline browser script, which no other surface
// can import). Semantics mirror that implementation: a row carries a
// `provider` id and a display `providerName`; an empty selection means
// "all providers" (the providerAny=false state); once a selection is
// active, a row survives only when its provider id is selected, so a
// row with no provider id is hidden while a selection is active.

// providerFacets(rows): the selectable provider list for a row set —
// one entry per distinct provider id, with its display name (falling
// back to the id) and row count, sorted by display name then id so
// every surface renders the same chip order.
export function providerFacets(rows) {
  var seen = {};
  var out = [];
  (rows || []).forEach(function (p) {
    if (!p || p.provider == null || p.provider === "") return;
    var id = String(p.provider);
    if (!seen[id]) {
      seen[id] = { provider: id, providerName: p.providerName ? String(p.providerName) : id, count: 0 };
      out.push(seen[id]);
    }
    seen[id].count++;
  });
  out.sort(function (a, b) {
    return a.providerName < b.providerName ? -1 : a.providerName > b.providerName ? 1
      : a.provider < b.provider ? -1 : a.provider > b.provider ? 1 : 0;
  });
  return out;
}

// filterByProviders(rows, selected): `selected` is the selected provider
// ids as an array, a Set, or a { id: truthy } map (the S.providers
// shape). Null/undefined/empty selection returns every row (a copy);
// otherwise only rows whose provider id is selected, in input order.
export function filterByProviders(rows, selected) {
  var set = {};
  var n = 0;
  if (selected) {
    var ids = typeof selected.forEach === "function" && !Array.isArray(selected)
      ? Array.from(selected)
      : Array.isArray(selected) ? selected : Object.keys(selected).filter(function (k) { return selected[k]; });
    ids.forEach(function (id) { set[String(id)] = true; n++; });
  }
  if (!n) return rows.slice();
  return rows.filter(function (p) { return p && p.provider != null && !!set[String(p.provider)]; });
}

// --- /aa chart zoom/pan viewBox behavior (#9581) ---------------------------
// Pure, DOM-free chart-view math shared by the browser enhancer in
// render.ts (which delegates to these functions — no inline copies)
// and Bun tests. A chart view state is { base: [x, y, w, h], cur:
// [x, y, w, h] | null }; cur === null means "show the base viewBox".

export function parseChartViewBox(s) {
  var p = (s || "").split(/\s+/).map(Number);
  if (p.length !== 4 || p.some(function (n) { return !isFinite(n); })) return null;
  return p;
}

export function effectiveChartView(st) {
  return st.cur || st.base;
}

export function clampChartView(st) {
  if (!st.cur) return;
  var b = st.base, c = st.cur;
  c[0] = Math.min(Math.max(c[0], b[0]), b[0] + b[2] - c[2]);
  c[1] = Math.min(Math.max(c[1], b[1]), b[1] + b[3] - c[3]);
}

export function zoomChartView(st, factor, fx, fy) {
  var cur = st.cur ? st.cur.slice() : st.base.slice();
  var nw = Math.min(Math.max(cur[2] * factor, st.base[2] / 16), st.base[2]);
  var nh = nw * st.base[3] / st.base[2];
  var cx = cur[0] + (fx == null ? 0.5 : fx) * cur[2];
  var cy = cur[1] + (fy == null ? 0.5 : fy) * cur[3];
  cur[0] = cx - (fx == null ? 0.5 : fx) * nw;
  cur[1] = cy - (fy == null ? 0.5 : fy) * nh;
  cur[2] = nw; cur[3] = nh;
  st.cur = nw >= st.base[2] ? null : cur;
  if (st.cur) clampChartView(st);
}

// Returns true when the pan was applied, false when it is a no-op
// (not zoomed, or the element has no layout size to scale against).
export function panChartView(st, dx, dy, width, height) {
  if (!st.cur || !width || !height) return false;
  st.cur[0] -= dx * st.cur[2] / width;
  st.cur[1] -= dy * st.cur[3] / height;
  clampChartView(st);
  return true;
}

export function resetChartView(st) {
  st.cur = null;
}

// Click-suppression contract (#4154): after a moved drag the enhancer
// stamps data-zsuppress with the pointerup time; a click arriving
// within 400 ms of that stamp is the drag's tail and is swallowed,
// any other click (no stamp, or stamp expired) reaches selection.
export function chartClickSuppressed(rawStamp, now) {
  var t = Number(rawStamp || 0);
  return !!t && now - t < 400;
}
export function unpricedScoredPoints(points) {
  // #1400 remainder: configurations that carry a score but no published
  // cost. They cannot appear on any cost chart, so the explorer lists
  // them as detail-opening buttons instead. Input order is the caller's
  // visible set (filters/hidden already applied); this helper only
  // selects and orders: score descending, then family/effort for a
  // stable, scannable list. No score/cost computation happens here.
  return (points || [])
    .filter(function (p) { return p && p.score != null && p.cost == null; })
    .slice()
    .sort(function (a, b) {
      return (b.score - a.score)
        || String(a.family || "").localeCompare(String(b.family || ""))
        || String(a.effort || "").localeCompare(String(b.effort || ""));
    });
}

// Cost x Score comparison-line overlays (#1400 remainder). The scatter
// draws hand-rolled SVG from the visible rows; these helpers compute the
// overlay polylines in data coordinates from that same row set, so the
// overlays cannot drift from the dots. The chart's x axis is
// log10(cost) and its y axis is linear score, so the OLS trend is fit in
// that same (log10(cost), score) space, and the envelope reuses
// paretoSet with cost-low / score-high — the chart's own frontier
// semantics. Smoothing is a centered window-3 moving average on the
// score coordinate with the endpoints pinned to the exact computed
// values, so a smoothed line still starts and ends on real data.

// OLS fit of score on log10(cost). Returns the fit plus the observed
// cost span, or null when fewer than two usable points exist or every
// cost is identical (no slope to estimate).
export function costScoreOls(points) {
  var xs = [], ys = [], costs = [];
  (points || []).forEach(function (p) {
    if (p && p.cost != null && p.cost > 0 && p.score != null) {
      xs.push(Math.log10(p.cost));
      ys.push(p.score);
      costs.push(p.cost);
    }
  });
  var n = xs.length;
  if (n < 2) return null;
  var sx = 0, sy = 0;
  var i;
  for (i = 0; i < n; i++) { sx += xs[i]; sy += ys[i]; }
  var mx = sx / n, my = sy / n;
  var sxx = 0, sxy = 0;
  for (i = 0; i < n; i++) { sxx += (xs[i] - mx) * (xs[i] - mx); sxy += (xs[i] - mx) * (ys[i] - my); }
  if (sxx === 0) return null;
  return {
    slope: sxy / sxx,
    intercept: my - (sxy / sxx) * mx,
    n: n,
    costMin: Math.min.apply(null, costs),
    costMax: Math.max.apply(null, costs),
  };
}

function smoothScores(line) {
  // Centered window-3 moving average on score, endpoints pinned.
  if (line.length < 3) return line;
  return line.map(function (pt, i) {
    if (i === 0 || i === line.length - 1) return pt;
    return { cost: pt.cost, score: (line[i - 1].score + pt.score + line[i + 1].score) / 3 };
  });
}

// Observed upper envelope: the cost/score Pareto frontier (cost low,
// score high), cost-ascending, deduplicated to one point per cost, then
// smoothed. A frontier the chart already draws dashed; this is its
// smoothed overlay twin.
export function costScoreEnvelope(points) {
  var valid = (points || []).filter(function (p) { return p && p.cost != null && p.score != null; });
  if (valid.length < 2) return [];
  var front = paretoSet(valid, [
    { get: function (p) { return p.cost; }, better: "low" },
    { get: function (p) { return p.score; }, better: "high" },
  ]);
  var byCost = {};
  front.forEach(function (p) {
    if (byCost[p.cost] == null || p.score > byCost[p.cost]) byCost[p.cost] = p.score;
  });
  var line = Object.keys(byCost).map(function (c) { return { cost: Number(c), score: byCost[c] }; })
    .sort(function (a, b) { return a.cost - b.cost; });
  return smoothScores(line);
}

// Smoothed upper-tail expectation: per log-cost bin (logEdges, the same
// binning the band code uses), the mean of the top half of scores — the
// tail's expectation, not its max — plotted at the bin's log-center,
// then smoothed. Bins with fewer than two scored points carry no tail
// estimate and are skipped.
export function costScoreTail(points, binCount) {
  var valid = (points || []).filter(function (p) { return p && p.cost != null && p.cost > 0 && p.score != null; });
  if (valid.length < 2) return [];
  var edges = logEdges(valid.map(function (p) { return p.cost; }), binCount || 8);
  if (edges.length < 2) return [];
  var line = [];
  for (var i = 0; i < edges.length - 1; i++) {
    var lo = edges[i], hi = edges[i + 1];
    var last = i === edges.length - 2;
    var scores = valid
      .filter(function (p) { return p.cost >= lo && (last ? p.cost <= hi : p.cost < hi); })
      .map(function (p) { return p.score; })
      .sort(function (a, b) { return b - a; });
    if (scores.length < 2) continue;
    var tail = scores.slice(0, Math.max(1, Math.floor(scores.length / 2)));
    var mean = tail.reduce(function (a, b) { return a + b; }, 0) / tail.length;
    line.push({ cost: Math.sqrt(lo * hi), score: mean });
  }
  return smoothScores(line);
}

// Per-chart point-label modes (#1400 remainder). The three scatter charts
// (xpl-c1/c2/c3) label a subset of their dots: "key" labels frontier +
// selected points (the historical behavior, kept as the default), "all"
// labels every plotted point, and "none" labels nothing. Mode state lives
// per chart id on the page (S.labelBy); these helpers normalize the raw
// stored value and decide one point so Bun tests exercise exactly the
// code the browser runs.
export function resolveLabelMode(mode) {
  if (mode === "all" || mode === "none" || mode === "key") return mode;
  return "key";
}

export function shouldLabelPoint(mode, onFrontier, isSelected) {
  var m = resolveLabelMode(mode);
  if (m === "all") return true;
  if (m === "none") return false;
  return !!(onFrontier || isSelected);
}

// Per-chart third-metric limits + magnification (#1400 remainder). Each of
// the three scatter charts (xpl-c1/c2/c3) sizes its dots by a third metric
// (c1: cost, c2: time, c3: score — the chart's sizeMetric). A per-chart
// limit gates dots on that metric: "unset" keeps everything (the
// historical behavior, kept as the default), "atmost"/"atleast" keep only
// dots at or under/over a numeric threshold. The threshold follows the
// inequality-filter convention: empty or non-numeric means inactive. A dot
// whose third metric is unmeasured cannot satisfy an active limit, so it
// is hidden — same rule as applyInequalityFilters. "Per-band limits" cap
// the plotted dots per score band (at most N kept, in visible order), so a
// dense band cannot drown the chart. Limit state lives per chart id on the
// page (S.limitBy[id] = { mode, value, perBand }); magnification state
// lives alongside it (S.magBy[id] = "fit" | "150" | "200"). These helpers
// normalize the raw stored values so Bun tests exercise exactly the code
// the browser runs.
export function resolveLimitMode(mode) {
  if (mode === "atmost" || mode === "atleast") return mode;
  return "unset";
}

export function limitThreshold(raw) {
  if (raw === "" || raw == null) return null;
  var t = Number(raw);
  return isFinite(t) ? t : null;
}

export function passesChartLimit(value, mode, threshold) {
  var m = resolveLimitMode(mode);
  var t = limitThreshold(threshold);
  if (m === "unset" || t == null) return true;
  if (value == null) return false;
  var v = Number(value);
  if (!isFinite(v)) return false;
  return m === "atmost" ? v <= t : v >= t;
}

export function applyChartLimit(rows, get, spec) {
  spec = spec || {};
  var m = resolveLimitMode(spec.mode);
  var t = limitThreshold(spec.value);
  if (m === "unset" || t == null) return rows;
  return rows.filter(function (p) { return passesChartLimit(get(p), m, t); });
}

export function capPointsPerBand(rows, maxPer, bandOf) {
  var n = Math.floor(Number(maxPer));
  if (!(n >= 1)) return rows;
  var seen = {};
  return rows.filter(function (p) {
    var b = "b" + bandOf(p);
    seen[b] = seen[b] || 0;
    if (seen[b] >= n) return false;
    seen[b]++;
    return true;
  });
}

// The Model Explorer's user-pinned comparison tray is a bounded,
// order-preserving set of catalog keys. Keep this transition pure so the
// browser and its model-based oracle exercise the same six-item rule.
export function toggleCompareSelection(selected, modelId, limit) {
  var rawLimit = Number(limit);
  var max = limit == null || !isFinite(rawLimit) ? 6 : Math.max(0, Math.floor(rawLimit));
  var out = [];
  var seen = Object.create(null);
  if (Array.isArray(selected)) {
    selected.forEach(function (id) {
      if (typeof id !== "string" || !id || seen[id] || out.length >= max) return;
      seen[id] = true;
      out.push(id);
    });
  }
  if (typeof modelId !== "string" || !modelId) return out;
  if (out.indexOf(modelId) >= 0) return out.filter(function (id) { return id !== modelId; });
  if (out.length >= max) return out;
  return out.concat([modelId]);
}

export function resolveMagnify(mag) {
  if (mag === "150" || mag === "200") return mag;
  return "fit";
}

export function magnifyWidth(mag) {
  var m = resolveMagnify(mag);
  return m === "fit" ? "" : m + "%";
}
