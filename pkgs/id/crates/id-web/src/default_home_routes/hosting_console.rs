//! Semantic HTML5 control panel route (`GET /hosting-console`) for LAN game
//! hosting, online pool scaling, custody sync, instance lifecycle/pinning,
//! epoch-fenced auto-saves, deterministic replay verification/seek, and
//! `IDBUNDLE/2` online backups.

use axum::Router;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::AppState;

const HOSTING_CONSOLE_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>id — LAN Hosting &amp; Persistence Console</title>
  <style>
    :root {
      color-scheme: light dark;
      --bg: #f8fafc;
      --surface: #ffffff;
      --border: #cbd5e1;
      --fg: #0f172a;
      --muted: #475569;
      --accent: #0f766e;
      --danger: #b91c1c;
    }
    @media (prefers-color-scheme: dark) {
      :root {
        --bg: #0f172a;
        --surface: #1e293b;
        --border: #334155;
        --fg: #f1f5f9;
        --muted: #94a3b8;
        --accent: #14b8a6;
        --danger: #ef4444;
      }
    }
    * { box-sizing: border-box; }
    body { margin: 0; font-family: system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--fg); line-height: 1.45; }
    header { padding: 14px 20px; border-bottom: 1px solid var(--border); background: var(--surface); display: flex; flex-wrap: wrap; align-items: center; gap: 12px; justify-content: space-between; }
    header h1 { margin: 0; font-size: 1.15rem; }
    nav a { color: var(--accent); margin-right: 12px; text-decoration: none; font-weight: 500; }
    main { max-width: 1280px; margin: 0 auto; padding: 16px; display: grid; gap: 16px; }
    #hc-status { padding: 8px 12px; border: 1px solid var(--border); border-radius: 6px; background: var(--surface); font-size: 0.9rem; }
    #hc-status[data-state="error"] { border-color: var(--danger); color: var(--danger); font-weight: 600; }
    section { background: var(--surface); border: 1px solid var(--border); border-radius: 8px; padding: 14px 16px; }
    section h2 { margin: 0 0 10px; font-size: 1rem; display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
    .grid-forms { display: grid; grid-template-columns: repeat(auto-fit, minmax(260px, 1fr)); gap: 12px; margin-bottom: 12px; }
    form { border: 1px solid var(--border); border-radius: 6px; padding: 10px; display: grid; gap: 8px; }
    form h3 { margin: 0; font-size: 0.88rem; color: var(--muted); }
    label { display: grid; gap: 3px; font-size: 0.82rem; }
    label.inline { display: flex; align-items: center; gap: 6px; }
    input, select, textarea, button { font: inherit; font-size: 0.85rem; }
    input[type="text"], input[type="number"], select, textarea { padding: 5px 8px; border: 1px solid var(--border); border-radius: 4px; background: var(--bg); color: var(--fg); width: 100%; }
    button { padding: 5px 10px; border: 1px solid var(--border); border-radius: 4px; background: var(--accent); color: #fff; cursor: pointer; font-weight: 500; }
    button.btn-xs { padding: 2px 7px; font-size: 0.78rem; }
    button.btn-danger { background: var(--danger); }
    table { width: 100%; border-collapse: collapse; font-size: 0.84rem; }
    th, td { border-top: 1px solid var(--border); padding: 6px 8px; text-align: left; vertical-align: top; }
    .table-wrap { overflow-x: auto; }
    .mono { font-family: ui-monospace, SFMono-Regular, monospace; font-size: 0.78rem; word-break: break-all; }
    .ticket-cell span { display: inline-block; max-width: 260px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; vertical-align: middle; }
    .badge { display: inline-block; padding: 2px 7px; border-radius: 999px; border: 1px solid var(--border); font-size: 0.76rem; color: var(--muted); }
    .badge[data-valid="true"] { border-color: var(--accent); color: var(--accent); font-weight: 600; }
    .badge[data-valid="false"] { border-color: var(--danger); color: var(--danger); font-weight: 600; }
    .muted { color: var(--muted); }
    .notice { border-left: 3px solid var(--accent); padding: 6px 10px; margin-bottom: 10px; font-size: 0.84rem; background: var(--bg); }
    .row-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-bottom: 10px; }
    pre.out { background: var(--bg); border: 1px solid var(--border); border-radius: 4px; padding: 8px; font-size: 0.78rem; max-height: 220px; overflow: auto; margin: 8px 0 0; }
  </style>
</head>
<body>
  <header>
    <div>
      <h1>LAN Hosting &amp; Persistence Console</h1>
      <nav aria-label="Console Navigation">
        <a href="/">← Default Home</a>
        <a href="/hosting-console">Refresh Page</a>
      </nav>
    </div>
    <div class="row-actions" style="margin:0;">
      <label class="inline">Active Instance: <input type="text" id="hc-active-instance" placeholder="select or host" style="width:190px;" /></label>
      <button type="button" id="hc-refresh-all">Refresh All</button>
    </div>
  </header>

  <main>
    <div id="hc-status" role="status" aria-live="polite">Ready.</div>

    <noscript>
      <section>
        <h2>JSON API Endpoints (JavaScript disabled)</h2>
        <ul>
          <li><a href="/api/hosting/lan/games">GET /api/hosting/lan/games</a></li>
          <li><a href="/api/hosting/pool/instances">GET /api/hosting/pool/instances</a></li>
          <li><a href="/api/hosting/sync/custody">GET /api/hosting/sync/custody</a></li>
          <li><a href="/api/hosting/multi-node/sessions">GET /api/hosting/multi-node/sessions</a></li>
          <li><a href="/api/instances?summary=1">GET /api/instances?summary=1</a></li>
          <li><a href="/api/backup/list">GET /api/backup/list</a></li>
        </ul>
      </section>
    </noscript>

    <section id="sec-lan">
      <h2>1. LAN Game Hosting &amp; Telemetry <span class="badge">Active: <span id="hc-lan-count">0</span></span></h2>
      <div class="grid-forms">
        <form id="hc-host-form">
          <h3>Host Game on LAN</h3>
          <label>App ID <input type="text" id="hc-host-app" value="chess" required /></label>
          <label>World ID (optional) <input type="text" id="hc-host-world" placeholder="auto" /></label>
          <label>Title (optional) <input type="text" id="hc-host-title" placeholder="LAN Match" /></label>
          <label>Max Players <input type="number" id="hc-host-max-players" value="4" min="1" /></label>
          <label>Shape
            <select id="hc-host-shape">
              <option value="solo_lan">solo_lan</option>
              <option value="friend_ticket">friend_ticket</option>
              <option value="community_hub">community_hub</option>
              <option value="hosted_backstop">hosted_backstop</option>
            </select>
          </label>
          <label>Persistence
            <select id="hc-host-persistence">
              <option value="autosaved">autosaved</option>
              <option value="pinned">pinned</option>
              <option value="ephemeral">ephemeral</option>
            </select>
          </label>
          <label>Relay URLs (CSV, https://) <input type="text" id="hc-host-relays" placeholder="https://relay.example:3340" /></label>
          <label>LAN Addrs (CSV) <input type="text" id="hc-host-addrs" placeholder="192.168.1.50:4433" /></label>
          <label>TTL secs <input type="number" id="hc-host-ttl" value="3600" min="1" max="86400" /></label>
          <label class="inline"><input type="checkbox" id="hc-host-auto-persist" checked /> Auto-create persistence record</label>
          <button type="submit" id="hc-host-submit">Host on LAN</button>
        </form>

        <form id="hc-telemetry-form">
          <h3>Path Telemetry &amp; Shape Graduation</h3>
          <label>Instance ID <input type="text" id="hc-telemetry-instance" placeholder="uses active instance" /></label>
          <label>Observed Path
            <select id="hc-telemetry-path">
              <option value="">(unchanged)</option>
              <option value="lan_direct">lan_direct</option>
              <option value="wan_direct_hole_punched">wan_direct_hole_punched</option>
              <option value="encrypted_relay">encrypted_relay</option>
            </select>
          </label>
          <label>RTT ms (optional) <input type="number" id="hc-telemetry-rtt" min="0" /></label>
          <label>Graduate Shape
            <select id="hc-telemetry-shape">
              <option value="">(unchanged)</option>
              <option value="solo_lan">solo_lan</option>
              <option value="friend_ticket">friend_ticket</option>
              <option value="community_hub">community_hub</option>
              <option value="hosted_backstop">hosted_backstop</option>
            </select>
          </label>
          <label>Updated Relay URLs (CSV) <input type="text" id="hc-telemetry-relays" /></label>
          <button type="submit" id="hc-telemetry-submit">Update Telemetry / Graduate</button>
        </form>
      </div>
      <div class="table-wrap">
        <table>
          <thead><tr><th>Instance</th><th>App</th><th>Shape</th><th>Policy</th><th>Players</th><th>Path</th><th>Signed Ticket URI</th></tr></thead>
          <tbody id="hc-lan-table-body"><tr><td colspan="7" class="muted">Loading…</td></tr></tbody>
        </table>
      </div>
    </section>

    <section id="sec-pool">
      <h2>2. Online Scaling Pool &amp; Custody Sync
        <span class="badge">Overload: <span id="hc-pool-overload">healthy</span></span>
        <span class="badge">Instances: <span id="hc-pool-count">0</span></span>
      </h2>
      <div class="row-actions" id="hc-custody-summary"></div>
      <div class="grid-forms">
        <form id="hc-route-form">
          <h3>Route Participant</h3>
          <label>App ID <input type="text" id="hc-route-app" value="chess" required /></label>
          <label>Role
            <select id="hc-route-role"><option value="player">player</option><option value="spectator">spectator</option></select>
          </label>
          <label>Journal Tip <input type="number" id="hc-route-tip" value="0" min="0" /></label>
          <button type="submit" id="hc-route-submit">Route Participant</button>
        </form>

        <form id="hc-scale-form">
          <h3>Evaluate Scaling &amp; Drain Idle</h3>
          <label>App ID <input type="text" id="hc-scale-app" value="chess" required /></label>
          <label>Overload
            <select id="hc-scale-overload">
              <option value="">(unchanged)</option>
              <option value="healthy">healthy</option>
              <option value="warning">warning</option>
              <option value="critical">critical</option>
              <option value="refusing_new_work">refusing_new_work</option>
            </select>
          </label>
          <label>Idle Advance ms <input type="number" id="hc-scale-advance-ms" value="0" min="0" /></label>
          <label class="inline"><input type="checkbox" id="hc-scale-drain-idle" /> Drain idle instances</label>
          <button type="submit" id="hc-scale-submit">Scale Pool</button>
        </form>

        <form id="hc-load-form">
          <h3>Update Instance Load / Drain</h3>
          <label>Instance ID <input type="text" id="hc-load-instance" placeholder="uses active instance" /></label>
          <label>Active Players <input type="number" id="hc-load-players" min="0" /></label>
          <label>Active Spectators <input type="number" id="hc-load-spectators" min="0" /></label>
          <label class="inline"><input type="checkbox" id="hc-load-drain" /> Drain named instance</label>
          <button type="submit" id="hc-load-submit">Apply Load / Drain</button>
        </form>

        <form id="hc-custody-form">
          <h3>Trigger Custody Sync</h3>
          <label>Item ID <input type="text" id="hc-custody-item-id" placeholder="evt-1" required /></label>
          <label>Payload <input type="text" id="hc-custody-payload" placeholder="{}" /></label>
          <label>Ack Peer (optional) <input type="text" id="hc-custody-ack-peer" placeholder="peer-1" /></label>
          <button type="submit" id="hc-custody-submit">Sync Item</button>
        </form>
      </div>
      <div class="table-wrap">
        <table>
          <thead><tr><th>Instance</th><th>App</th><th>Shape</th><th>Policy</th><th>Load</th></tr></thead>
          <tbody id="hc-pool-table-body"><tr><td colspan="5" class="muted">Loading…</td></tr></tbody>
        </table>
      </div>
      <pre class="out" id="hc-pool-output"></pre>
    </section>

    <section id="sec-instances">
      <h2>3. Persisted Instances &amp; Pinning <span class="badge">Count: <span id="hc-inst-count">0</span></span></h2>
      <div class="grid-forms">
        <form id="hc-create-inst-form">
          <h3>Create Persistence Instance</h3>
          <label>Instance ID <input type="text" id="hc-inst-id" placeholder="inst-1" required /></label>
          <label>App ID <input type="text" id="hc-inst-app" value="chess" required /></label>
          <label>World ID (optional) <input type="text" id="hc-inst-world" placeholder="auto" /></label>
          <label>Policy
            <select id="hc-inst-policy">
              <option value="autosaved">autosaved</option>
              <option value="pinned_permanent">pinned_permanent</option>
              <option value="ephemeral">ephemeral</option>
            </select>
          </label>
          <label>Pin Reason <input type="text" id="hc-inst-pin-reason" placeholder="required when pinned" /></label>
          <label>Write Lease Epoch <input type="number" id="hc-inst-epoch" value="1" min="1" /></label>
          <button type="submit" id="hc-inst-create-btn">Create Instance</button>
        </form>

        <div style="border:1px solid var(--border);border-radius:6px;padding:10px;display:grid;gap:8px;align-content:start;">
          <h3 style="margin:0;font-size:0.88rem;color:var(--muted);">Pin / Unpin Controls</h3>
          <label>Policy Change Reason <input type="text" id="hc-policy-reason" value="operator-policy-update" /></label>
          <label class="inline"><input type="checkbox" id="hc-allow-demotion" /> Confirm demotion (required to unpin permanent instances)</label>
        </div>
      </div>
      <div class="table-wrap">
        <table>
          <thead><tr><th>Instance</th><th>App</th><th>Policy</th><th>Epoch</th><th>Auto-Saves</th><th>Replays</th><th>Actions</th></tr></thead>
          <tbody id="hc-inst-table-body"><tr><td colspan="7" class="muted">Loading…</td></tr></tbody>
        </table>
      </div>
    </section>

    <section id="sec-autosave-replay">
      <h2>4. Auto-Save Checkpoints &amp; 5. Deterministic Replay
        <span class="badge" id="hc-replay-verify-badge">Not verified</span>
      </h2>
      <div class="grid-forms">
        <form id="hc-autosave-form">
          <h3>Epoch-Fenced Auto-Save</h3>
          <label>Seq (optional) <input type="number" id="hc-autosave-seq" min="1" /></label>
          <label>Tick <input type="number" id="hc-autosave-tick" value="10" min="0" /></label>
          <label>Write Lease Epoch <input type="number" id="hc-autosave-epoch" value="1" min="1" /></label>
          <label>State Payload <textarea id="hc-autosave-state" rows="3">{"turn":1}</textarea></label>
          <label class="inline"><input type="checkbox" id="hc-autosave-milestone" /> Milestone checkpoint</label>
          <div class="row-actions" style="margin:0;">
            <button type="submit" id="hc-autosave-save-btn">Save Checkpoint</button>
            <button type="button" id="hc-autosave-load-btn">Load Latest</button>
          </div>
          <pre class="out" id="hc-autosave-output"></pre>
        </form>

        <form id="hc-replay-form">
          <h3>Append, Verify &amp; Seek Replay</h3>
          <label>Tick <input type="number" id="hc-replay-tick" value="1" min="0" /></label>
          <label>Actor <input type="text" id="hc-replay-actor" value="p1" required /></label>
          <label>Action JSON <input type="text" id="hc-replay-action" value='{"move":"e2e4"}' required /></label>
          <label>Initial State (frame 0 only) <input type="text" id="hc-replay-initial" placeholder='{"board":"start"}' /></label>
          <label>Keyframe State <input type="text" id="hc-replay-keyframe" value='{"board":"after"}' /></label>
          <label class="inline"><input type="checkbox" id="hc-replay-seal" /> Seal segment after append</label>
          <div class="row-actions" style="margin:0;">
            <button type="submit" id="hc-replay-append-btn">Append Frame</button>
            <button type="button" id="hc-replay-verify-btn">Verify Replay</button>
          </div>
          <div class="row-actions" style="margin:0;">
            <label class="inline">Seq <input type="number" id="hc-replay-seek-seq" min="0" style="width:70px;" /></label>
            <label class="inline">Tick <input type="number" id="hc-replay-seek-tick" min="0" style="width:70px;" /></label>
            <button type="button" id="hc-replay-seek-btn">Seek</button>
          </div>
          <pre class="out" id="hc-replay-output"></pre>
        </form>
      </div>
    </section>

    <section id="sec-backups">
      <h2>6. <code>IDBUNDLE/2</code> Online Backups <span class="badge">Stored: <span id="hc-backup-count">0</span> / 32</span></h2>
      <p class="notice" id="hc-backup-scope-notice">
        <strong>Backup scope:</strong> <code>IDBUNDLE/2</code> archives snapshot
        <code>GamePersistenceStore</code> (instances, policies, epoch-fenced auto-saves, and replays).
        They do <em>not</em> include live ephemeral <code>HostingPoolState</code> LAN tickets or scaling pool entries.
      </p>
      <div class="row-actions">
        <input type="text" id="hc-backup-id-input" placeholder="optional custom backup id" style="width:220px;" />
        <button type="button" id="hc-backup-create-btn">Create Backup</button>
        <button type="button" id="hc-backup-verify-btn">Verify Staged</button>
        <label class="inline"><input type="checkbox" id="hc-backup-no-auto-pin" /> Restore with <code>?no_auto_pin=1</code></label>
        <button type="button" id="hc-backup-restore-btn">Restore Staged</button>
      </div>
      <p class="muted" id="hc-backup-staged" style="margin:0 0 8px;">No backup staged.</p>
      <div class="table-wrap">
        <table>
          <thead><tr><th>Backup ID</th><th>Entries</th><th>Size</th><th>BLAKE3 (prefix)</th><th>Actions</th></tr></thead>
          <tbody id="hc-backup-table-body"><tr><td colspan="5" class="muted">Loading…</td></tr></tbody>
        </table>
      </div>
      <pre class="out" id="hc-backup-output"></pre>
    </section>

    <section id="sec-embed">
      <h2>Optional Embedded App Pane (<code>&lt;roc-wasm-app&gt;</code>)</h2>
      <div class="row-actions">
        <input type="text" id="hc-wasm-app-id" value="chess" style="width:160px;" />
        <button type="button" id="hc-mount-wasm-btn">Mount Embedded App</button>
      </div>
      <div id="hc-wasm-slot"></div>
    </section>
  </main>

  <script type="module" src="/static/roc-web-wasm/hosting-console.mjs"></script>
</body>
</html>
"#;

const HOSTING_CONSOLE_CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'";

async fn hosting_console_get() -> Response {
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::X_FRAME_OPTIONS, "DENY"),
            (header::CONTENT_SECURITY_POLICY, HOSTING_CONSOLE_CSP),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        HOSTING_CONSOLE_HTML,
    )
        .into_response()
}

/// Build the Axum router serving `GET /hosting-console`.
pub(crate) fn router() -> Router<AppState> {
    Router::new().route("/hosting-console", get(hosting_console_get))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use tower::ServiceExt as _;

    #[tokio::test]
    async fn hosting_console_serves_semantic_html_with_nosniff_and_scope_notice() {
        let resp = hosting_console_get().await;
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("nosniff")
        );
        assert_eq!(
            resp.headers()
                .get(header::X_FRAME_OPTIONS)
                .and_then(|v| v.to_str().ok()),
            Some("DENY")
        );
        let csp = resp
            .headers()
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok());
        assert_eq!(csp, Some(HOSTING_CONSOLE_CSP));
        let csp_str = csp.unwrap();
        assert!(csp_str.contains("'wasm-unsafe-eval'"));
        assert!(
            !csp_str
                .replace("'wasm-unsafe-eval'", "")
                .contains("'unsafe-eval'")
        );
        let body = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
        let html = std::str::from_utf8(&body).unwrap();
        assert!(html.contains("/static/roc-web-wasm/hosting-console.mjs"));
        assert!(html.contains("id=\"hc-backup-scope-notice\""));
        assert!(html.contains("GamePersistenceStore"));
        assert!(html.contains("<noscript>"));
        assert!(html.contains("hc-host-form"));
        assert!(html.contains("hc-allow-demotion"));

        // Verify router wiring responds on GET /hosting-console.
        let r: Router<()> = Router::new().route("/hosting-console", get(hosting_console_get));
        let req = Request::builder()
            .uri("/hosting-console")
            .body(Body::empty())
            .unwrap();
        let r2 = r.oneshot(req).await.unwrap();
        assert_eq!(r2.status(), StatusCode::OK);
    }
}
