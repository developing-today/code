// Browser controller for `/hosting-console`.
// Uses strictly XSS-safe DOM construction (`createElement` + `textContent`).
// Talks to `id-web` through `/static/roc-web-wasm/hosting-persistence-client.mjs`,
// displaying host-side instance, auto-save, and replay metadata while keeping
// guest state opaque per `../ABI.md` and `../../roc-world/ABI.md`.

import { createHostingPersistenceClient } from "./hosting-persistence-client.mjs";

const client = createHostingPersistenceClient();

const el = (id) => document.getElementById(id);

function clear(node) {
  while (node && node.firstChild) node.removeChild(node.firstChild);
}

function makeEl(tag, attrs = {}, text = "") {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k === "class") node.className = String(v);
    else if (v === true) node.setAttribute(k, "");
    else node.setAttribute(k, String(v));
  }
  if (text !== "") node.textContent = String(text);
  return node;
}

function setStatus(message, isError = false) {
  const banner = el("hc-status");
  if (!banner) return;
  banner.textContent = message;
  banner.dataset.state = isError ? "error" : "ok";
}

function formatErr(err) {
  if (err && typeof err === "object" && "code" in err) {
    return `${err.code}: ${err.message}`;
  }
  return err?.message ?? String(err);
}

let selectedBackupBytes = null;
let selectedBackupId = null;

function selectedInstanceId() {
  return (el("hc-active-instance")?.value ?? "").trim();
}

function setActiveInstance(instanceId) {
  const input = el("hc-active-instance");
  if (input && instanceId) input.value = instanceId;
}

function splitCsv(raw) {
  return String(raw ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

function renderKeyValueCell(row, value, mono = false) {
  const td = makeEl("td", mono ? { class: "mono" } : {}, value ?? "—");
  row.appendChild(td);
  return td;
}

async function refreshLanGames() {
  const res = await client.listLanGames();
  const tbody = el("hc-lan-table-body");
  if (!tbody) return;
  clear(tbody);
  el("hc-lan-count").textContent = String(res.count ?? 0);
  const games = Array.isArray(res.games) ? res.games : [];
  if (games.length === 0) {
    const tr = makeEl("tr");
    const td = makeEl("td", { colspan: "7", class: "muted" }, "No active LAN games hosted.");
    tr.appendChild(td);
    tbody.appendChild(tr);
    return;
  }
  for (const g of games) {
    const tr = makeEl("tr", { "data-instance-id": g.instance_id });
    renderKeyValueCell(tr, g.instance_id, true);
    renderKeyValueCell(tr, `${g.app_id} (${g.title})`);
    renderKeyValueCell(tr, g.hosting_shape);
    renderKeyValueCell(tr, g.persistence);
    renderKeyValueCell(tr, `${g.active_players ?? 0}/${g.max_players ?? 0}`);
    renderKeyValueCell(tr, g.path ?? "—");
    const uriCell = makeEl("td", { class: "mono ticket-cell" });
    uriCell.appendChild(makeEl("span", { title: g.ticket_uri }, g.ticket_uri));
    const useBtn = makeEl("button", { type: "button", class: "btn-xs" }, "Select");
    useBtn.addEventListener("click", () => {
      setActiveInstance(g.instance_id);
      if (el("hc-telemetry-instance")) el("hc-telemetry-instance").value = g.instance_id;
      if (el("hc-load-instance")) el("hc-load-instance").value = g.instance_id;
      setStatus(`Selected instance ${g.instance_id}`);
    });
    uriCell.appendChild(document.createTextNode(" "));
    uriCell.appendChild(useBtn);
    tr.appendChild(uriCell);
    tbody.appendChild(tr);
  }
}

async function refreshPoolAndCustody() {
  const [pool, custody] = await Promise.all([
    client.listPoolInstances(),
    client.getSyncCustody(),
  ]);
  el("hc-pool-overload").textContent = String(pool.overload ?? "healthy");
  el("hc-pool-count").textContent = String(pool.count ?? 0);
  const tbody = el("hc-pool-table-body");
  clear(tbody);
  const instances = Array.isArray(pool.instances) ? pool.instances : [];
  if (instances.length === 0) {
    const tr = makeEl("tr");
    tr.appendChild(makeEl("td", { colspan: "5", class: "muted" }, "Pool is empty."));
    tbody.appendChild(tr);
  } else {
    for (const inst of instances) {
      const tr = makeEl("tr", { "data-pool-instance": inst.instance_id });
      renderKeyValueCell(tr, inst.instance_id, true);
      renderKeyValueCell(tr, inst.app_id);
      renderKeyValueCell(tr, inst.hosting_shape);
      const pKind = typeof inst.persistence === "string"
        ? inst.persistence
        : inst.persistence?.kind ?? "unknown";
      renderKeyValueCell(tr, pKind);
      renderKeyValueCell(
        tr,
        `${inst.active_players ?? 0}p / ${inst.active_spectators ?? 0}s (seq ${inst.last_sequence ?? 0})`,
      );
      tbody.appendChild(tr);
    }
  }

  const s = custody.summary ?? {};
  const badgeHost = el("hc-custody-summary");
  clear(badgeHost);
  for (const [label, val] of [
    ["saved", s.saved ?? 0],
    ["pending", s.pending ?? 0],
    ["accepted", s.accepted ?? 0],
    ["retained-until", s["retained-until"] ?? 0],
    ["refused", s.refused ?? 0],
    ["outbox", s.outbox_len ?? 0],
  ]) {
    badgeHost.appendChild(makeEl("span", { class: "badge" }, `${label}: ${val}`));
  }
}

function policyKindOf(inst) {
  if (typeof inst?.policy === "string") return inst.policy;
  return inst?.policy?.kind ?? "unknown";
}

async function refreshInstances() {
  const res = await client.listInstances({ summary: true });
  el("hc-inst-count").textContent = String(res.count ?? 0);
  const tbody = el("hc-inst-table-body");
  clear(tbody);
  const items = Array.isArray(res.instances) ? res.instances : [];
  if (items.length === 0) {
    const tr = makeEl("tr");
    tr.appendChild(makeEl("td", { colspan: "7", class: "muted" }, "No persisted instances yet."));
    tbody.appendChild(tr);
    return;
  }
  if (!selectedInstanceId() && items[0]?.instance_id) {
    setActiveInstance(items[0].instance_id);
  }
  for (const inst of items) {
    const kind = policyKindOf(inst);
    const tr = makeEl("tr", { "data-persisted-instance": inst.instance_id });
    renderKeyValueCell(tr, inst.instance_id, true);
    renderKeyValueCell(tr, inst.app_id);
    renderKeyValueCell(tr, kind);
    renderKeyValueCell(tr, String(inst.write_lease_epoch ?? 1));
    renderKeyValueCell(
      tr,
      `${inst.autosave_count ?? 0} (latest ${inst.latest_checkpoint_seq ?? "—"})`,
    );
    renderKeyValueCell(
      tr,
      `${inst.replay_frame_count ?? 0}f / ${inst.replay_segment_count ?? 0}s`,
    );
    const actions = makeEl("td");
    const selectBtn = makeEl("button", { type: "button", class: "btn-xs" }, "Use");
    selectBtn.addEventListener("click", () => {
      setActiveInstance(inst.instance_id);
      if (el("hc-autosave-epoch")) {
        el("hc-autosave-epoch").value = String(inst.write_lease_epoch ?? 1);
      }
      setStatus(`Active persistence instance: ${inst.instance_id}`);
    });
    const pinBtn = makeEl("button", { type: "button", class: "btn-xs" }, "Pin");
    pinBtn.addEventListener("click", async () => {
      const reason = (el("hc-policy-reason")?.value ?? "").trim() || "operator-pin";
      try {
        await client.setInstancePolicy(inst.instance_id, {
          policy: "pinned_permanent",
          reason,
          currentPolicy: kind,
        });
        setStatus(`Pinned ${inst.instance_id} permanently.`);
        await refreshInstances();
      } catch (err) {
        setStatus(formatErr(err), true);
      }
    });
    const unpinBtn = makeEl("button", { type: "button", class: "btn-xs" }, "Unpin");
    unpinBtn.addEventListener("click", async () => {
      const reason = (el("hc-policy-reason")?.value ?? "").trim();
      const allowDemotion = Boolean(el("hc-allow-demotion")?.checked);
      try {
        await client.setInstancePolicy(inst.instance_id, {
          policy: "autosaved",
          reason,
          allowDemotion,
          currentPolicy: kind,
        });
        setStatus(`Demoted ${inst.instance_id} to autosaved.`);
        await refreshInstances();
      } catch (err) {
        setStatus(formatErr(err), true);
      }
    });
    actions.appendChild(selectBtn);
    actions.appendChild(document.createTextNode(" "));
    actions.appendChild(pinBtn);
    actions.appendChild(document.createTextNode(" "));
    actions.appendChild(unpinBtn);
    tr.appendChild(actions);
    tbody.appendChild(tr);
  }
}

async function refreshBackups() {
  const res = await client.listBackups();
  el("hc-backup-count").textContent = String(res.count ?? 0);
  const tbody = el("hc-backup-table-body");
  clear(tbody);
  const items = Array.isArray(res.backups) ? res.backups : [];
  if (items.length === 0) {
    const tr = makeEl("tr");
    tr.appendChild(makeEl("td", { colspan: "5", class: "muted" }, "No stored IDBUNDLE/2 backups."));
    tbody.appendChild(tr);
    return;
  }
  for (const b of items) {
    const tr = makeEl("tr", { "data-backup-id": b.backup_id });
    renderKeyValueCell(tr, b.backup_id, true);
    renderKeyValueCell(tr, String(b.entries_count ?? 0));
    renderKeyValueCell(tr, `${b.bytes ?? 0} B`);
    renderKeyValueCell(tr, (b.archive_blake3 ?? "").slice(0, 16), true);
    const actions = makeEl("td");

    const dlBtn = makeEl("button", { type: "button", class: "btn-xs" }, "Download & Stage");
    dlBtn.addEventListener("click", async () => {
      try {
        const dl = await client.downloadBackup(b.backup_id);
        selectedBackupBytes = dl.bytes;
        selectedBackupId = b.backup_id;
        el("hc-backup-staged").textContent =
          `Staged ${b.backup_id} (${dl.bytes.length} bytes, blake3 ${dl.archiveBlake3 ?? "n/a"})`;
        setStatus(`Downloaded backup ${b.backup_id} (${dl.bytes.length} bytes).`);
      } catch (err) {
        setStatus(formatErr(err), true);
      }
    });

    const delBtn = makeEl("button", { type: "button", class: "btn-xs btn-danger" }, "Delete");
    delBtn.addEventListener("click", async () => {
      try {
        await client.deleteBackup(b.backup_id);
        if (selectedBackupId === b.backup_id) {
          selectedBackupBytes = null;
          selectedBackupId = null;
          el("hc-backup-staged").textContent = "No backup staged.";
        }
        setStatus(`Deleted backup ${b.backup_id}.`);
        await refreshBackups();
      } catch (err) {
        setStatus(formatErr(err), true);
      }
    });

    actions.appendChild(dlBtn);
    actions.appendChild(document.createTextNode(" "));
    actions.appendChild(delBtn);
    tr.appendChild(actions);
    tbody.appendChild(tr);
  }
}

async function refreshAll() {
  try {
    await Promise.all([
      refreshLanGames(),
      refreshPoolAndCustody(),
      refreshInstances(),
      refreshBackups(),
    ]);
  } catch (err) {
    setStatus(formatErr(err), true);
  }
}

function bindEvents() {
  el("hc-refresh-all")?.addEventListener("click", async () => {
    await refreshAll();
    setStatus("Refreshed all hosting and persistence views.");
  });

  // 1. Host on LAN
  el("hc-host-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      const res = await client.hostLanGame({
        appId: el("hc-host-app").value,
        worldId: el("hc-host-world").value || undefined,
        title: el("hc-host-title").value || undefined,
        maxPlayers: Number(el("hc-host-max-players").value) || 4,
        shape: el("hc-host-shape").value,
        persistence: el("hc-host-persistence").value,
        relayUrls: splitCsv(el("hc-host-relays").value),
        lanAddrs: splitCsv(el("hc-host-addrs").value),
        ttlSecs: Number(el("hc-host-ttl").value) || 300,
        autoCreatePersistence: Boolean(el("hc-host-auto-persist").checked),
      });
      const id = res.instance?.instance_id;
      setActiveInstance(id);
      if (el("hc-telemetry-instance")) el("hc-telemetry-instance").value = id ?? "";
      if (el("hc-load-instance")) el("hc-load-instance").value = id ?? "";
      setStatus(
        `Hosted ${id} (persistence_created=${Boolean(res.persistence_created)}).`,
      );
      await refreshAll();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // 1b. LAN telemetry / graduation
  el("hc-telemetry-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      const res = await client.updateLanTelemetry({
        instanceId: el("hc-telemetry-instance").value || selectedInstanceId(),
        path: el("hc-telemetry-path").value || undefined,
        rttMs: el("hc-telemetry-rtt").value ? Number(el("hc-telemetry-rtt").value) : undefined,
        targetShape: el("hc-telemetry-shape").value || undefined,
        relayUrls: el("hc-telemetry-relays").value
          ? splitCsv(el("hc-telemetry-relays").value)
          : undefined,
      });
      setStatus(
        `Updated telemetry for ${res.instance_id} (shape=${res.instance?.hosting_shape}, path=${res.telemetry?.current_path ?? "—"}).`,
      );
      await refreshLanGames();
      await refreshPoolAndCustody();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // 2a. Route participant
  el("hc-route-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      const res = await client.routeParticipant({
        appId: el("hc-route-app").value,
        role: el("hc-route-role").value,
        journalTip: Number(el("hc-route-tip").value) || 0,
      });
      el("hc-pool-output").textContent = JSON.stringify(res, null, 2);
      setStatus(`Routed to ${res.route?.target ?? "unknown"}.`);
      await refreshLanGames();
      await refreshPoolAndCustody();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // 2b. Scale pool
  el("hc-scale-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      const res = await client.scalePool({
        appId: el("hc-scale-app").value,
        overload: el("hc-scale-overload").value || undefined,
        drainIdle: Boolean(el("hc-scale-drain-idle").checked),
        idleAdvanceMs: Number(el("hc-scale-advance-ms").value) || 0,
      });
      el("hc-pool-output").textContent = JSON.stringify(res, null, 2);
      setStatus(
        `Scaled pool: remaining=${res.remaining_instances}, drained=${res.drained?.length ?? 0}.`,
      );
      await refreshLanGames();
      await refreshPoolAndCustody();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // 2c. Update pool load / drain named instance
  el("hc-load-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      const res = await client.updatePoolLoad({
        instanceId: el("hc-load-instance").value || selectedInstanceId(),
        activePlayers: el("hc-load-players").value !== ""
          ? Number(el("hc-load-players").value)
          : undefined,
        activeSpectators: el("hc-load-spectators").value !== ""
          ? Number(el("hc-load-spectators").value)
          : undefined,
        drain: Boolean(el("hc-load-drain").checked),
      });
      el("hc-pool-output").textContent = JSON.stringify(res, null, 2);
      setStatus(`Updated load for ${res.instance_id} (drained=${Boolean(res.drained)}).`);
      await refreshLanGames();
      await refreshPoolAndCustody();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // 2d. Custody sync trigger
  el("hc-custody-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      const res = await client.triggerCustodySync({
        itemId: el("hc-custody-item-id").value,
        payload: el("hc-custody-payload").value,
        ackPeer: el("hc-custody-ack-peer").value || undefined,
      });
      el("hc-pool-output").textContent = JSON.stringify(res, null, 2);
      setStatus(`Custody synced: ${res.record?.state ?? "ok"}.`);
      await refreshPoolAndCustody();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // 3. Create instance
  el("hc-create-inst-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    try {
      const res = await client.createInstance({
        instanceId: el("hc-inst-id").value,
        appId: el("hc-inst-app").value,
        worldId: el("hc-inst-world").value || undefined,
        policy: el("hc-inst-policy").value,
        pinReason: el("hc-inst-pin-reason").value || undefined,
        writeLeaseEpoch: Number(el("hc-inst-epoch").value) || 1,
      });
      setActiveInstance(res.instance?.instance_id);
      setStatus(`Created instance ${res.instance?.instance_id}.`);
      await refreshInstances();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // 4. Auto-save & restore
  el("hc-autosave-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    const id = selectedInstanceId();
    try {
      const seqRaw = el("hc-autosave-seq").value;
      const res = await client.putAutoSave(id, {
        seq: seqRaw !== "" ? Number(seqRaw) : undefined,
        tick: Number(el("hc-autosave-tick").value) || 0,
        writeLeaseEpoch: Number(el("hc-autosave-epoch").value) || 1,
        state: el("hc-autosave-state").value,
        milestone: Boolean(el("hc-autosave-milestone").checked),
      });
      el("hc-autosave-output").textContent = JSON.stringify(res, null, 2);
      setStatus(`Saved checkpoint seq=${res.seq} (blake3 ${res.state_blake3.slice(0, 12)}…).`);
      await refreshInstances();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  el("hc-autosave-load-btn")?.addEventListener("click", async () => {
    const id = selectedInstanceId();
    try {
      const res = await client.getLatestAutoSave(id);
      el("hc-autosave-output").textContent = JSON.stringify(
        {
          seq: res.checkpoint?.seq,
          tick: res.checkpoint?.tick,
          state_blake3: res.state_blake3,
          state_utf8: res.state_utf8,
        },
        null,
        2,
      );
      if (typeof res.state_utf8 === "string") {
        el("hc-autosave-state").value = res.state_utf8;
      }
      setStatus(`Loaded latest autosave seq=${res.checkpoint?.seq} for ${id}.`);
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // 5. Replay frame, verify, seek
  el("hc-replay-form")?.addEventListener("submit", async (e) => {
    e.preventDefault();
    const id = selectedInstanceId();
    let actionObj;
    try {
      actionObj = JSON.parse(el("hc-replay-action").value);
    } catch (err) {
      setStatus(`Invalid action JSON: ${err.message}`, true);
      return;
    }
    try {
      const initRaw = el("hc-replay-initial").value;
      const res = await client.appendReplayFrame(id, {
        tick: Number(el("hc-replay-tick").value) || 0,
        actor: el("hc-replay-actor").value || "p1",
        action: actionObj,
        keyframeState: el("hc-replay-keyframe").value || undefined,
        initialState: initRaw !== "" ? initRaw : undefined,
        sealSegment: Boolean(el("hc-replay-seal").checked),
      });
      el("hc-replay-output").textContent = JSON.stringify(res, null, 2);
      setStatus(`Appended replay frame seq=${res.frame_seq} for ${id}.`);
      await refreshInstances();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  el("hc-replay-verify-btn")?.addEventListener("click", async () => {
    const id = selectedInstanceId();
    try {
      const res = await client.verifyReplay(id);
      const badge = el("hc-replay-verify-badge");
      badge.textContent = res.valid
        ? `VALID (${res.frame_count} frames, ${res.segment_count} segments)`
        : "INVALID";
      badge.dataset.valid = String(Boolean(res.valid));
      el("hc-replay-output").textContent = JSON.stringify(res, null, 2);
      setStatus(`Verified replay for ${id}: valid=${Boolean(res.valid)}.`);
    } catch (err) {
      const badge = el("hc-replay-verify-badge");
      badge.textContent = "VERIFY FAILED";
      badge.dataset.valid = "false";
      setStatus(formatErr(err), true);
    }
  });

  el("hc-replay-seek-btn")?.addEventListener("click", async () => {
    const id = selectedInstanceId();
    const seqVal = el("hc-replay-seek-seq").value;
    const tickVal = el("hc-replay-seek-tick").value;
    try {
      const res = await client.seekReplay(id, {
        seq: seqVal !== "" ? Number(seqVal) : undefined,
        tick: tickVal !== "" ? Number(tickVal) : undefined,
      });
      el("hc-replay-output").textContent = JSON.stringify(
        {
          seek_plan: res.seek_plan,
          base_keyframe_utf8: res.base_keyframe_utf8,
        },
        null,
        2,
      );
      setStatus(`Seek resolved for ${id}.`);
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // 6. IDBUNDLE/2 backup controls
  el("hc-backup-create-btn")?.addEventListener("click", async () => {
    try {
      const customId = (el("hc-backup-id-input")?.value ?? "").trim() || undefined;
      const res = await client.createBackup(customId);
      el("hc-backup-output").textContent = JSON.stringify(res, null, 2);
      setStatus(`Created backup ${res.backup_id} (${res.bytes} bytes).`);
      await refreshBackups();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  el("hc-backup-verify-btn")?.addEventListener("click", async () => {
    if (!selectedBackupBytes) {
      setStatus("Stage a backup first via Download & Stage.", true);
      return;
    }
    try {
      const res = await client.verifyBackup(selectedBackupBytes, { store: false });
      el("hc-backup-output").textContent = JSON.stringify(res, null, 2);
      setStatus(`Backup ${res.backup_id} verified: valid=${Boolean(res.valid)}.`);
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  el("hc-backup-restore-btn")?.addEventListener("click", async () => {
    if (!selectedBackupBytes) {
      setStatus("Stage a backup first via Download & Stage.", true);
      return;
    }
    try {
      const noAutoPin = Boolean(el("hc-backup-no-auto-pin")?.checked);
      const res = await client.restoreBackup(selectedBackupBytes, { noAutoPin });
      el("hc-backup-output").textContent = JSON.stringify(res, null, 2);
      setStatus(
        `Restored backup ${res.backup_id} (demoted=${res.pinned_instances_demoted_to_autosaved ?? 0}).`,
      );
      await refreshInstances();
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });

  // Optional embedded <roc-wasm-app> mount
  el("hc-mount-wasm-btn")?.addEventListener("click", async () => {
    const slot = el("hc-wasm-slot");
    if (!slot) return;
    try {
      const appId = (el("hc-wasm-app-id")?.value ?? "chess").trim() || "chess";
      if (!/^[A-Za-z0-9_-]+$/.test(appId)) {
        setStatus(
          `Invalid app ID "${appId}": expected letters, digits, underscores, or hyphens.`,
          true,
        );
        return;
      }
      const embedMod = await import("./embed.mjs");
      if (typeof embedMod.registerRocWasmApp === "function") {
        embedMod.registerRocWasmApp();
      }
      clear(slot);
      const elem = makeEl("roc-wasm-app", {
        app: appId,
        src: `/static/${appId}-web.wasm`,
        caps: "layout.self",
        mode: "embed",
      });
      if (typeof elem.addEventListener === "function") {
        elem.addEventListener("roc-wasm-ready", () => {
          setStatus(`Mounted <roc-wasm-app app="${appId}">.`);
        });
        elem.addEventListener("roc-wasm-error", (ev) => {
          const msg = ev?.detail?.error ?? "failed to load WebAssembly module";
          setStatus(`Failed to mount <roc-wasm-app app="${appId}">: ${msg}`, true);
        });
      }
      setStatus(`Mounting <roc-wasm-app app="${appId}">…`);
      slot.appendChild(elem);
    } catch (err) {
      setStatus(formatErr(err), true);
    }
  });
}

bindEvents();
refreshAll();
