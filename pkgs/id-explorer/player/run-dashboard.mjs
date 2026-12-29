// Host-only view over createRunMeter.report handles. Never pass a guest,
// a receipt stream or a cross-principal index to this surface.
import { runOutcomeLabels as reasons } from "./run-metering.mjs";
import { stageLabel, viewLabel } from "./run-trace.mjs";
import { checkedReleaseSizes } from "./release-sizes.mjs";

const mounted = new WeakMap();
const caches = { cold: "Cold", warm: "Warm", partial: "Partial", unknown: "Unknown" };
const passes = { all: "All runs", run: "Demo", reload: "Restore", replay: "Replay" };
const stages = {
  bootMs: "Signed boot", packVerificationMs: "Pack checks",
  fetchMs: "Fetch", verificationMs: "Verification", instantiateMs: "Wasm instantiation",
  initMs: "Initialization", firstViewMs: "First guest view", firstInteractiveMs: "First interactive",
  actionsMs: "Actions", elapsedMs: "Elapsed", frameMs: "Frame interval",
};
const transfers = {
  requests: "Requests", transferredBytes: "Transferred bytes", dependencyReads: "Dependency reads",
  dependencyBytes: "Dependency bytes", bootPackReads: "Boot pack reads", bootPackBytes: "Boot pack bytes",
  syncs: "Syncs", syncBytes: "Sync bytes", cacheHits: "Cache hits", cacheBytes: "Bytes from cache",
};
const stageCounters = ["requests", "transferredBytes", "cacheHits", "cacheBytes"];
const resources = {
  fuel: "Fuel", memoryBytes: "Memory bytes", moduleBytes: "Module bytes", inputBytes: "Input bytes",
  outputBytes: "Output bytes", bandwidthBytes: "Bandwidth bytes", effects: "Effects", pulls: "Graph pulls",
  retries: "Retries", verifiedChunks: "Verified chunks", dataBytes: "Data bytes", metadataBytes: "Metadata bytes",
};
const hash = text => typeof text === "string" && /^[0-9a-f]{64}$/.test(text);
const token = text => typeof text === "string" && /^[a-zA-Z0-9._-]{1,128}$/.test(text);
const formatter = new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 });
function number(value) {
  if (value === null) return "Missing";
  if (!Number.isFinite(value) || value < 0) throw Error("invalid measurement");
  return value > 0 && value < 0.01 ? "<0.01" : formatter.format(value);
}
function percentile(metric, rank) {
  if (!metric.n) return "Missing";
  return metric[rank] === null ? "Too few" : number(metric[rank]);
}
function ranks(metric) {
  return ["p50", "p90", "p99"].map(rank => percentile(metric, rank));
}
function total(report, key) {
  if (!report.metrics[key].n) return "Missing";
  return report.totals[key] === null ? "Overflow" : number(report.totals[key]);
}

// Single-principal and administrative reports have distinct access
// policies. Only their finished, redacted rows share a table format.
export function stageCosts(rows, table, counters = stageCounters) {
  const insert = table("Stage costs", ["Component · stage", "Samples", "Failed",
    "p50 (ms)", "p90 (ms)", "p99 (ms)", "Requests", "Bytes transferred", "Cache hits", "Bytes from cache"]);
  for (const series of rows) {
    const { elapsedMs } = series.metrics;
    insert(stageLabel(series), [number(elapsedMs.n), number(series.failed), ...ranks(elapsedMs),
      ...stageCounters.map(name => total(series, name))]);
  }
  for (const key of counters) {
    if (!stageCounters.includes(key)) throw Error("unknown transfer measure");
    const counter = table("Stage transfers · " + transfers[key],
      ["Component · stage", "Total", "Samples", "p50", "p90", "p99"], key);
    for (const series of rows) {
      // A span can finish without reporting any transfer counters.
      // Each counter has its own sample count and rank thresholds.
      const metric = series.metrics[key];
      counter(stageLabel(series), [total(series, key), number(metric.n), ...ranks(metric)]);
    }
  }
}

// Scope and lifetime are supplied by the authorized harness. A mismatched
// report invalidates the entire comparison. Do not retain the prior view.
function snapshot({ appId, buildSha256, source, variants, windowMs, signal }) {
  if (!token(appId) || !hash(buildSha256) || !token(source) || !Number.isSafeInteger(windowMs) ||
      windowMs <= 0 || windowMs > 86_400_000 || !Array.isArray(variants) || !variants.length ||
      new Set(variants.map(v => v.variantHash)).size !== variants.length) throw Error("invalid scope");
  const states = Object.keys(caches).filter(key => key === "cold" || key === "warm" ||
    variants.some(v => v[key] || v.views?.[key] || v.tuning?.[key]));
  const rows = variants.map(({ variantHash, ...reports }, index) => {
    if (!hash(variantHash)) throw Error("invalid variant");
    const row = { variantHash, views: {}, tuning: {}, label: "V" + (index + 1) };
    for (const cache of states) {
      function read(handle) {
        signal.throwIfAborted();
        const report = handle(windowMs), tags = report.tags;
        if (tags.appId !== appId || tags.buildSha256 !== buildSha256 || tags.source !== source ||
            tags.variantHash !== variantHash || tags.cache !== cache || report.through - report.since !== windowMs)
          throw Error("meter mismatch");
        return report;
      }
      if (reports[cache]) row[cache] = read(reports[cache]);
      if (reports.views?.[cache]) row.views[cache] = read(reports.views[cache]);
      if (reports.tuning?.[cache]) row.tuning[cache] = read(reports.tuning[cache]);
    }
    return row;
  });
  return { rows, states };
}

export function showRunDashboard(region, options) {
  const doc = region.ownerDocument;
  if (!region.isConnected || region === doc.body || doc.defaultView !== doc.defaultView.top)
    throw Error("trusted-host-required");
  mounted.get(region)?.();
  region.replaceChildren();
  const { signal, appId, buildSha256, source, windowMs } = options;
  let state, scope;
  function clear() {
    signal?.removeEventListener("abort", clear);
    if (mounted.get(region) !== clear) return;
    state = undefined;
    scope = undefined;
    mounted.delete(region);
    region.replaceChildren();
  }
  if (!signal || signal.aborted) return clear;
  mounted.set(region, clear);
  signal.addEventListener("abort", clear, { once: true });

  function add(parent, tag, value, className) {
    const el = doc.createElement(tag);
    if (value !== undefined) el.textContent = value;
    if (className) el.className = className;
    parent.append(el);
    return el;
  }
  function table(parent, title, headers) {
    const wrap = add(parent, "div", undefined, "run-scroll");
    wrap.setAttribute("role", "region");
    wrap.setAttribute("aria-label", title);
    wrap.tabIndex = 0;
    const grid = add(wrap, "table");
    add(grid, "caption", title);
    const head = add(add(grid, "thead"), "tr");
    for (const text of headers) add(head, "th", text).scope = "col";
    const body = add(grid, "tbody");
    return (label, cells) => {
      const row = add(body, "tr");
      add(row, "th", label).scope = "row";
      for (const text of cells) {
        const cell = add(row, "td", text);
        if (text === "Missing" || text === "Too few") cell.className = "run-muted";
      }
      return row;
    };
  }
  function distribution(parent, title, rows, report, showTotals = false) {
    const insert = table(parent, title, ["Measure", ...(showTotals ? ["Total"] : []),
      "Samples", "p50", "p90", "p99"]);
    for (const [key, label] of Object.entries(rows)) {
      const metric = report.metrics[key];
      if (!metric) continue; // frames are independent of an individual demo pass
      insert(label, [...(showTotals ? [total(report, key)] : []), number(metric.n), ...ranks(metric)]);
    }
  }
  function control(parent, label, choices, change = () => render(false)) {
    const field = add(parent, "label", label);
    const select = add(field, "select");
    for (const [key, value] of Object.entries(choices)) add(select, "option", value).value = key;
    select.addEventListener("change", change);
    return select;
  }

  const view = doc.createElement("section");
  view.className = "run-dashboard";
  view.setAttribute("aria-label", "Run metrics");
  let overview, detail, variant, cache, pass, status;
  function layout() {
    const top = add(view, "header");
    const title = add(top, "div");
    add(title, "h2", "Run metrics");
    add(title, "p", appId + " · Budget " + source);
    const button = add(top, "button", "Refresh");
    button.type = "button";
    button.addEventListener("click", () => render(true));
    add(add(view, "p", "Build "), "code", buildSha256);
    add(view, "p", "Each meter covers the last " + number(windowMs) + " ms. " +
      "Percentiles need 2 samples for p50, 10 for p90 and 100 for p99.", "run-note");
    if (options.sizes !== undefined) {
      const sizes = checkedReleaseSizes(options.sizes, appId, buildSha256);
      const row = table(view, "Release sizes", ["Artifact", "Bytes"]);
      row(sizes.sourceFiles === null ? "App source" : "App source (" + number(sizes.sourceFiles) +
        (sizes.sourceFiles === 1 ? " file)" : " files)"), [number(sizes.sourceBytes)]);
      row("Compiled Wasm", [number(sizes.compiledBytes)]);
      row("Gzip of Wasm", [number(sizes.gzipBytes)]);
      add(view, "p", "Gzip measures the module alone. Observed transfers below include only the bytes recorded " +
        "by this host for each variant and cache state.", "run-note");
    }
    overview = add(view, "div");
    const filters = add(view, "fieldset");
    add(filters, "legend", "Inspect a run group");
    variant = control(filters, "Variant", Object.fromEntries(state.rows.map((row, i) =>
      [i, row.label + " · " + row.variantHash.slice(0, 12)])));
    cache = control(filters, "Cache", Object.fromEntries(state.states.map(key => [key, caches[key]])));
    const first = state.rows[0];
    cache.value = state.states.find(key => first[key]) ??
      state.states.find(key => first.tuning[key] || first.views[key]) ?? "cold";
    pass = control(filters, "Pass", passes);
    status = add(view, "p");
    status.setAttribute("role", "status");
    detail = add(view, "div");
  }
  function comparison() {
    overview.replaceChildren();
    const insert = table(overview, "All runs by variant", ["Variant · cache", "Runs", "Requests",
      "Bytes transferred", "Interactive p50 (ms)", "FPS"]);
    for (const row of state.rows) for (const key of state.states) {
      const report = row[key];
      const cells = report ? [number(report.n), total(report, "requests"), total(report, "transferredBytes"),
        percentile(report.metrics.firstInteractiveMs, "p50"), number(report.fps)] : Array(5).fill("Missing");
      insert(row.label + " · " + caches[key], cells);
    }
  }
  function linkedStages(window) {
    const { lifetimeLoss: lost, views, since, through, truncated } = window;
    add(detail, "h3", "Linked stages");
    add(detail, "p", "All passes for this principal and release after " + new Date(since).toISOString() +
      " through " + new Date(through).toISOString() + ". Stages can overlap. Compare bytes within a stage.", "run-note");
    if (truncated) add(detail, "p", "Incomplete window due to overwritten spans.", "run-warning");
    add(detail, "p", "Meter lifetime losses · Dropped spans " + number(lost.droppedSpans) +
      " · Overwritten spans " + number(lost.overwrittenSpans), "run-note");
    const select = control(detail, "Stage view", views.map(viewLabel), redraw);
    const content = add(detail, "div");
    const filters = add(detail, "div");
    const measure = control(filters, "Transfer measure",
      Object.fromEntries(stageCounters.map(key => [key, transfers[key]])), redraw);
    const breakdown = add(filters, "div");
    function redraw() {
      if (!content.isConnected || mounted.get(region) !== clear) return;
      try { draw(); } catch { clear(); }
    }
    function draw() {
      content.replaceChildren();
      breakdown.replaceChildren();
      const view = views[select.selectedIndex];
      filters.hidden = !view.n;
      if (!view.n) return add(content, "p", "No stages observed");
      stageCosts(view.series, (title, headers, key) =>
        table(key ? breakdown : content, title, headers), [measure.value]);
    }
    draw();
  }
  function transferOverview(window) {
    const { since, through, lifetimeLoss, rates, compression } = window;
    add(detail, "h3", "Graph transfers");
    add(detail, "p", "All passes after " + new Date(since).toISOString() +
      " through " + new Date(through).toISOString() + ". Transfer measurements can overlap run counters.",
      "run-note");
    add(detail, "p", "Meter lifetime losses · Dropped observations " + number(lifetimeLoss.dropped) +
      " · Overwritten observations " + number(lifetimeLoss.overwritten),
      lifetimeLoss.dropped || lifetimeLoss.overwritten ? "run-warning" : "run-note");
    distribution(detail, "Transfer measurements", {
      load: "Server load fraction", assemblyMs: "Assembly (ms)", assembledBytes: "Assembly input (bytes)",
      latencyMs: "Client latency (ms)", bandwidth: "Body read rate (bytes/ms)", diffBytes: "Changed chunks (bytes)",
    }, window);
    if (window.assemblyByLoad?.length) {
      const addBand = table(detail, "Assembly by server load",
        ["Load", "Samples", "Input p50 (bytes)", "Input p90 (bytes)", "Input p99 (bytes)",
          "Time p50 (ms)", "Time p90 (ms)", "Time p99 (ms)"]);
      for (const { band, assemblyMs, assembledBytes } of window.assemblyByLoad) {
        if (!Number.isInteger(band) || band < 0 || band > 9 || assemblyMs.n !== assembledBytes.n)
          throw Error("invalid load band");
        const label = band * 10 + "% to " + (band === 9 ? "100%" : "under " + (band + 1) * 10 + "%");
        addBand(label, [number(assemblyMs.n), ...ranks(assembledBytes), ...ranks(assemblyMs)]);
      }
    }
    const insert = table(detail, "Transfer ratios", ["Measure", "Samples", "Numerator", "Denominator", "Ratio"]);
    function rate(label, value) {
      const text = n => value.overflow ? "Overflow" : value.n ? number(n) : "Missing";
      insert(label, [number(value.n), text(value.numerator), text(value.denominator), text(value.ratio)]);
    }
    rate("Edge hits / lookups", rates.edge);
    rate("Unused / reusable bytes", rates.waste);
    rate("False hits / absent probes", rates.bloom);
    rate("Changed / whole bytes", rates.diff);
    if (compression.length) {
      add(detail, "p", "Compression shows packed bytes divided by original bytes for verified members.", "run-note");
      for (const group of compression) {
        if (!["text", "json", "wasm", "image", "video", "audio", "other"].includes(group.type) ||
            !["raw", "brotli", "zstd"].includes(group.codec)) throw Error("unknown compression group");
        rate(group.type + " · " + group.codec, group);
      }
    }
  }
  function details() {
    detail.replaceChildren();
    const row = state.rows[variant.selectedIndex], window = row[cache.value];
    const name = [row.label, caches[cache.value], passes[pass.value]].join(" · ");
    add(add(detail, "p", "Variant "), "code", row.variantHash);
    const tuning = row.tuning[cache.value], views = row.views[cache.value];
    function extraTables() {
      if (pass.value !== "all") return;
      if (views) linkedStages(views);
      if (tuning) transferOverview(tuning);
    }
    if (!window) {
      status.textContent = name + (views || tuning ? " · No run meter connected" : " · No meter connected");
      extraTables();
      return;
    }
    const timestamp = ms => new Date(ms).toISOString();
    const report = pass.value === "all" ? window : window.demo?.[pass.value];
    status.textContent = name + " · " + (report?.n
      ? number(report.n) + (report.n === 1 ? " run" : " runs") : "No runs observed");
    add(detail, "p", "After " + timestamp(window.since) + " through " + timestamp(window.through), "run-note");
    const lost = window.lifetimeLoss;
    if (window.truncated.runs || window.truncated.frames) {
      const parts = [window.truncated.runs && "runs", window.truncated.frames && "frames"].filter(Boolean);
      add(detail, "p", "Incomplete window for " + parts.join(" and ") + " due to overwritten samples.", "run-warning");
    }
    add(detail, "p", "Meter lifetime losses · Dropped runs " + number(lost.droppedRuns) +
      " · Dropped frames " + number(lost.droppedFrames) + " · Overwritten runs " + number(lost.overwrittenRuns) +
      " · Overwritten frames " + number(lost.overwrittenFrames), "run-note");
    if (!report) return;
    const list = add(detail, "ul", undefined, "run-outcomes");
    for (const [outcome, n] of Object.entries(report.outcomes)) {
      if (!Object.hasOwn(reasons, outcome)) throw Error("unknown outcome");
      add(list, "li", reasons[outcome] + " · " + number(n));
    }
    if (report.partial) add(detail, "p", number(report.partial) +
      (report.partial === 1 ? " partial run" : " partial runs") + " excluded from worker counter percentiles.",
      "run-warning");
    if (pass.value === "all") add(detail, "p", "Frame rate · " + number(report.fps) +
      (report.fps === null ? "" : " FPS") + " · " + number(report.metrics.frameMs.n) + " intervals");
    distribution(detail, "Stage timings (ms)", stages, report);
    distribution(detail, "Transfers", transfers, report, true);
    distribution(detail, "Worker counters", resources, report);
    extraTables();
  }
  function render(refresh) {
    if (mounted.get(region) !== clear) return;
    if (!region.isConnected || signal.aborted) return clear();
    try {
      if (refresh) {
        // Pin the approved list on first render. A changed authorization
        // context requires a new mount, never a refresh of the old view.
        scope ??= { signal, appId, buildSha256, source, windowMs,
          variants: options.variants.map(({ variantHash, cold, warm, partial, unknown, views, tuning }) =>
            ({ variantHash, cold, warm, partial, unknown, views: { ...views }, tuning: { ...tuning } })) };
        const next = snapshot(scope);
        if (signal.aborted || mounted.get(region) !== clear) return;
        state = next;
        if (!overview) layout();
        comparison();
      }
      details();
      if (view.parentNode !== region) region.replaceChildren(view);
    } catch {
      state = undefined;
      if (!signal.aborted && mounted.get(region) === clear) region.textContent = "Run metrics unavailable";
    }
  }
  // Refresh a mounted view without losing the host's filter selection.
  clear.refresh = () => render(true);
  render(true);
  return clear;
}
