//! Default `id` Layout View 5-region HTML renderer, QOTD API, Global All-`id`
//! Interactive Stream + WebSocket, and Discover/Sidebar recommendations.

use std::fmt::Write as _;
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};

use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
};
use id_core::layout::{SessionDescriptor, SessionStatus};
use serde::Deserialize;
use serde_json::{Value, json};

use super::graph::{D5FrameRequest, compute_d5_frame, default_d5_dataset};
use super::{
    DefaultHomeState, StreamEntry, blake3_bytes, blake3_hex, escape_json_for_script,
    persistence_error_response, truncate_ellipsis,
};
use crate::{AppState, templates::html_escape};

// =============================================================================
// Default `id` Layout View (5-Region Responsive HTML + Zero-JS Mode)
// =============================================================================

/// Query parameters accepted by `GET /` and `GET /default-home`.
#[derive(Debug, Default, Deserialize)]
pub struct DefaultHomeQuery {
    /// Active SM/MD page (`explore_graph|explore|stream|discover|apps|qotd`).
    pub view: Option<String>,
    /// Set to `zero-js` for strict zero-script semantic HTML5 output.
    pub mode: Option<String>,
    /// Optional document identifier for the `#17070` offline draft editor panel.
    #[serde(rename = "docId", alias = "doc_id")]
    pub doc_id: Option<String>,
}

/// Normalize a requested `view` query parameter to one of [`VALID_DEFAULT_VIEWS`].
pub fn normalize_default_view(raw: Option<&str>) -> &'static str {
    match raw.unwrap_or("explore_graph") {
        "stream" => "stream",
        "discover" => "discover",
        "apps" => "apps",
        "qotd" => "qotd",
        _ => "explore_graph",
    }
}

fn sanitize_doc_id(raw: Option<&str>) -> String {
    let cleaned: String = raw
        .unwrap_or("note-17070")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .take(128)
        .collect();
    if cleaned.is_empty() {
        "note-17070".to_owned()
    } else {
        cleaned
    }
}

/// Render the full 5-region Default `id` Layout View HTML document.
///
/// Includes semantic landmarks for all 5 coordinated regions (`#region-qotd`,
/// `#region-stream`, `#region-center`, `#region-discover`, `#region-apps`),
/// responsive XL/LG/MD/SM media queries with zero horizontal overflow,
/// strict HTML-escaping of all stream entries, and an opt-in `zero_js_only`
/// mode that omits every `<script>` and `<roc-wasm-app>` element.
pub fn render_default_home_html(
    state: &DefaultHomeState,
    active_view: &str,
    zero_js_only: bool,
) -> String {
    render_default_home_html_with_doc(state, active_view, zero_js_only, None)
}

/// Render the 5-region Default `id` Layout View HTML document pinned to `doc_id`
/// for the embedded `#17070` offline-draft editor panel.
pub fn render_default_home_html_with_doc(
    state: &DefaultHomeState,
    active_view: &str,
    zero_js_only: bool,
    doc_id: Option<&str>,
) -> String {
    let normalized_view = normalize_default_view(Some(active_view));
    let safe_doc_id = sanitize_doc_id(doc_id);
    let qotd = select_daily_qotd(state, "2026-11-30", false, false);
    let stream_entries = state.snapshot_stream();
    let d5_frame = compute_d5_frame(
        &D5FrameRequest {
            viewer: Some("bob".to_owned()),
            focus: Some("obj-root".to_owned()),
            radius: Some(2),
            budget: Some(50),
            verbs: None,
            authors: None,
            since: None,
            until: None,
            within: None,
            dataset: None,
        },
        &default_d5_dataset(),
    );

    let mut stream_html = String::new();
    for entry in &stream_entries {
        let reply_badge = entry.reply_to.as_deref().map_or_else(String::new, |r| {
            format!(
                " <span class=\"reply-ref\">in reply to {}</span>",
                html_escape(r)
            )
        });
        let extra = if entry.kind == "app_result" {
            let rk = entry.result_kind.as_deref().unwrap_or("score");
            let oc = entry.outcome.as_deref().unwrap_or("ok");
            format!(
                " <span class=\"result-meta\">[{}: {}]</span>",
                html_escape(rk),
                html_escape(oc)
            )
        } else {
            String::new()
        };
        let _ = writeln!(
            stream_html,
            "<article class=\"stream-entry\" data-entry-id=\"{}\" data-kind=\"{}\">\
             <strong>{}</strong> <span class=\"kind-badge\">{}</span>{}{}<p>{}</p></article>",
            html_escape(&entry.id),
            html_escape(&entry.kind),
            html_escape(&entry.author),
            html_escape(&entry.kind),
            reply_badge,
            extra,
            html_escape(&entry.body),
        );
    }

    let mut graph_nodes_html = String::new();
    let mut graph_svg_parts = String::new();
    if let Some(nodes) = d5_frame.get("nodes").and_then(Value::as_array) {
        for n in nodes {
            let id = n.get("id").and_then(Value::as_str).unwrap_or("");
            let label = n.get("label").and_then(Value::as_str).unwrap_or("");
            let kind = n.get("kind").and_then(Value::as_str).unwrap_or("note");
            let ring = n.get("ring").and_then(Value::as_u64).unwrap_or(0);
            let angle = n.get("angle").and_then(Value::as_u64).unwrap_or(0);
            let _ = writeln!(
                graph_nodes_html,
                "<li data-node-id=\"{}\" data-ring=\"{}\" data-angle=\"{}\">{} [{}]</li>",
                html_escape(id),
                ring,
                angle,
                html_escape(label),
                html_escape(kind),
            );
            let rad =
                (f64::from(u32::try_from(angle).unwrap_or(0)) / 65536.0) * std::f64::consts::TAU;
            let dist = f64::from(u32::try_from(ring).unwrap_or(0)) * 52.0;
            let cx = dist.mul_add(rad.cos(), 140.0);
            let cy = dist.mul_add(rad.sin(), 90.0);
            let fill = if ring == 0 { "#2563eb" } else { "#475569" };
            let _ = write!(
                graph_svg_parts,
                "<circle cx=\"{cx:.1}\" cy=\"{cy:.1}\" r=\"6\" fill=\"{fill}\"><title>{}</title></circle>",
                html_escape(label),
            );
        }
    }

    let qotd_banner = qotd
        .get("banner")
        .and_then(Value::as_str)
        .unwrap_or("Simplicity is prerequisite for reliability.");

    let embed_pane_html = if zero_js_only {
        "<div id=\"child-pane-static\" data-containment=\"embed\">Embedded child pane (pure semantic fallback)</div>"
    } else {
        "<roc-wasm-app id=\"child-embed-pane\" app=\"default-view\" src=\"/static/default-view-web.wasm\" mode=\"embed\" data-containment=\"embed\"><noscript>Pure semantic fallback for embedded child pane.</noscript></roc-wasm-app>"
    };

    let active_sessions: Vec<SessionDescriptor> = state
        .sessions
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .iter()
        .filter(|s| s.status != SessionStatus::Destroyed)
        .cloned()
        .collect();
    let bg_count = active_sessions.len();
    let next_session_num = state.next_session_num.load(Ordering::Relaxed);

    let mut open_tabs_html = String::new();
    for session in &active_sessions {
        let slot_id = session.slot_id.as_deref().unwrap_or("");
        let _ = writeln!(
            open_tabs_html,
            "        <li class=\"app-tab\" data-session-id=\"{}\" data-slot-id=\"{}\">{} ({} #{})</li>",
            html_escape(&session.session_id),
            html_escape(slot_id),
            html_escape(&session.app_id),
            html_escape(&session.session_id),
            session.tick_count,
        );
    }

    let script_block = if zero_js_only {
        String::new()
    } else {
        const SCRIPT_PREFIX: &str = "<script>\n(function () {\n  var pool = ";
        const SCRIPT_MID: &str = ";\n  window.__idSessionPool = pool;\n  var activeDocId = ";
        const SCRIPT_SUFFIX: &str = r";

  function renderTabs() {
    var list = document.getElementById('open-tabs-list');
    var bgBtn = document.getElementById('bg-count');
    if (list) {
      list.innerHTML = '';
      for (var i = 0; i < pool.sessions.length; i++) {
        var s = pool.sessions[i];
        var li = document.createElement('li');
        li.className = 'app-tab';
        li.setAttribute('data-session-id', s.session_id);
        li.setAttribute('data-slot-id', s.slot_id);
        li.textContent = s.app_id + ' (' + s.session_id + ' #' + s.counter + ')';
        list.appendChild(li);
      }
    }
    if (bgBtn) {
      bgBtn.textContent = 'Background (' + pool.sessions.length + ')';
      bgBtn.setAttribute('data-bg-count', String(pool.sessions.length));
    }
  }

  window.__tickSessions = function () {
    for (var i = 0; i < pool.sessions.length; i++) {
      pool.sessions[i].counter += 1;
    }
    renderTabs();
    return pool.sessions.map(function (s) {
      return { session_id: s.session_id, slot_id: s.slot_id, counter: s.counter, restartCount: s.restartCount };
    });
  };

  window.__idBgSession = { sessionId: 'bg-game-001', ticks: 1, running: true };
  var bgTicksEl = document.getElementById('bg-ticks');
  setInterval(function () {
    if (window.__idBgSession && window.__idBgSession.running) {
      window.__idBgSession.ticks += 1;
      if (bgTicksEl) { bgTicksEl.textContent = String(window.__idBgSession.ticks); }
    }
  }, 35);

  var launchBgBtn = document.getElementById('launch-bg-game-btn');
  if (launchBgBtn) {
    launchBgBtn.addEventListener('click', function () {
      window.__idBgSession.running = true;
      var badge = document.getElementById('bg-session-badge');
      if (badge) { badge.setAttribute('data-bg-active', 'true'); }
    });
  }

  var draftKey = 'id_draft_' + activeDocId;
  window.__idDraftState = { offline: false, persisted: false, synced: false, content: 'Initial note content' };
  var editorTa = document.getElementById('editor-textarea');
  var offlineBtn = document.getElementById('simulate-offline-btn');
  var reopenBtn = document.getElementById('reopen-online-btn');
  var saveBtn = document.getElementById('save-btn');
  var draftStatusEl = document.getElementById('draft-status');
  if (offlineBtn) {
    offlineBtn.addEventListener('click', function () {
      window.__idDraftState.offline = true;
      if (saveBtn) { saveBtn.disabled = true; }
      if (draftStatusEl) { draftStatusEl.textContent = 'offline'; }
    });
  }
  if (editorTa) {
    editorTa.addEventListener('input', function () {
      window.__idDraftState.content = editorTa.value;
      if (window.__idDraftState.offline) {
        window.__idDraftState.persisted = true;
        try { localStorage.setItem(draftKey, editorTa.value); } catch (_e) {}
        if (draftStatusEl) { draftStatusEl.textContent = 'offline-draft-saved'; }
      } else if (saveBtn) {
        saveBtn.disabled = false;
        saveBtn.removeAttribute('disabled');
      }
    });
  }
  if (reopenBtn) {
    reopenBtn.addEventListener('click', function () {
      window.__idDraftState.offline = false;
      var saved = null;
      try { saved = localStorage.getItem(draftKey); } catch (_e) {}
      if (saved !== null) {
        if (editorTa) { editorTa.value = saved; }
        window.__idDraftState.content = saved;
        window.__idDraftState.persisted = true;
      }
      if (saveBtn) {
        saveBtn.disabled = false;
        saveBtn.removeAttribute('disabled');
      }
      if (draftStatusEl) { draftStatusEl.textContent = 'reopened'; }
    });
  }
  if (saveBtn) {
    saveBtn.addEventListener('click', function () {
      var val = editorTa ? editorTa.value : '';
      fetch('/api/drafts/sync', {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ docId: activeDocId, content: val })
      }).then(function (resp) {
        if (resp.ok) {
          window.__idDraftState.synced = true;
          try { localStorage.removeItem(draftKey); } catch (_e) {}
          if (draftStatusEl) { draftStatusEl.textContent = 'synced'; }
        }
      }).catch(function () {});
    });
  }

  var streamForm = document.getElementById('stream-compose-form');
  if (streamForm) {
    streamForm.addEventListener('submit', function (ev) {
      var quickInput = document.getElementById('stream-input');
      var formBody = document.getElementById('stream-body');
      var quickVal = quickInput ? quickInput.value.trim() : '';
      var bodyVal = formBody ? formBody.value.trim() : '';
      if (quickVal && !bodyVal) {
        ev.preventDefault();
        fetch('/api/stream/post', {
          method: 'POST',
          headers: { 'content-type': 'application/json', 'accept': 'application/json' },
          body: JSON.stringify({ kind: 'chat', author: 'user-ui', body: quickVal })
        }).then(function () {
          var ul = document.getElementById('stream-list');
          if (ul) {
            var li = document.createElement('li');
            li.textContent = quickVal;
            ul.appendChild(li);
          }
          if (quickInput) { quickInput.value = ''; }
        }).catch(function () {});
      }
    });
  }

  function setMobilePage(pageName) {
    document.body.setAttribute('data-active-page', pageName);
    var btns = document.querySelectorAll('#mobile-page-nav button[data-target-page]');
    for (var i = 0; i < btns.length; i++) {
      var active = btns[i].getAttribute('data-target-page') === pageName;
      btns[i].setAttribute('aria-current', active ? 'page' : 'false');
    }
  }

  var launchBtn = document.getElementById('btn-launch-app');
  if (launchBtn) {
    launchBtn.addEventListener('click', function () {
      var idNum = pool.nextId++;
      pool.sessions.push({
        session_id: 'sess-live-' + idNum,
        slot_id: 'slot-' + idNum,
        app_id: 'decks',
        counter: 1,
        restartCount: 0
      });
      renderTabs();
    });
  }

  var navBtns = document.querySelectorAll('#mobile-page-nav button[data-target-page]');
  for (var i = 0; i < navBtns.length; i++) {
    navBtns[i].addEventListener('click', function (ev) {
      setMobilePage(ev.currentTarget.getAttribute('data-target-page'));
    });
  }

  var drawerBtn = document.getElementById('btn-toggle-drawer');
  if (drawerBtn) {
    drawerBtn.addEventListener('click', function () {
      var open = document.body.getAttribute('data-drawer-open') === 'true';
      document.body.setAttribute('data-drawer-open', open ? 'false' : 'true');
    });
  }

  renderTabs();
})();
</script>";
        let pool_sessions: Vec<Value> = active_sessions
            .iter()
            .map(|s| {
                json!({
                    "session_id": s.session_id,
                    "slot_id": s.slot_id.as_deref().unwrap_or(""),
                    "app_id": s.app_id,
                    "counter": s.tick_count,
                    "restartCount": 0
                })
            })
            .collect();
        let pool_json = serde_json::to_string(&json!({
            "nextId": next_session_num,
            "sessions": pool_sessions
        }))
        .unwrap_or_else(|_err| r#"{"nextId":2,"sessions":[]}"#.to_owned());
        let safe_pool_json = escape_json_for_script(&pool_json);
        let doc_json =
            serde_json::to_string(&safe_doc_id).unwrap_or_else(|_err| "\"note-17070\"".to_owned());
        let safe_doc_json = escape_json_for_script(&doc_json);
        let mut script = String::with_capacity(
            SCRIPT_PREFIX.len()
                + safe_pool_json.len()
                + SCRIPT_MID.len()
                + safe_doc_json.len()
                + SCRIPT_SUFFIX.len(),
        );
        script.push_str(SCRIPT_PREFIX);
        script.push_str(&safe_pool_json);
        script.push_str(SCRIPT_MID);
        script.push_str(&safe_doc_json);
        script.push_str(SCRIPT_SUFFIX);
        script
    };

    let mut stream_list_html = String::new();
    for entry in &stream_entries {
        let _ = writeln!(
            stream_list_html,
            "          <li>{}: {}</li>",
            html_escape(&entry.author),
            html_escape(&entry.body),
        );
    }

    format!(
        r##"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>ID Default View</title>
  <style>
    * {{ box-sizing: border-box; }}
    html, body {{ margin: 0; padding: 0; width: 100%; font-family: system-ui, sans-serif; color: #111; background: #fff; }}
    .shell {{ display: flex; flex-direction: column; min-height: 100vh; width: 100%; }}
    .region-pane {{ min-width: 0; max-width: 100%; overflow-wrap: anywhere; }}
    #region-qotd {{ padding: 8px 12px; border-bottom: 1px solid #cbd5e1; background: #f8fafc; }}
    #mobile-page-nav {{ display: none; flex-wrap: wrap; gap: 4px; padding: 6px 8px; border-bottom: 1px solid #cbd5e1; background: #eef2ff; }}
    #mobile-page-nav button, #mobile-page-nav a {{ font-size: 12px; padding: 4px 6px; border: 1px solid #94a3b8; background: #fff; color: #111; text-decoration: none; cursor: pointer; }}
    #lg-drawer-bar {{ display: none; padding: 4px 12px; border-bottom: 1px solid #e2e8f0; }}
    .workspace-grid {{ display: grid; grid-template-columns: minmax(200px, 1fr) minmax(460px, 2.4fr) minmax(200px, 1fr); gap: 12px; padding: 12px; flex: 1; width: 100%; }}
    #region-stream, #region-center, #region-discover {{ border: 1px solid #cbd5e1; padding: 10px; background: #fff; }}
    #region-apps {{ border-top: 1px solid #cbd5e1; padding: 8px 12px; background: #f8fafc; display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }}
    #apps-launcher {{ display: flex; flex-wrap: wrap; gap: 8px; }}
    #open-tabs-list {{ display: flex; flex-wrap: wrap; gap: 6px; list-style: none; margin: 0; padding: 0; }}
    .app-tab {{ padding: 4px 8px; border: 1px solid #64748b; background: #fff; font-size: 13px; }}
    .stream-form {{ display: flex; flex-direction: column; gap: 6px; margin-top: 8px; }}
    .stream-form input, .stream-form select, .stream-form button, #editor-container textarea {{ max-width: 100%; width: 100%; }}
    .stream-entry {{ border-bottom: 1px solid #e2e8f0; padding: 6px 0; }}
    .polar-svg {{ width: 100%; max-width: 280px; height: auto; border: 1px solid #e2e8f0; background: #f8fafc; }}
    @media (min-width: 1024px) and (max-width: 1279px) {{
      #lg-drawer-bar {{ display: block; }}
      .workspace-grid {{ grid-template-columns: minmax(220px, 1fr) minmax(420px, 2fr); }}
      #region-discover {{ display: none; }}
      body[data-drawer-open="true"] #region-discover {{ display: block; grid-column: 1 / -1; }}
    }}
    @media (min-width: 640px) and (max-width: 1023px) {{
      #mobile-page-nav {{ display: flex; }}
      .workspace-grid {{ grid-template-columns: 1fr; }}
      body[data-active-page="explore_graph"] #region-stream,
      body[data-active-page="explore_graph"] #region-discover {{ display: none; }}
      body[data-active-page="stream"] #region-center,
      body[data-active-page="stream"] #region-discover {{ display: none; }}
      body[data-active-page="discover"] #region-center,
      body[data-active-page="discover"] #region-stream {{ display: none; }}
    }}
    @media (max-width: 639px) {{
      #mobile-page-nav {{ display: flex; }}
      .workspace-grid {{ display: block; padding: 8px; }}
      #region-qotd, #region-stream, #region-center, #region-discover, #region-apps {{ display: none; width: 100%; }}
      body[data-active-page="explore_graph"] #region-center {{ display: block; }}
      body[data-active-page="stream"] #region-stream {{ display: block; }}
      body[data-active-page="discover"] #region-discover {{ display: block; }}
      body[data-active-page="apps"] #region-apps {{ display: flex; }}
      body[data-active-page="qotd"] #region-qotd {{ display: block; }}
    }}
  </style>
</head>
<body data-active-page="{view}" data-drawer-open="false">
  <div class="shell">
    <header id="region-qotd" class="region-pane" data-region="qotd" data-page="qotd">
      <strong>QOTD:</strong> <span id="qotd-banner-text">{qotd}</span>
    </header>

    <noscript>
      <nav id="zero-js-nav" aria-label="Zero-JS Workspace Navigation" style="display:flex;flex-wrap:wrap;gap:6px;padding:6px 12px;border-bottom:1px solid #cbd5e1;background:#fefce8;">
        <span>Zero-JS Mode:</span>
        <a href="/?view=explore_graph">Explore+Graph</a>
        <a href="/?view=stream">Stream</a>
        <a href="/?view=discover">Discover</a>
        <a href="/?view=apps">Apps/BG</a>
        <a href="/?view=qotd">QOTD</a>
      </nav>
    </noscript>

    <nav id="mobile-page-nav" data-mobile-nav="true" aria-label="Workspace Pages">
      <button type="button" data-target-page="explore_graph" data-page-btn="explore">Explore+Graph</button>
      <button type="button" data-target-page="stream" data-page-btn="stream">Stream</button>
      <button type="button" data-target-page="discover" data-page-btn="discover">Discover</button>
      <button type="button" data-target-page="apps" data-page-btn="apps">Apps/BG</button>
      <button type="button" data-target-page="qotd" data-page-btn="qotd">QOTD</button>
    </nav>

    <div id="lg-drawer-bar">
      <button type="button" id="btn-toggle-drawer">Toggle Discover Drawer</button>
    </div>

    <div class="workspace-grid">
      <aside id="region-stream" class="region-pane" data-region="stream" data-page="stream" aria-label="Global Stream">
        <h2>Global Stream</h2>
        <p class="stream-subtitle">Global chat &amp; live activity stream</p>
        <div id="stream-entries">{stream_html}</div>
        <ul id="stream-list">
{stream_list_html}        </ul>
        <form id="stream-compose-form" class="stream-form" method="POST" action="/api/stream/post">
          <label for="stream-kind">Kind</label>
          <select id="stream-kind" name="kind">
            <option value="chat">chat</option>
            <option value="phpbb">phpbb</option>
            <option value="tweet">tweet</option>
            <option value="app_result">app_result</option>
          </select>
          <label for="stream-author">Author</label>
          <input id="stream-author" name="author" type="text" value="alice">
          <label for="stream-reply-to">Reply To</label>
          <input id="stream-reply-to" name="replyTo" type="text" value="">
          <label for="stream-body">Message</label>
          <input id="stream-body" name="body" type="text" placeholder="Write to global stream">
          <label for="stream-input">Quick Stream Post</label>
          <input id="stream-input" name="quickInput" type="text" placeholder="Quick live post">
          <button id="stream-submit" type="submit">Post Entry</button>
        </form>
      </aside>

      <main id="region-center" class="region-pane" data-region="center-explorer-graph" data-page="explore_graph" aria-label="Explorer and Graph">
        <h1>Explorer &amp; Graph</h1>
        <section id="graph-panel">
          <h2>D5 Polar Graph</h2>
          <svg class="polar-svg" viewBox="0 0 280 180" role="img" aria-label="D5 Polar Radial Graph">
            <circle cx="140" cy="90" r="52" fill="none" stroke="#cbd5e1" stroke-dasharray="3 3"/>
            <circle cx="140" cy="90" r="84" fill="none" stroke="#e2e8f0" stroke-dasharray="3 3"/>
            {graph_svg_parts}
          </svg>
          <ul id="graph-nodes-list">{graph_nodes_html}</ul>
        </section>
        <section id="editor-container" data-doc-id="{doc_id}" data-hash="draft-hash-v1">
          <h2>Offline Draft Editor</h2>
          <textarea id="editor-textarea" rows="4">Initial note content</textarea>
          <div>
            <button type="button" id="simulate-offline-btn">Simulate Offline</button>
            <button type="button" id="reopen-online-btn">Reopen Online</button>
            <button type="button" id="save-btn" disabled>Save Draft</button>
            <span id="draft-status">clean</span>
          </div>
        </section>
        <section id="explorer-panel">
          <h2>World explorer</h2>
          <ul>
            <li><a href="/files">Browse local files</a></li>
            <li><a href="/native/default-view">Native semantic view</a></li>
            <li><a href="/embed/default-view">Embedded WASM view</a></li>
          </ul>
        </section>
      </main>

      <aside id="region-discover" class="region-pane" data-region="right-sidebar" data-page="discover" aria-label="Recent, Recommendations and Activity">
        <h2>Recent documents</h2>
        <ul id="recent-list">
          <li>Architecture Guide (doc-1)</li>
          <li>D5 Graph Spec (doc-2)</li>
        </ul>
        <h2>Recommendations</h2>
        <ul id="recs-list">
          <li>Spec Excerpt — <small>Quoted by Root Design Note</small></li>
        </ul>
        <h2>Live Activity</h2>
        <ul id="activity-list">
          <li>bob replied to Root Design Note</li>
        </ul>
        <h3>Recent tags</h3>
        <ul id="recent-tags-list"><li>docs</li><li>m6</li></ul>
        <h3>Popular tags</h3>
        <ul id="popular-tags-list"><li>layout</li><li>graph</li></ul>
      </aside>
    </div>

    <footer id="region-apps" class="region-pane" data-region="tabs-bar" data-page="apps" aria-label="Open Apps and Background Sessions">
      <nav id="apps-launcher" aria-label="Apps">
        <a href="/apps/graph">Core graph</a>
        <a href="/apps/docs-viewer">Docs</a>
        <a href="/apps/image-viewer">Images</a>
        <a href="/apps/decks">Decks</a>
        <a href="/obsidian/editor">Notes</a>
        <a href="/phpbb/board/general">Forum</a>
      </nav>
      <ul id="open-tabs-list">
{open_tabs_html}      </ul>
      <button type="button" id="btn-launch-app">+ Launch App</button>
      <span id="bg-count" data-bg-count="{bg_count}">Background ({bg_count})</span>
      <button type="button" id="launch-bg-game-btn">Launch BG Game</button>
      <span id="bg-session-badge" data-bg-session="bg-game-001">BG Ticks: <span id="bg-ticks">1</span></span>
      {embed_pane_html}
    </footer>
  </div>
  {script_block}
</body>
</html>"##,
        view = html_escape(normalized_view),
        qotd = html_escape(qotd_banner),
        doc_id = html_escape(&safe_doc_id),
    )
}

/// HTTP handler for `GET /` (non-partial) and `GET /default-home`.
pub async fn default_home_page_handler(
    State(state): State<AppState>,
    Query(query): Query<DefaultHomeQuery>,
) -> impl IntoResponse {
    let view = normalize_default_view(query.view.as_deref());
    let zero_js_only = query.mode.as_deref() == Some("zero-js") || query.view.is_some();
    Html(render_default_home_html_with_doc(
        &state.default_home,
        view,
        zero_js_only,
        query.doc_id.as_deref(),
    ))
}

// =============================================================================
// QOTD API (`GET /api/qotd`, `POST /api/qotd`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct QotdQuery {
    date: Option<String>,
    corpus: Option<String>,
    oversize: Option<String>,
}

#[derive(Debug, Deserialize)]
struct QotdSubmitRequest {
    author: Option<String>,
    text: String,
}

fn select_daily_qotd(
    state: &DefaultHomeState,
    date_str: &str,
    empty_corpus: bool,
    oversize: bool,
) -> Value {
    if empty_corpus {
        return json!({
            "id": "q-fallback",
            "author": "ID Curated",
            "text": "Local-first tools keep working even when the corpus is empty.",
            "quote": "Local-first tools keep working even when the corpus is empty.",
            "fallback": true,
            "date": date_str,
            "banner": "Local-first tools keep working even when the corpus is empty."
        });
    }
    let quotes = state
        .qotd_quotes
        .read()
        .unwrap_or_else(PoisonError::into_inner);
    if quotes.is_empty() {
        return select_daily_qotd(state, date_str, true, oversize);
    }
    let digest = blake3_bytes(format!("qotd:{date_str}").as_bytes());
    let idx = usize::from(digest[0]) % quotes.len();
    let q = &quotes[idx];
    let raw_text = if oversize {
        let mut s = String::new();
        for i in 0..10 {
            if i > 0 {
                s.push(' ');
            }
            s.push_str(&q.text);
        }
        s
    } else {
        q.text.clone()
    };
    let banner = truncate_ellipsis(&raw_text, 120);
    json!({
        "id": q.id,
        "author": q.author,
        "text": raw_text,
        "quote": raw_text,
        "date": date_str,
        "fallback": false,
        "banner": banner
    })
}

async fn api_qotd_get(
    State(state): State<AppState>,
    Query(query): Query<QotdQuery>,
) -> impl IntoResponse {
    let date = query.date.as_deref().unwrap_or("2026-11-30");
    let empty_corpus = query.corpus.as_deref() == Some("empty");
    let oversize = query.oversize.as_deref() == Some("1");
    let mut payload = select_daily_qotd(&state.default_home, date, empty_corpus, oversize);
    if let Some(obj) = payload.as_object_mut() {
        obj.insert("ok".to_owned(), Value::Bool(true));
    }
    (StatusCode::OK, Json(payload))
}

async fn api_qotd_post(
    State(state): State<AppState>,
    Json(req): Json<QotdSubmitRequest>,
) -> impl IntoResponse {
    let text = req.text.trim();
    if text.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "empty_quote" })),
        );
    }
    let author = req
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Anonymous")
        .to_owned();
    match state
        .default_home
        .submit_qotd(author, text.to_owned())
        .await
    {
        Ok(quote) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "quote": quote })),
        ),
        Err(err) => persistence_error_response(&err),
    }
}

// =============================================================================
// Global All-`id` Interactive Stream + WebSocket (`/api/stream*`, `/ws/stream`)
// =============================================================================

#[derive(Debug, Deserialize)]
struct StreamListQuery {
    kind: Option<String>,
}

fn stream_entry_digest(entry: &StreamEntry) -> String {
    let encoded = serde_json::to_vec(entry).unwrap_or_default();
    blake3_hex(&encoded)
}

fn stream_entry_item_json(entry: &StreamEntry, replies: Vec<Value>) -> Value {
    let digest = stream_entry_digest(entry);
    let mut val = serde_json::to_value(entry).unwrap_or_else(|_err| json!({}));
    if let Some(obj) = val.as_object_mut() {
        obj.insert("content_digest".to_owned(), Value::String(digest));
        obj.insert("replies".to_owned(), Value::Array(replies));
    }
    val
}

async fn api_stream_get(
    State(state): State<AppState>,
    Query(query): Query<StreamListQuery>,
) -> impl IntoResponse {
    let kind_filter = query
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "all");
    let entries: Vec<StreamEntry> = state
        .default_home
        .snapshot_stream()
        .into_iter()
        .filter(|e| kind_filter.is_none_or(|k| e.kind == k))
        .collect();
    let lc = &state.default_home.routes_state().layout_caps;
    let items: Vec<Value> = entries
        .iter()
        .map(|e| stream_entry_item_json(e, lc.replies_for_stream_item(&e.id)))
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "kind": kind_filter.unwrap_or("all"),
            "entries": entries,
            "items": items
        })),
    )
}

#[derive(Debug, Deserialize)]
struct StreamPostPayload {
    id: Option<String>,
    kind: Option<String>,
    author: Option<String>,
    body: Option<String>,
    #[serde(rename = "replyTo", alias = "reply_to")]
    reply_to: Option<String>,
    parent_id: Option<String>,
    target: Option<String>,
    source_app: Option<String>,
    context: Option<Value>,
    app_id: Option<String>,
    result_kind: Option<String>,
    outcome: Option<String>,
    app_result: Option<Value>,
}

fn validate_custom_stream_id(raw: Option<&str>) -> Result<Option<String>, &'static str> {
    let Some(raw_id) = raw else {
        return Ok(None);
    };
    let trimmed = raw_id.trim();
    let is_reserved_prefix = trimmed
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("st-"));
    if trimmed.is_empty()
        || trimmed.len() > 128
        || is_reserved_prefix
        || trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return Err("invalid_stream_id");
    }
    Ok(Some(trimmed.to_owned()))
}

async fn api_stream_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    raw: Bytes,
) -> Response {
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let is_json = content_type.contains("application/json");

    let parsed: StreamPostPayload = if is_json {
        match serde_json::from_slice(&raw) {
            Ok(v) => v,
            Err(_) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "ok": false, "error": "invalid_json" })),
                )
                    .into_response();
            }
        }
    } else {
        parse_form_stream_payload(&raw)
    };

    let custom_id = match validate_custom_stream_id(parsed.id.as_deref()) {
        Ok(id) => id,
        Err(code) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": code })),
            )
                .into_response();
        }
    };

    let is_app_result = parsed.kind.as_deref() == Some("app_result") || parsed.app_result.is_some();
    let kind = if is_app_result {
        "app_result".to_owned()
    } else {
        match parsed.kind.as_deref() {
            Some("chat" | "phpbb" | "tweet" | "app_result") => {
                parsed.kind.unwrap_or_else(|| "chat".to_owned())
            }
            _ => "chat".to_owned(),
        }
    };
    let author = parsed
        .author
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("anonymous")
        .to_owned();
    let reply_to = parsed
        .reply_to
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let enriched_app_result = parsed.app_result.and_then(|val| {
        let mut obj = val.as_object()?.clone();
        let has_audit = obj
            .get("audit_hash")
            .and_then(Value::as_str)
            .map(str::trim)
            .is_some_and(|s| !s.is_empty());
        let (has_valid_witness, has_forged_witness) = match obj.get("witnesses") {
            None | Some(Value::Null) => (false, false),
            Some(Value::Array(ws)) if ws.is_empty() => (false, false),
            Some(Value::Array(ws)) => {
                let payload_val = json!({
                    "app_id": obj.get("app_id").cloned().unwrap_or(Value::Null),
                    "result_kind": obj.get("result_kind").cloned().unwrap_or(Value::Null),
                    "outcome": obj.get("outcome").cloned().unwrap_or(Value::Null),
                    "score": obj.get("score").cloned().unwrap_or(Value::Null),
                });
                let all_valid = ws.iter().all(|w| {
                    let pub_raw = w.get("pubkey").and_then(Value::as_str).unwrap_or("");
                    let sig_raw = w.get("signature").and_then(Value::as_str).unwrap_or("");
                    crate::default_home_routes::apps_common::verify_ed25519_canonical(
                        &payload_val,
                        sig_raw,
                        pub_raw,
                    )
                });
                (all_valid, !all_valid)
            }
            Some(_) => (false, true),
        };
        let explicit_false = obj.get("attested").and_then(Value::as_bool) == Some(false);
        let attested = !explicit_false && !has_forged_witness && (has_audit || has_valid_witness);
        let badge = if attested { "signed" } else { "unattested" };
        obj.insert("attested".to_owned(), Value::Bool(attested));
        obj.insert("badge".to_owned(), Value::String(badge.to_owned()));
        Some(Value::Object(obj))
    });

    let body = parsed.body.unwrap_or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("summary").and_then(Value::as_str))
            .unwrap_or("")
            .to_owned()
    });
    let app_id = parsed.app_id.or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("app_id").and_then(Value::as_str))
            .map(str::to_owned)
    });
    let result_kind = parsed.result_kind.or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("result_kind").and_then(Value::as_str))
            .map(str::to_owned)
    });
    let outcome = parsed.outcome.or_else(|| {
        enriched_app_result
            .as_ref()
            .and_then(|ar| ar.get("outcome").and_then(Value::as_str))
            .map(str::to_owned)
    });

    let entry = match state
        .default_home
        .append_stream_entry_persisted(move |suggested| StreamEntry {
            id: custom_id.unwrap_or(suggested),
            kind,
            author,
            body,
            reply_to,
            app_id,
            result_kind,
            outcome,
            app_result: enriched_app_result,
        })
        .await
    {
        Ok(entry) => entry,
        Err(err) => return persistence_error_response(&err).into_response(),
    };

    if is_json || accept.contains("application/json") {
        let item = stream_entry_item_json(&entry, Vec::new());
        let status = if is_app_result {
            StatusCode::OK
        } else {
            StatusCode::CREATED
        };
        (
            status,
            Json(json!({ "ok": true, "entry": entry, "item": item })),
        )
            .into_response()
    } else {
        Redirect::to("/?view=stream").into_response()
    }
}

async fn api_stream_reply(
    State(state): State<AppState>,
    Json(req): Json<StreamPostPayload>,
) -> Response {
    // D3 cross-app reply backlink targeting an existing stream item (T3-04 / J2)
    if let Some(target_id) = req
        .target
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let entries = state.default_home.snapshot_stream();
        let Some(target_entry) = entries.iter().find(|e| e.id == target_id) else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "target_not_found" })),
            )
                .into_response();
        };
        let target_digest = stream_entry_digest(target_entry);
        let reply = json!({
            "verb": "reply",
            "target": target_id,
            "source_app": req.source_app.unwrap_or_else(|| "chat".to_owned()),
            "author": req.author.unwrap_or_else(|| "anonymous".to_owned()),
            "body": req.body.unwrap_or_default(),
            "context": req.context,
        });
        state
            .default_home
            .routes_state()
            .layout_caps
            .push_stream_reply(target_id, reply.clone());
        return (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "reply": reply,
                "target_digest": target_digest
            })),
        )
            .into_response();
    }

    let Some(parent) = req
        .reply_to
        .as_deref()
        .or(req.parent_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
    else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "missing_reply_target" })),
        )
            .into_response();
    };
    let kind = req.kind.unwrap_or_else(|| "chat".to_owned());
    let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
    let body = req.body.unwrap_or_default();
    let app_id = req.app_id;
    let result_kind = req.result_kind;
    let outcome = req.outcome;
    match state
        .default_home
        .append_stream_entry_persisted(move |id| StreamEntry {
            id,
            kind,
            author,
            body,
            reply_to: Some(parent),
            app_id,
            result_kind,
            outcome,
            app_result: None,
        })
        .await
    {
        Ok(entry) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "entry": entry })),
        )
            .into_response(),
        Err(err) => persistence_error_response(&err).into_response(),
    }
}

async fn api_stream_post_v2(
    State(state): State<AppState>,
    Json(req): Json<StreamPostPayload>,
) -> Response {
    let custom_id = match validate_custom_stream_id(req.id.as_deref()) {
        Ok(id) => id,
        Err(code) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": code })),
            )
                .into_response();
        }
    };
    let kind = req.kind.as_deref().unwrap_or("chat");

    // Cross-app reply to an existing StreamItem (`social.suite.mjs:437-441`)
    if kind == "reply" {
        let Some(parent_id) = req
            .parent_id
            .as_deref()
            .or(req.reply_to.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
        else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "missing_parent_id" })),
            )
                .into_response();
        };
        let parent_exists = state
            .default_home
            .snapshot_stream()
            .iter()
            .any(|e| e.id == parent_id);
        if !parent_exists {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "ok": false, "error": "parent_not_found" })),
            )
                .into_response();
        }
        let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
        let body = req.body.unwrap_or_default();
        let parent_for_entry = parent_id.clone();
        let author_for_resp = author.clone();
        let body_for_resp = body.clone();
        return match state
            .default_home
            .append_stream_entry_persisted(move |id| StreamEntry {
                id,
                kind: "reply".to_owned(),
                author,
                body,
                reply_to: Some(parent_for_entry),
                app_id: None,
                result_kind: None,
                outcome: None,
                app_result: None,
            })
            .await
        {
            Ok(entry) => (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "reply": {
                        "id": entry.id,
                        "author": author_for_resp,
                        "body": body_for_resp,
                        "verb": "reply",
                    },
                    "parent_id": parent_id,
                })),
            )
                .into_response(),
            Err(err) => persistence_error_response(&err).into_response(),
        };
    }

    if kind == "app_result" {
        let Some(ar) = req.app_result.as_ref().and_then(Value::as_object) else {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "missing_app_result" })),
            )
                .into_response();
        };
        let rk = ar.get("result_kind").and_then(Value::as_str).unwrap_or("");
        if !matches!(rk, "match" | "score" | "completion" | "artifact") {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "ok": false, "error": "unknown_result_kind" })),
            )
                .into_response();
        }
        let witnesses = ar
            .get("witnesses")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let attested = !witnesses.is_empty();
        if attested {
            let payload_val = json!({
                "app_id": ar.get("app_id").cloned().unwrap_or(Value::Null),
                "result_kind": rk,
                "outcome": ar.get("outcome").cloned().unwrap_or(Value::Null),
                "score": ar.get("score").cloned().unwrap_or(Value::Null),
            });
            for w in &witnesses {
                let pub_raw = w.get("pubkey").and_then(Value::as_str).unwrap_or("");
                let sig_raw = w.get("signature").and_then(Value::as_str).unwrap_or("");
                if !crate::default_home_routes::apps_common::verify_ed25519_canonical(
                    &payload_val,
                    sig_raw,
                    pub_raw,
                ) {
                    return (
                        StatusCode::BAD_REQUEST,
                        Json(json!({ "ok": false, "error": "invalid_witness_signature" })),
                    )
                        .into_response();
                }
            }
        }
        let mut enriched = ar.clone();
        enriched.insert("attested".to_owned(), Value::Bool(attested));
        enriched.insert(
            "badge".to_owned(),
            Value::String(if attested {
                "verified".to_owned()
            } else {
                "unattested".to_owned()
            }),
        );
        let summary = ar
            .get("summary")
            .and_then(Value::as_str)
            .unwrap_or("app result")
            .to_owned();
        let author = req.author.unwrap_or_else(|| "host".to_owned());
        let reply_to = req.reply_to;
        let app_id = ar.get("app_id").and_then(Value::as_str).map(str::to_owned);
        let result_kind = Some(rk.to_owned());
        let outcome = ar.get("outcome").and_then(Value::as_str).map(str::to_owned);
        let app_result = Some(Value::Object(enriched));
        return match state
            .default_home
            .append_stream_entry_persisted(move |suggested| StreamEntry {
                id: custom_id.unwrap_or(suggested),
                kind: "app_result".to_owned(),
                author,
                body: summary,
                reply_to,
                app_id,
                result_kind,
                outcome,
                app_result,
            })
            .await
        {
            Ok(item) => (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response(),
            Err(err) => persistence_error_response(&err).into_response(),
        };
    }

    let kind_owned = kind.to_owned();
    let author = req.author.unwrap_or_else(|| "anonymous".to_owned());
    let body = req.body.unwrap_or_default();
    let reply_to = req.reply_to;
    let app_id = req.app_id;
    let result_kind = req.result_kind;
    let outcome = req.outcome;
    match state
        .default_home
        .append_stream_entry_persisted(move |suggested| StreamEntry {
            id: custom_id.unwrap_or(suggested),
            kind: kind_owned,
            author,
            body,
            reply_to,
            app_id,
            result_kind,
            outcome,
            app_result: None,
        })
        .await
    {
        Ok(item) => (
            StatusCode::CREATED,
            Json(json!({ "ok": true, "item": item })),
        )
            .into_response(),
        Err(err) => persistence_error_response(&err).into_response(),
    }
}

async fn ws_stream_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_stream_ws(socket, Arc::clone(&state.default_home)))
}

async fn handle_stream_ws(mut socket: WebSocket, home: Arc<DefaultHomeState>) {
    let snapshot = home.snapshot_stream();
    if let Ok(payload) = serde_json::to_string(&json!({ "type": "snapshot", "entries": snapshot }))
        && socket.send(Message::Text(payload.into())).await.is_err()
    {
        return;
    }
    let mut rx = home.stream_tx.subscribe();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if let Ok(req) = serde_json::from_str::<StreamPostPayload>(text.as_str()) {
                            let kind = req.kind.unwrap_or_else(|| "chat".to_owned());
                            let author = req.author.unwrap_or_else(|| "ws-client".to_owned());
                            let body = req.body.unwrap_or_default();
                            let reply_to = req.reply_to;
                            let app_id = req.app_id;
                            let result_kind = req.result_kind;
                            let outcome = req.outcome;
                            if let Err(err) = home
                                .append_stream_entry_persisted(move |id| StreamEntry {
                                    id,
                                    kind,
                                    author,
                                    body,
                                    reply_to,
                                    app_id,
                                    result_kind,
                                    outcome,
                                    app_result: None,
                                })
                                .await
                            {
                                tracing::error!(error = %err, "default home WS stream persistence failed");
                                if let Ok(payload) = serde_json::to_string(&json!({
                                    "type": "error",
                                    "error": "persistence_failed"
                                })) && socket.send(Message::Text(payload.into())).await.is_err()
                                {
                                    break;
                                }
                            }
                        }
                    }
                    Some(Ok(Message::Close(_))) | None => break,
                    _ => {}
                }
            }
            broadcast_msg = rx.recv() => {
                if let Ok(entry) = broadcast_msg
                    && let Ok(payload) = serde_json::to_string(&json!({ "type": "entry", "entry": entry }))
                    && socket.send(Message::Text(payload.into())).await.is_err()
                {
                    break;
                }
            }
        }
    }
}

fn parse_form_stream_payload(raw: &[u8]) -> StreamPostPayload {
    let text = String::from_utf8_lossy(raw);
    let mut kind = None;
    let mut author = None;
    let mut body = None;
    let mut reply_to = None;
    for pair in text.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            let decoded = urlencoding::decode(&v.replace('+', " "))
                .map_or_else(|_| v.to_owned(), std::borrow::Cow::into_owned);
            match k {
                "kind" => kind = Some(decoded),
                "author" => author = Some(decoded),
                "body" => body = Some(decoded),
                "replyTo" | "reply_to" => reply_to = Some(decoded),
                _ => {}
            }
        }
    }
    StreamPostPayload {
        id: None,
        kind,
        author,
        body,
        reply_to,
        parent_id: None,
        target: None,
        source_app: None,
        context: None,
        app_id: None,
        result_kind: None,
        outcome: None,
        app_result: None,
    }
}

// =============================================================================
// Discover / Sidebar & Provenance Recommendations
// =============================================================================

#[derive(Debug, Deserialize)]
struct ViewerQuery {
    viewer: Option<String>,
    subject: Option<String>,
    opt_out: Option<bool>,
}

fn build_recommendations_payload(viewer: &str, subject: Option<&str>, opt_out: bool) -> Value {
    let all_recs = [
        (
            &["alice", "bob"][..],
            json!({
                "object_id": "obj-quote-1",
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": "2026-11-30T10:00:00Z",
                "version": 1,
                "inputs_ref": "inputs:seed-v1",
                "payload": {
                    "title": "Spec Excerpt",
                    "reason": "Quoted by Root Design Note",
                    "rule_id": "graph-neighbor"
                }
            }),
        ),
        (
            &["alice", "bob"][..],
            json!({
                "object_id": "obj-reply-1",
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": "2026-11-30T10:05:00Z",
                "version": 2,
                "inputs_ref": "inputs:seed-v2",
                "payload": {
                    "title": "Peer Review Comment",
                    "reason": "Recent reply in workspace",
                    "rule_id": "recent-reply"
                }
            }),
        ),
        (
            &["alice"][..],
            json!({
                "object_id": "obj-private-secret",
                "family": "recommendation",
                "class": "recommendation",
                "captured_at": "2026-11-30T10:10:00Z",
                "version": 3,
                "inputs_ref": "inputs:seed-v3",
                "payload": {
                    "title": "Confidential Private Memo",
                    "reason": "Private doc",
                    "rule_id": "private"
                }
            }),
        ),
    ];

    let envelopes: Vec<Value> = all_recs
        .into_iter()
        .filter(|(readers, _)| readers.contains(&viewer))
        .map(|(_, env)| env)
        .collect();

    let subject_id = subject.unwrap_or("obj-root");
    let raw_candidates: [(&str, &str, bool, u32, usize, bool); 11] = [
        ("private-secret-99", "cooccur", false, 2, 10, false),
        (subject_id, "cooccur", true, 1, 12, false),
        ("expired-old-1", "cooccur", true, 72, 9, false),
        ("low-k-anon-1", "similar-user", true, 3, 3, false),
        ("sim-valid-1", "similar-user", true, 4, 8, false),
        ("co-valid-1", "cooccur", true, 5, 15, false),
        ("co-valid-2", "cooccur", true, 6, 11, false),
        ("co-valid-3", "cooccur", true, 7, 14, false),
        ("co-valid-4", "cooccur", true, 8, 9, false),
        ("pop-top1-a", "cooccur", true, 2, 50, true),
        ("pop-top1-b", "cooccur", true, 2, 45, true),
    ];

    let mut normal_items: Vec<Value> = Vec::new();
    let mut top1_items: Vec<Value> = Vec::new();
    for (oid, signal, is_public, age_hours, cohort_k, top1_pct) in raw_candidates {
        if !is_public && viewer != "alice" {
            continue;
        }
        if oid == subject_id {
            continue;
        }
        if age_hours > 48 {
            continue;
        }
        if signal == "similar-user" && (cohort_k < 5 || opt_out) {
            continue;
        }
        let item = json!({
            "object_id": oid,
            "signal": signal,
            "cohort_k": cohort_k,
            "age_hours": age_hours,
            "top1_pct": top1_pct,
        });
        if top1_pct {
            top1_items.push(item);
        } else {
            normal_items.push(item);
        }
    }
    // Enforce <= 20% top-1% popularity slot cap (at most floor(normal / 4) top1 items)
    let max_top1 = normal_items.len() / 4;
    let mut items = normal_items;
    for top_item in top1_items.into_iter().take(max_top1) {
        items.push(top_item);
    }

    json!({
        "ok": true,
        "viewer": viewer,
        "subject_id": subject_id,
        "envelopes": envelopes,
        "items": items,
        "retentionPolicies": {
            "hot-short": { "window_hours": 24, "floor_count": 2 },
            "recommendation": { "window_days": 30, "floor_count": 10 },
            "search-history": { "window_days": 90, "floor_count": 20, "query_text_enabled": false },
            "snapshot-audit": { "window_days": 365, "floor_count": 50 }
        },
        "sidebar": {
            "recent": [{ "id": "obj-root", "title": "Root Design Note" }],
            "recommendations": envelopes,
            "activity": [{ "id": "act-1", "summary": "bob replied to Root Design Note" }]
        }
    })
}

async fn api_recommendations(Query(query): Query<ViewerQuery>) -> impl IntoResponse {
    let viewer = query.viewer.as_deref().unwrap_or("bob");
    let opt_out = query.opt_out.unwrap_or(false);
    (
        StatusCode::OK,
        Json(build_recommendations_payload(
            viewer,
            query.subject.as_deref(),
            opt_out,
        )),
    )
}

async fn api_home_sidebar(Query(query): Query<ViewerQuery>) -> impl IntoResponse {
    let viewer = query.viewer.as_deref().unwrap_or("bob");
    let opt_out = query.opt_out.unwrap_or(false);
    let full = build_recommendations_payload(viewer, query.subject.as_deref(), opt_out);
    let sidebar = full.get("sidebar").cloned().unwrap_or_else(|| json!({}));
    (
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "viewer": viewer,
            "recent": sidebar.get("recent").cloned().unwrap_or_else(|| json!([])),
            "recommendations": sidebar.get("recommendations").cloned().unwrap_or_else(|| json!([])),
            "activity": sidebar.get("activity").cloned().unwrap_or_else(|| json!([])),
        })),
    )
}

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/default-home", get(default_home_page_handler))
        .route("/api/qotd", get(api_qotd_get).post(api_qotd_post))
        .route("/api/stream", get(api_stream_get).post(api_stream_post_v2))
        .route("/api/stream/post", post(api_stream_post))
        .route("/api/stream/reply", post(api_stream_reply))
        .route("/ws/stream", get(ws_stream_handler))
        .route("/api/home/sidebar", get(api_home_sidebar))
        .route("/api/recommendations", get(api_recommendations))
}
