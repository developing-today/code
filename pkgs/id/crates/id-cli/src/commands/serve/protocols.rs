//! Standalone multi-platform protocol listeners wired into `id serve`:
//!
//! - `roc-html` (`id-platform-html`) — zero-WASM native semantic HTML5 + forms
//! - `roc-gopher` (`id-platform-gopher`) — RFC 1436 Gopher menus & dot-stuffed text
//! - `roc-gemini` (`id-platform-gemini`) — TLS 1.2/1.3 Gemini capsule with TOFU fingerprint
//! - `roc-telnet` (`id-worlds::world_telnet`) — RFC 854/1073/1091 Telnet with `#13929 Q4` gate.

use std::collections::BTreeMap;
#[cfg(any(feature = "sandbox-exec", all(test, feature = "world-state")))]
use std::fs;
#[cfg(feature = "sandbox-exec")]
use std::io::Read as _;
use std::net::{IpAddr, SocketAddr};
#[cfg(feature = "web")]
use std::path::Path;
use std::path::PathBuf;
#[cfg(feature = "web")]
use std::sync::RwLock;
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, ensure};
#[cfg(feature = "world-state")]
use id_platform_gemini::{
    GeminiAppDriver, GeminiRegistry, TlsAcceptor, build_tls_acceptor, generate_self_signed_tls,
    serve_gemini,
};
#[cfg(feature = "world-state")]
use id_platform_gopher::{GopherAppDriver, GopherRegistry, serve_gopher};
#[cfg(feature = "world-state")]
use id_platform_html::{HtmlAppDriver, HtmlPlatformState, serve_html};
use id_worlds::world_telnet::{
    TelnetAppDriver, TelnetSecurityPolicy, format_telnet_view, serve_telnet_sessions,
};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tracing::error;
#[cfg(any(feature = "sandbox-exec", all(test, feature = "world-state")))]
use tracing::warn;

use crate::app_manifest::DiscoveredApp;
#[cfg(feature = "web")]
use crate::app_manifest::{AppCatalog, AppCatalogDelta};

#[cfg(feature = "sandbox-exec")]
use id_worlds::sandbox::{Sandbox, SandboxLimits, WorldInstance};
#[cfg(feature = "sandbox-exec")]
use std::sync::OnceLock;

/// Canonical `[platforms].supported` identifier for standalone zero-WASM HTML.
#[cfg(feature = "world-state")]
pub(super) const PLATFORM_HTML: &str = "roc-html";
/// Canonical `[platforms].supported` identifier for standalone RFC 1436 Gopher.
#[cfg(feature = "world-state")]
pub(super) const PLATFORM_GOPHER: &str = "roc-gopher";
/// Canonical `[platforms].supported` identifier for standalone TLS Gemini.
#[cfg(feature = "world-state")]
pub(super) const PLATFORM_GEMINI: &str = "roc-gemini";
/// Canonical `[platforms].supported` identifier for standalone Telnet.
pub(super) const PLATFORM_TELNET: &str = "roc-telnet";

/// Configuration for optional standalone protocol listeners inside `id serve`.
#[derive(Debug, Clone, Default)]
pub(super) struct ProtocolServeOptions {
    pub(super) html_port: Option<u16>,
    pub(super) gopher_port: Option<u16>,
    pub(super) gemini_port: Option<u16>,
    pub(super) telnet_port: Option<u16>,
    pub(super) telnet_bind: Option<IpAddr>,
    pub(super) telnet_allow_encrypted_overlay: bool,
    pub(super) telnet_line_mode: bool,
    pub(super) telnet_app: Option<String>,
}

/// Optional protocol listener metadata recorded in `.iroh-serve.lock` (`ServeInfo`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ProtocolLockInfo {
    pub(super) html_addr: Option<String>,
    pub(super) gopher_addr: Option<String>,
    pub(super) gemini_addr: Option<String>,
    pub(super) gemini_fingerprint: Option<String>,
    pub(super) telnet_addr: Option<String>,
}

/// Returns `true` iff `app`'s `[platforms].supported` manifest explicitly
/// declares `platform_id`.
pub(super) fn app_supports_platform(app: &DiscoveredApp, platform_id: &str) -> bool {
    app.manifest
        .platforms
        .as_ref()
        .is_some_and(|platforms| platforms.supported.iter().any(|id| id == platform_id))
}

/// Filter discovered apps to those explicitly supporting `platform_id`.
pub(super) fn filter_apps_for_platform<'a>(
    apps: &'a [DiscoveredApp],
    platform_id: &str,
) -> Vec<&'a DiscoveredApp> {
    apps.iter()
        .filter(|app| app_supports_platform(app, platform_id))
        .collect()
}

/// Resolve and confine `<app_dir>/program/<app_id>.wasm` inside the app folder,
/// rejecting symlink escapes and oversized modules.
#[cfg(any(feature = "sandbox-exec", all(test, feature = "world-state")))]
pub(super) fn resolve_program_wasm(app: &DiscoveredApp) -> Option<PathBuf> {
    let canonical_app_dir = fs::canonicalize(&app.path).ok()?;
    let candidate = app
        .path
        .join("program")
        .join(format!("{}.wasm", app.manifest.app.id));
    let canonical_wasm = fs::canonicalize(&candidate).ok()?;
    if !canonical_wasm.starts_with(&canonical_app_dir) {
        warn!(
            app = %app.manifest.app.id,
            candidate = %candidate.display(),
            resolved = %canonical_wasm.display(),
            "refusing program wasm path escaping app directory"
        );
        return None;
    }
    let metadata = fs::metadata(&canonical_wasm).ok()?;
    let max_bytes =
        u64::try_from(id_caps::world_limits::MAX_WORLD_MODULE_BYTES).unwrap_or(u64::MAX);
    if !metadata.is_file() || metadata.len() > max_bytes {
        return None;
    }
    Some(canonical_wasm)
}

fn sanitize_control_chars(raw: &str) -> String {
    raw.chars().filter(|&c| !c.is_control()).collect()
}

/// Shared lazy-compilation template for one discovered app.
#[derive(Debug, Clone)]
struct AppTemplate {
    app_id: String,
    name: String,
    description: String,
    #[cfg(feature = "sandbox-exec")]
    app_dir: PathBuf,
    #[cfg(feature = "sandbox-exec")]
    wasm_path: Option<PathBuf>,
    #[cfg(feature = "sandbox-exec")]
    compiled: Arc<OnceLock<Result<Sandbox, String>>>,
}

impl AppTemplate {
    fn from_discovered(app: &DiscoveredApp) -> Self {
        let clean_name = sanitize_control_chars(&app.manifest.app.name);
        let clean_description = app.manifest.app.description.as_deref().map_or_else(
            || format!("{clean_name} multi-platform app"),
            sanitize_control_chars,
        );
        Self {
            app_id: app.manifest.app.id.clone(),
            name: clean_name,
            description: clean_description,
            #[cfg(feature = "sandbox-exec")]
            app_dir: app.path.clone(),
            #[cfg(feature = "sandbox-exec")]
            wasm_path: resolve_program_wasm(app),
            #[cfg(feature = "sandbox-exec")]
            compiled: Arc::new(OnceLock::new()),
        }
    }

    fn instantiate_driver(&self) -> ServeAppDriver {
        ServeAppDriver {
            template: self.clone(),
            sessions: Mutex::new(ProtocolSessionPool::default()),
        }
    }
}

/// Maximum number of concurrent per-session protocol app instances retained in
/// [`ServeAppDriver`]'s LRU session pool.
const MAX_PROTOCOL_SESSIONS: usize = 128;

/// Fallback session token used when a stateless client omits `/s/<sid>/...`.
const DEFAULT_PROTOCOL_SESSION_ID: &str = "default";

#[derive(Debug, Default)]
struct ProtocolSessionState {
    #[cfg(feature = "sandbox-exec")]
    instance: Option<WorldInstance>,
    last_input: Option<String>,
    last_used_tick: u64,
}

#[derive(Debug, Default)]
struct ProtocolSessionPool {
    sessions: BTreeMap<String, ProtocolSessionState>,
    tick: u64,
}

impl ProtocolSessionPool {
    fn get_or_insert_lru(&mut self, sid: &str) -> &mut ProtocolSessionState {
        self.tick = self.tick.saturating_add(1);
        let tick = self.tick;
        if !self.sessions.contains_key(sid) {
            if self.sessions.len() >= MAX_PROTOCOL_SESSIONS
                && let Some(evict_key) = self
                    .sessions
                    .iter()
                    .min_by_key(|(_, st)| st.last_used_tick)
                    .map(|(k, _)| k.clone())
            {
                self.sessions.remove(&evict_key);
            }
            self.sessions.insert(
                sid.to_owned(),
                ProtocolSessionState {
                    last_used_tick: tick,
                    ..ProtocolSessionState::default()
                },
            );
        }
        let state = self
            .sessions
            .entry(sid.to_owned())
            .or_insert_with(ProtocolSessionState::default);
        state.last_used_tick = tick;
        state
    }
}

fn is_valid_session_id(sid: &str) -> bool {
    !sid.is_empty()
        && sid.len() <= 64
        && sid
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

fn split_session_prefix(raw: &str) -> Result<(String, String), ()> {
    if raw == "/s" {
        return Err(());
    }
    if let Some(rest) = raw.strip_prefix("/s/") {
        let (sid, tail) = match rest.split_once('/') {
            Some((s, t)) => (s, format!("/{t}")),
            None => (rest, "/".to_owned()),
        };
        if is_valid_session_id(sid) {
            return Ok((sid.to_owned(), tail));
        }
        return Err(());
    }
    Ok((DEFAULT_PROTOCOL_SESSION_ID.to_owned(), raw.to_owned()))
}

fn format_protocol_input(path_or_selector: &str, query: &str) -> String {
    if let Some(field) = path_or_selector.strip_prefix("/input/") {
        let field = field.trim_matches('/');
        if !field.is_empty() && field != "input" && field != "cmd" {
            return format!("{field}={query}");
        }
    }
    query.to_owned()
}

/// Stateful protocol driver backed by a bounded per-session LRU pool of lazy
/// Wasmtime `Sandbox` instances (`program/<id>.wasm`) with a deterministic
/// escape-free `semantic/1` JSON fallback.
#[derive(Debug)]
struct ServeAppDriver {
    template: AppTemplate,
    sessions: Mutex<ProtocolSessionPool>,
}

impl ServeAppDriver {
    #[cfg(feature = "world-state")]
    fn from_discovered(app: &DiscoveredApp) -> Self {
        AppTemplate::from_discovered(app).instantiate_driver()
    }

    #[cfg(feature = "sandbox-exec")]
    fn compiled_sandbox_result(&self) -> Result<&Sandbox, String> {
        let Some(wasm_path) = self.template.wasm_path.as_ref() else {
            return Err(format!(
                "missing program/{}.wasm for app '{}'",
                self.template.app_id, self.template.app_id
            ));
        };
        let result = self.template.compiled.get_or_init(|| {
            let canonical_app_dir = fs::canonicalize(&self.template.app_dir).map_err(|err| {
                format!("canonicalize {}: {err}", self.template.app_dir.display())
            })?;
            let canonical_wasm = fs::canonicalize(wasm_path)
                .map_err(|err| format!("canonicalize {}: {err}", wasm_path.display()))?;
            if !canonical_wasm.starts_with(&canonical_app_dir) {
                return Err(format!(
                    "wasm path {} escapes app directory {}",
                    canonical_wasm.display(),
                    canonical_app_dir.display()
                ));
            }
            let max_bytes =
                u64::try_from(id_caps::world_limits::MAX_WORLD_MODULE_BYTES).unwrap_or(u64::MAX);
            let file = fs::File::open(&canonical_wasm)
                .map_err(|err| format!("open {}: {err}", canonical_wasm.display()))?;
            let meta = file
                .metadata()
                .map_err(|err| format!("metadata {}: {err}", canonical_wasm.display()))?;
            if !meta.is_file() {
                return Err(format!(
                    "wasm path {} is not a regular file",
                    canonical_wasm.display()
                ));
            }
            let mut bytes = Vec::new();
            file.take(max_bytes.saturating_add(1))
                .read_to_end(&mut bytes)
                .map_err(|err| format!("read {}: {err}", canonical_wasm.display()))?;
            if bytes.len() > id_caps::world_limits::MAX_WORLD_MODULE_BYTES {
                return Err(format!(
                    "wasm module {} exceeds max {} bytes",
                    canonical_wasm.display(),
                    id_caps::world_limits::MAX_WORLD_MODULE_BYTES
                ));
            }
            Sandbox::compile(&bytes, SandboxLimits::default())
                .map_err(|err| format!("compile {}: {err}", canonical_wasm.display()))
        });
        match result {
            Ok(sandbox) => Ok(sandbox),
            Err(reason) => Err(reason.clone()),
        }
    }

    #[cfg(feature = "sandbox-exec")]
    fn compiled_sandbox(&self) -> Option<&Sandbox> {
        match self.compiled_sandbox_result() {
            Ok(sandbox) => Some(sandbox),
            Err(reason) => {
                warn!(
                    app = %self.template.app_id,
                    %reason,
                    "protocol app wasm compilation failed; using semantic fallback"
                );
                None
            }
        }
    }

    fn current_view(&self) -> String {
        self.current_view_for(DEFAULT_PROTOCOL_SESSION_ID)
    }

    fn current_view_for(&self, sid: &str) -> String {
        #[cfg(feature = "sandbox-exec")]
        if let Some(sandbox) = self.compiled_sandbox() {
            let mut pool = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            let state = pool.get_or_insert_lru(sid);
            if state.instance.is_none() {
                match sandbox.instantiate(1) {
                    Ok(inst) => state.instance = Some(inst),
                    Err(err) => {
                        warn!(
                            app = %self.template.app_id,
                            error = %err,
                            "protocol app wasm instantiation failed; using semantic fallback"
                        );
                    }
                }
            }
            if let Some(inst) = state.instance.as_mut() {
                match inst.view() {
                    Ok(bytes) => {
                        return String::from_utf8(bytes).unwrap_or_else(|err| {
                            String::from_utf8_lossy(err.as_bytes()).into_owned()
                        });
                    }
                    Err(err) => {
                        warn!(
                            app = %self.template.app_id,
                            error = %err,
                            "protocol app wasm view failed; resetting instance"
                        );
                        state.instance = None;
                    }
                }
            }
        }
        self.semantic_fallback_view_for(sid)
    }

    fn apply_input(&self, input: &str) -> String {
        self.apply_input_for(DEFAULT_PROTOCOL_SESSION_ID, input)
    }

    fn apply_input_for(&self, sid: &str, input: &str) -> String {
        let clean = sanitize_control_chars(input);

        #[cfg(feature = "sandbox-exec")]
        if let Some(sandbox) = self.compiled_sandbox() {
            let mut pool = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            let state = pool.get_or_insert_lru(sid);
            if state.instance.is_none() {
                match sandbox.instantiate(1) {
                    Ok(inst) => state.instance = Some(inst),
                    Err(err) => {
                        warn!(
                            app = %self.template.app_id,
                            error = %err,
                            "protocol app wasm instantiation failed on input; using semantic fallback"
                        );
                    }
                }
            }
            if let Some(inst) = state.instance.as_mut() {
                if let Err(err) = inst.update(1, clean.as_bytes()) {
                    warn!(
                        app = %self.template.app_id,
                        error = %err,
                        "protocol app wasm update failed; clearing poisoned instance"
                    );
                    state.instance = None;
                } else {
                    match inst.view() {
                        Ok(bytes) => {
                            state.last_input = Some(clean);
                            return String::from_utf8(bytes).unwrap_or_else(|err| {
                                String::from_utf8_lossy(err.as_bytes()).into_owned()
                            });
                        }
                        Err(err) => {
                            warn!(
                                app = %self.template.app_id,
                                error = %err,
                                "protocol app wasm view after update failed; clearing instance"
                            );
                            state.instance = None;
                        }
                    }
                }
            }
        }

        {
            let mut pool = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            let state = pool.get_or_insert_lru(sid);
            state.last_input = Some(clean);
        }
        self.semantic_fallback_view_for(sid)
    }

    fn semantic_fallback_view_for(&self, sid: &str) -> String {
        let last = {
            let mut pool = self.sessions.lock().unwrap_or_else(PoisonError::into_inner);
            pool.get_or_insert_lru(sid)
                .last_input
                .clone()
                .unwrap_or_else(|| "(none)".to_owned())
        };
        serde_json::json!({
            "kind": "semantic",
            "version": 1,
            "title": self.template.name,
            "root": {
                "kind": "page",
                "attrs": { "title": self.template.name },
                "children": [
                    {
                        "kind": "heading",
                        "attrs": { "level": "1" },
                        "text": self.template.name
                    },
                    {
                        "kind": "text",
                        "text": self.template.description
                    },
                    {
                        "kind": "table",
                        "attrs": { "title": "App State" },
                        "children": [
                            {
                                "kind": "row",
                                "children": [
                                    { "kind": "cell", "attrs": { "kind": "header" }, "text": "App" },
                                    { "kind": "cell", "text": self.template.app_id }
                                ]
                            },
                            {
                                "kind": "row",
                                "children": [
                                    { "kind": "cell", "attrs": { "kind": "header" }, "text": "Last Input" },
                                    { "kind": "cell", "text": last }
                                ]
                            }
                        ]
                    },
                    {
                        "kind": "form",
                        "attrs": {},
                        "children": [
                            {
                                "kind": "field",
                                "attrs": { "name": "input", "label": "Input" }
                            },
                            {
                                "kind": "button",
                                "text": "Send"
                            }
                        ]
                    }
                ]
            },
            "actions": [
                { "id": "next", "action": "next", "label": "Next" }
            ]
        })
        .to_string()
    }
}

#[cfg(feature = "world-state")]
impl HtmlAppDriver for ServeAppDriver {
    fn view(&self) -> String {
        self.current_view()
    }

    fn handle_input(&self, input: &str) -> String {
        self.apply_input(input)
    }
}

#[cfg(feature = "world-state")]
impl GopherAppDriver for ServeAppDriver {
    fn handle_selector(&self, selector: &str, query: Option<&str>) -> String {
        let Ok((sid, sub)) = split_session_prefix(selector) else {
            return self.current_view_for(DEFAULT_PROTOCOL_SESSION_ID);
        };
        if let Some(q) = query.filter(|q| !q.is_empty()) {
            let payload = format_protocol_input(&sub, q);
            return self.apply_input_for(&sid, &payload);
        }
        if sub == "/input" || sub.starts_with("/input/") {
            return self.current_view_for(&sid);
        }
        if sub == "/action" || sub == "/action/" {
            return self.current_view_for(&sid);
        }
        if let Some(act) = sub.strip_prefix("/action/") {
            return self.apply_input_for(&sid, act);
        }
        if !sub.is_empty() && sub != "/" {
            return self.apply_input_for(&sid, sub.trim_start_matches('/'));
        }
        self.current_view_for(&sid)
    }
}

#[cfg(feature = "world-state")]
impl GeminiAppDriver for ServeAppDriver {
    fn handle_path(&self, path: &str, query: Option<&str>) -> String {
        let Ok((sid, sub)) = split_session_prefix(path) else {
            return self.current_view_for(DEFAULT_PROTOCOL_SESSION_ID);
        };
        if let Some(q) = query.filter(|q| !q.is_empty()) {
            let payload = format_protocol_input(&sub, q);
            return self.apply_input_for(&sid, &payload);
        }
        if sub == "/input" || sub.starts_with("/input/") {
            return self.current_view_for(&sid);
        }
        if sub == "/action" || sub == "/action/" {
            return self.current_view_for(&sid);
        }
        if let Some(act) = sub.strip_prefix("/action/") {
            return self.apply_input_for(&sid, act);
        }
        if !sub.is_empty() && sub != "/" {
            return self.apply_input_for(&sid, sub.trim_start_matches('/'));
        }
        self.current_view_for(&sid)
    }
}

/// Per-connection Telnet session driver multiplexed over `"roc-telnet"`-filtered apps.
#[derive(Debug)]
struct TelnetSessionDriver {
    apps: BTreeMap<String, ServeAppDriver>,
    active_app: Mutex<Option<String>>,
    viewport: Mutex<(u16, u16)>,
    ttype: Mutex<Option<String>>,
    line_mode: bool,
}

impl TelnetSessionDriver {
    fn new(
        templates: &BTreeMap<String, AppTemplate>,
        initial_app: Option<String>,
        line_mode: bool,
    ) -> Self {
        let apps: BTreeMap<String, ServeAppDriver> = templates
            .iter()
            .map(|(id, tpl)| (id.clone(), tpl.instantiate_driver()))
            .collect();
        let active = initial_app
            .filter(|id| apps.contains_key(id))
            .or_else(|| apps.keys().next().cloned());
        Self {
            apps,
            active_app: Mutex::new(active),
            viewport: Mutex::new((80, 24)),
            ttype: Mutex::new(None),
            line_mode,
        }
    }

    fn render_app_view(&self, raw_view: &str) -> String {
        format_telnet_view(raw_view, self.line_mode)
            .trim_end_matches(['\r', '\n'])
            .to_owned()
    }
}

impl TelnetAppDriver for TelnetSessionDriver {
    fn init_view(&self) -> String {
        let active = self
            .active_app
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match active.as_deref().and_then(|id| self.apps.get(id)) {
            Some(driver) => {
                let rendered = self.render_app_view(&driver.current_view());
                format!("WELCOME ID-TELNET\n{rendered}")
            }
            None => "WELCOME ID-TELNET\n(no Telnet apps registered; use /apps)".to_owned(),
        }
    }

    fn handle_input(&self, input: &str) -> String {
        let trimmed = input.trim();
        if trimmed == "/apps" {
            if self.apps.is_empty() {
                return "APPS: (none)".to_owned();
            }
            let names: Vec<&str> = self.apps.keys().map(String::as_str).collect();
            return format!("APPS: {}", names.join(", "));
        }
        if let Some(rest) = trimmed.strip_prefix("/use ") {
            let target = rest.trim();
            if let Some(driver) = self.apps.get(target) {
                {
                    let mut guard = self
                        .active_app
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    *guard = Some(target.to_owned());
                }
                let rendered = self.render_app_view(&driver.current_view());
                return format!("ACTIVE: {target}\n{rendered}");
            }
            return format!(
                "ERROR: unknown or unsupported telnet app: {}",
                sanitize_control_chars(target)
            );
        }

        let clean = sanitize_control_chars(trimmed);
        let active = self
            .active_app
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match active.as_deref().and_then(|id| self.apps.get(id)) {
            Some(driver) => {
                let view = self.render_app_view(&driver.apply_input(&clean));
                format!("ECHO:{clean}\n{view}")
            }
            None => format!("ECHO:{clean}"),
        }
    }

    fn on_resize(&self, width: u16, height: u16) -> Option<String> {
        let mut guard = self.viewport.lock().unwrap_or_else(PoisonError::into_inner);
        *guard = (width, height);
        Some(format!("NAWS={width}x{height}"))
    }

    fn on_ttype(&self, ttype: &str) -> Option<String> {
        let clean = sanitize_control_chars(ttype);
        if clean.is_empty() {
            return None;
        }
        let mut guard = self.ttype.lock().unwrap_or_else(PoisonError::into_inner);
        *guard = Some(clean.clone());
        Some(format!("TTYPE={clean}"))
    }
}

#[cfg(feature = "world-state")]
struct BoundHtmlListener {
    listener: TcpListener,
    addr: SocketAddr,
    state: HtmlPlatformState,
    app_count: usize,
}

#[cfg(feature = "world-state")]
struct BoundGopherListener {
    listener: TcpListener,
    addr: SocketAddr,
    registry: GopherRegistry,
    app_count: usize,
}

#[cfg(feature = "world-state")]
struct BoundGeminiListener {
    listener: TcpListener,
    addr: SocketAddr,
    acceptor: TlsAcceptor,
    registry: GeminiRegistry,
    fingerprint: String,
    app_count: usize,
}

struct BoundTelnetListener {
    listener: TcpListener,
    addr: SocketAddr,
    templates: Arc<BTreeMap<String, AppTemplate>>,
    initial_app: Option<String>,
    policy: TelnetSecurityPolicy,
    line_mode: bool,
    app_count: usize,
}

/// Pre-bound standalone protocol listeners ready to publish into `.iroh-serve.lock`
/// and spawn as background tasks.
pub(super) struct BoundProtocolListeners {
    #[cfg(feature = "world-state")]
    html: Option<BoundHtmlListener>,
    #[cfg(feature = "world-state")]
    gopher: Option<BoundGopherListener>,
    #[cfg(feature = "world-state")]
    gemini: Option<BoundGeminiListener>,
    telnet: Option<BoundTelnetListener>,
}

/// Background task handles for spawned standalone protocol listeners.
pub(super) struct ProtocolListenerHandles {
    tasks: Vec<JoinHandle<()>>,
}

impl ProtocolListenerHandles {
    /// Abort and await every running standalone protocol listener task cleanly.
    pub(super) async fn shutdown(self) {
        for task in self.tasks {
            task.abort();
            let _ = task.await;
        }
    }
}

impl BoundProtocolListeners {
    /// Extract lockfile metadata (`ServeInfo` optional fields) for every bound listener.
    pub(super) fn lock_info(&self) -> ProtocolLockInfo {
        #[cfg(feature = "world-state")]
        let (html_addr, gopher_addr, gemini_addr, gemini_fingerprint) = (
            self.html.as_ref().map(|h| h.addr.to_string()),
            self.gopher.as_ref().map(|g| g.addr.to_string()),
            self.gemini.as_ref().map(|g| g.addr.to_string()),
            self.gemini.as_ref().map(|g| g.fingerprint.clone()),
        );
        #[cfg(not(feature = "world-state"))]
        let (html_addr, gopher_addr, gemini_addr, gemini_fingerprint) = (None, None, None, None);
        ProtocolLockInfo {
            html_addr,
            gopher_addr,
            gemini_addr,
            gemini_fingerprint,
            telnet_addr: self.telnet.as_ref().map(|t| t.addr.to_string()),
        }
    }

    /// Return the bound Gemini listener address and lowercase SHA-256 certificate
    /// fingerprint so co-located `id-web` can seed an in-memory TOFU pin.
    #[cfg(feature = "web")]
    pub(super) fn gemini_tofu_pin(&self) -> Option<(SocketAddr, &str)> {
        self.gemini
            .as_ref()
            .map(|g| (g.addr, g.fingerprint.as_str()))
    }

    /// Deterministic human-readable startup lines emitted via `status!`.
    pub(super) fn status_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        #[cfg(feature = "world-state")]
        {
            if let Some(html) = &self.html {
                lines.push(format!(
                    "platform html: http://{} ({} app(s))",
                    html.addr, html.app_count
                ));
            }
            if let Some(gopher) = &self.gopher {
                lines.push(format!(
                    "platform gopher: gopher://{} ({} app(s))",
                    gopher.addr, gopher.app_count
                ));
            }
            if let Some(gemini) = &self.gemini {
                lines.push(format!(
                    "platform gemini: gemini://{} ({} app(s))",
                    gemini.addr, gemini.app_count
                ));
                lines.push(format!(
                    "platform gemini tls sha256: {}",
                    gemini.fingerprint
                ));
            }
        }
        if let Some(telnet) = &self.telnet {
            lines.push(format!(
                "platform telnet: telnet://{} ({} app(s), line_mode={})",
                telnet.addr, telnet.app_count, telnet.line_mode
            ));
        }
        lines
    }

    /// Spawn one background server task per bound listener.
    pub(super) fn spawn(self) -> ProtocolListenerHandles {
        let mut tasks = Vec::new();
        #[cfg(feature = "world-state")]
        {
            if let Some(html) = self.html {
                tasks.push(tokio::spawn(async move {
                    if let Err(err) = serve_html(html.listener, html.state).await {
                        error!("platform html server error: {err}");
                    }
                }));
            }
            if let Some(gopher) = self.gopher {
                tasks.push(tokio::spawn(async move {
                    if let Err(err) = serve_gopher(gopher.listener, gopher.registry).await {
                        error!("platform gopher server error: {err}");
                    }
                }));
            }
            if let Some(gemini) = self.gemini {
                tasks.push(tokio::spawn(async move {
                    if let Err(err) =
                        serve_gemini(gemini.listener, gemini.acceptor, gemini.registry).await
                    {
                        error!("platform gemini server error: {err}");
                    }
                }));
            }
        }
        if let Some(telnet) = self.telnet {
            let templates = telnet.templates;
            let initial_app = telnet.initial_app;
            let line_mode = telnet.line_mode;
            tasks.push(tokio::spawn(async move {
                if let Err(err) = serve_telnet_sessions(
                    telnet.listener,
                    move || -> Box<dyn TelnetAppDriver> {
                        Box::new(TelnetSessionDriver::new(
                            &templates,
                            initial_app.clone(),
                            line_mode,
                        ))
                    },
                    telnet.policy,
                    line_mode,
                )
                .await
                {
                    error!("platform telnet server error: {err}");
                }
            }));
        }
        ProtocolListenerHandles { tasks }
    }
}

/// Validate protocol listener options (including `#13929 Q4` non-loopback
/// plaintext Telnet gate and `--telnet-app` existence) before any socket bind
/// or startup side effect.
pub(super) fn validate_protocol_options(
    opts: &ProtocolServeOptions,
    bind: IpAddr,
    discovered_apps: &[DiscoveredApp],
) -> Result<()> {
    #[cfg(not(feature = "world-state"))]
    {
        if opts.html_port.is_some() {
            anyhow::bail!(
                "standalone html listener (--html-port) requires the 'world-state' feature; \
                 rebuild with '--features world-state'"
            );
        }
        if opts.gopher_port.is_some() {
            anyhow::bail!(
                "standalone gopher listener (--gopher-port) requires the 'world-state' feature; \
                 rebuild with '--features world-state'"
            );
        }
        if opts.gemini_port.is_some() {
            anyhow::bail!(
                "standalone gemini listener (--gemini-port) requires the 'world-state' feature; \
                 rebuild with '--features world-state'"
            );
        }
    }
    if opts.telnet_port.is_some() {
        let telnet_ip = opts.telnet_bind.unwrap_or(bind);
        let policy = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: opts.telnet_allow_encrypted_overlay,
        };
        policy.check_peer(telnet_ip)?;
        if let Some(requested) = &opts.telnet_app {
            let telnet_apps = filter_apps_for_platform(discovered_apps, PLATFORM_TELNET);
            ensure!(
                telnet_apps
                    .iter()
                    .any(|app| app.manifest.app.id == *requested),
                "requested --telnet-app '{requested}' is not a discovered {PLATFORM_TELNET} app"
            );
        }
    }
    Ok(())
}

/// Validate options (including pre-bind `#13929 Q4` Telnet gate and `--telnet-app`)
/// and atomically bind all requested standalone protocol listeners before
/// `.iroh-serve.lock` is published.
pub(super) async fn bind_protocol_listeners(
    opts: &ProtocolServeOptions,
    bind: IpAddr,
    discovered_apps: &[DiscoveredApp],
) -> Result<BoundProtocolListeners> {
    validate_protocol_options(opts, bind, discovered_apps)?;

    let telnet_config = if let Some(port) = opts.telnet_port {
        let telnet_ip = opts.telnet_bind.unwrap_or(bind);
        let policy = TelnetSecurityPolicy {
            allow_encrypted_overlay_plaintext: opts.telnet_allow_encrypted_overlay,
        };
        let telnet_apps = filter_apps_for_platform(discovered_apps, PLATFORM_TELNET);
        Some((port, telnet_ip, policy, telnet_apps))
    } else {
        None
    };

    #[cfg(feature = "world-state")]
    let html = if let Some(port) = opts.html_port {
        let bind_addr = SocketAddr::new(bind, port);
        let listener = TcpListener::bind(bind_addr)
            .await
            .with_context(|| format!("bind standalone html listener on {bind_addr}"))?;
        let addr = listener.local_addr()?;
        let state = HtmlPlatformState::new();
        let apps = filter_apps_for_platform(discovered_apps, PLATFORM_HTML);
        let app_count = apps.len();
        for app in apps {
            state.register(
                app.manifest.app.id.clone(),
                Arc::new(ServeAppDriver::from_discovered(app)),
            );
        }
        Some(BoundHtmlListener {
            listener,
            addr,
            state,
            app_count,
        })
    } else {
        None
    };

    #[cfg(feature = "world-state")]
    let gopher = if let Some(port) = opts.gopher_port {
        let bind_addr = SocketAddr::new(bind, port);
        let listener = TcpListener::bind(bind_addr)
            .await
            .with_context(|| format!("bind standalone gopher listener on {bind_addr}"))?;
        let addr = listener.local_addr()?;
        let registry = GopherRegistry::new();
        let apps = filter_apps_for_platform(discovered_apps, PLATFORM_GOPHER);
        let app_count = apps.len();
        for app in apps {
            registry.register(
                app.manifest.app.id.clone(),
                Arc::new(ServeAppDriver::from_discovered(app)),
            );
        }
        Some(BoundGopherListener {
            listener,
            addr,
            registry,
            app_count,
        })
    } else {
        None
    };

    #[cfg(feature = "world-state")]
    let gemini = if let Some(port) = opts.gemini_port {
        let bind_addr = SocketAddr::new(bind, port);
        let listener = TcpListener::bind(bind_addr)
            .await
            .with_context(|| format!("bind standalone gemini listener on {bind_addr}"))?;
        let addr = listener.local_addr()?;
        let mut sans = vec![
            "localhost".to_owned(),
            "127.0.0.1".to_owned(),
            "::1".to_owned(),
        ];
        let ip_str = addr.ip().to_string();
        if !sans.contains(&ip_str) {
            sans.push(ip_str);
        }
        let tls_id = generate_self_signed_tls(sans)?;
        let acceptor = build_tls_acceptor(&tls_id)?;
        let registry = GeminiRegistry::new();
        let apps = filter_apps_for_platform(discovered_apps, PLATFORM_GEMINI);
        let app_count = apps.len();
        for app in apps {
            registry.register(
                app.manifest.app.id.clone(),
                Arc::new(ServeAppDriver::from_discovered(app)),
            );
        }
        Some(BoundGeminiListener {
            listener,
            addr,
            acceptor,
            registry,
            fingerprint: tls_id.sha256_fingerprint,
            app_count,
        })
    } else {
        None
    };

    let telnet = if let Some((port, telnet_ip, policy, telnet_apps)) = telnet_config {
        let bind_addr = SocketAddr::new(telnet_ip, port);
        let listener = TcpListener::bind(bind_addr)
            .await
            .with_context(|| format!("bind standalone telnet listener on {bind_addr}"))?;
        let addr = listener.local_addr()?;
        policy.check_peer(addr.ip())?;
        let mut templates = BTreeMap::new();
        for app in telnet_apps {
            templates.insert(
                app.manifest.app.id.clone(),
                AppTemplate::from_discovered(app),
            );
        }
        let app_count = templates.len();
        Some(BoundTelnetListener {
            listener,
            addr,
            templates: Arc::new(templates),
            initial_app: opts.telnet_app.clone(),
            policy,
            line_mode: opts.telnet_line_mode,
            app_count,
        })
    } else {
        None
    };

    Ok(BoundProtocolListeners {
        #[cfg(feature = "world-state")]
        html,
        #[cfg(feature = "world-state")]
        gopher,
        #[cfg(feature = "world-state")]
        gemini,
        telnet,
    })
}

/// Resolve the apps directory for `id serve`.
///
/// Honors explicit `--apps-dir` or non-empty `ID_APPS_DIR` fail-closed;
/// otherwise probes `./apps`, `./pkgs/id/apps`, and ancestors of `current_exe`.
pub(super) fn resolve_default_apps_root(explicit: Option<PathBuf>) -> PathBuf {
    if let Some(dir) = explicit {
        return dir;
    }
    if let Some(env_dir) = std::env::var_os("ID_APPS_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(env_dir);
    }
    for cand in [PathBuf::from("apps"), PathBuf::from("pkgs/id/apps")] {
        if cand.is_dir() {
            return cand;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().skip(1).take(5) {
            for sub in ["apps", "pkgs/id/apps"] {
                let cand = ancestor.join(sub);
                if cand.is_dir() {
                    return cand;
                }
            }
        }
    }
    PathBuf::from("apps")
}

#[cfg(feature = "web")]
#[derive(Debug)]
struct NativeAppSlot {
    #[cfg(feature = "sandbox-exec")]
    template: AppTemplate,
    #[cfg(feature = "sandbox-exec")]
    driver: ServeAppDriver,
    platforms: std::collections::BTreeSet<String>,
}

/// One coherent catalog snapshot used by the shared web host executor.
#[cfg(feature = "web")]
#[derive(Debug)]
struct NativeAppSnapshot {
    catalog: AppCatalog,
    apps: BTreeMap<String, NativeAppSlot>,
}

/// Wasmtime-backed [`id_web::default_home::NativeAppExecutor`] wired into
/// `id-web`'s `DefaultHomeState` by `id serve` for `/native/{app}`,
/// `/embed/{app}`, and `/compat/{gopher,gemini}/{app}/*`.
#[cfg(feature = "web")]
#[derive(Debug)]
pub(super) struct ServeNativeAppExecutor {
    snapshot: RwLock<NativeAppSnapshot>,
}

#[cfg(feature = "web")]
impl ServeNativeAppExecutor {
    fn slots_from_discovered(discovered_apps: &[DiscoveredApp]) -> BTreeMap<String, NativeAppSlot> {
        let mut apps = BTreeMap::new();
        for app in discovered_apps {
            let mut platforms = std::collections::BTreeSet::new();
            for plat in [PLATFORM_HTML, PLATFORM_GOPHER, PLATFORM_GEMINI] {
                if app_supports_platform(app, plat) {
                    platforms.insert(plat.to_owned());
                }
            }
            if platforms.is_empty() {
                continue;
            }
            #[cfg(feature = "sandbox-exec")]
            let template = AppTemplate::from_discovered(app);
            #[cfg(feature = "sandbox-exec")]
            let driver = template.instantiate_driver();
            apps.insert(
                app.manifest.app.id.clone(),
                NativeAppSlot {
                    #[cfg(feature = "sandbox-exec")]
                    template,
                    #[cfg(feature = "sandbox-exec")]
                    driver,
                    platforms,
                },
            );
        }
        apps
    }

    pub(super) fn load(apps_root: impl AsRef<Path>) -> Self {
        let catalog = AppCatalog::load(apps_root);
        let apps = Self::slots_from_discovered(&catalog.snapshot().apps);
        Self {
            snapshot: RwLock::new(NativeAppSnapshot { catalog, apps }),
        }
    }

    /// Explicitly refresh the app metadata used by the running web host.
    pub(super) fn reload(&self) -> AppCatalogDelta {
        let mut snapshot = self
            .snapshot
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let delta = snapshot.catalog.reload_with_delta();
        snapshot.apps = Self::slots_from_discovered(&snapshot.catalog.snapshot().apps);
        delta
    }
}

#[cfg(feature = "web")]
impl id_web::default_home::NativeAppExecutor for ServeNativeAppExecutor {
    fn supports_app(&self, app_id: &str, platform_id: &str) -> bool {
        let snapshot = self.snapshot.read().unwrap_or_else(PoisonError::into_inner);
        snapshot
            .apps
            .get(app_id)
            .is_some_and(|slot| slot.platforms.contains(platform_id))
    }

    fn render_view(
        &self,
        app_id: &str,
        platform_id: &str,
    ) -> Option<Result<id_web::default_home::NativeAppView, String>> {
        let snapshot = self.snapshot.read().unwrap_or_else(PoisonError::into_inner);
        let slot = snapshot.apps.get(app_id)?;
        if !slot.platforms.contains(platform_id) {
            return None;
        }
        #[cfg(feature = "sandbox-exec")]
        {
            let sandbox = match slot.driver.compiled_sandbox_result() {
                Ok(sb) => sb,
                Err(err) => return Some(Err(err)),
            };
            let mut pool = slot
                .driver
                .sessions
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let state = pool.get_or_insert_lru(DEFAULT_PROTOCOL_SESSION_ID);
            if state.instance.is_none() {
                match sandbox.instantiate(1) {
                    Ok(inst) => state.instance = Some(inst),
                    Err(err) => return Some(Err(format!("wasmtime instantiate failed: {err}"))),
                }
            }
            let Some(inst) = state.instance.as_mut() else {
                return Some(Err("wasmtime instance unavailable".to_owned()));
            };
            match inst.view() {
                Ok(bytes) => {
                    let raw_view = String::from_utf8(bytes)
                        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned());
                    Some(Ok(id_web::default_home::NativeAppView {
                        app_id: slot.template.app_id.clone(),
                        title: slot.template.name.clone(),
                        raw_view,
                    }))
                }
                Err(err) => Some(Err(format!("wasmtime view failed: {err}"))),
            }
        }
        #[cfg(not(feature = "sandbox-exec"))]
        {
            Some(Err(
                "wasmtime sandbox feature disabled in this build".to_owned()
            ))
        }
    }

    fn apply_input(
        &self,
        app_id: &str,
        platform_id: &str,
        input: &str,
    ) -> Option<Result<id_web::default_home::NativeAppView, String>> {
        let snapshot = self.snapshot.read().unwrap_or_else(PoisonError::into_inner);
        let slot = snapshot.apps.get(app_id)?;
        if !slot.platforms.contains(platform_id) {
            return None;
        }
        #[cfg(feature = "sandbox-exec")]
        {
            let sandbox = match slot.driver.compiled_sandbox_result() {
                Ok(sb) => sb,
                Err(err) => return Some(Err(err)),
            };
            let clean = sanitize_control_chars(input);
            let mut pool = slot
                .driver
                .sessions
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let state = pool.get_or_insert_lru(DEFAULT_PROTOCOL_SESSION_ID);
            if state.instance.is_none() {
                match sandbox.instantiate(1) {
                    Ok(inst) => state.instance = Some(inst),
                    Err(err) => return Some(Err(format!("wasmtime instantiate failed: {err}"))),
                }
            }
            let Some(inst) = state.instance.as_mut() else {
                return Some(Err("wasmtime instance unavailable".to_owned()));
            };
            if let Err(err) = inst.update(1, clean.as_bytes()) {
                return Some(Err(format!("wasmtime update failed: {err}")));
            }
            match inst.view() {
                Ok(bytes) => {
                    let raw_view = String::from_utf8(bytes)
                        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned());
                    Some(Ok(id_web::default_home::NativeAppView {
                        app_id: slot.template.app_id.clone(),
                        title: slot.template.name.clone(),
                        raw_view,
                    }))
                }
                Err(err) => Some(Err(format!("wasmtime view failed: {err}"))),
            }
        }
        #[cfg(not(feature = "sandbox-exec"))]
        {
            let _ = input;
            Some(Err(
                "wasmtime sandbox feature disabled in this build".to_owned()
            ))
        }
    }

    fn render_with_transient_input(
        &self,
        app_id: &str,
        platform_id: &str,
        input: &str,
    ) -> Option<Result<id_web::default_home::NativeAppView, String>> {
        let snapshot = self.snapshot.read().unwrap_or_else(PoisonError::into_inner);
        let slot = snapshot.apps.get(app_id)?;
        if !slot.platforms.contains(platform_id) {
            return None;
        }
        #[cfg(feature = "sandbox-exec")]
        {
            let sandbox = match slot.driver.compiled_sandbox_result() {
                Ok(sb) => sb,
                Err(err) => return Some(Err(err)),
            };
            let clean = sanitize_control_chars(input);
            let mut inst = match sandbox.instantiate(1) {
                Ok(inst) => inst,
                Err(err) => return Some(Err(format!("wasmtime instantiate failed: {err}"))),
            };
            if let Err(err) = inst.update(1, clean.as_bytes()) {
                return Some(Err(format!("wasmtime update failed: {err}")));
            }
            match inst.view() {
                Ok(bytes) => {
                    let raw_view = String::from_utf8(bytes)
                        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned());
                    Some(Ok(id_web::default_home::NativeAppView {
                        app_id: slot.template.app_id.clone(),
                        title: slot.template.name.clone(),
                        raw_view,
                    }))
                }
                Err(err) => Some(Err(format!("wasmtime view failed: {err}"))),
            }
        }
        #[cfg(not(feature = "sandbox-exec"))]
        {
            let _ = input;
            Some(Err(
                "wasmtime sandbox feature disabled in this build".to_owned()
            ))
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use std::net::Ipv4Addr;
    #[cfg(feature = "world-state")]
    use std::path::Path;
    #[cfg(feature = "world-state")]
    use std::time::Duration;

    #[cfg(feature = "world-state")]
    use id_platform_gemini::fetch_gemini_tofu;
    #[cfg(feature = "world-state")]
    use id_worlds::world_telnet::{
        DO, IAC, OPT_NAWS, OPT_TTYPE, SB, SE, TTYPE_IS, TTYPE_SEND, WILL,
    };
    #[cfg(feature = "world-state")]
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[cfg(feature = "world-state")]
    use tokio::net::TcpStream;

    use super::*;
    #[cfg(feature = "world-state")]
    use crate::app_manifest::discover_apps;

    #[cfg(feature = "world-state")]
    async fn http_request(addr: SocketAddr, raw_req: &str) -> String {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw_req.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).await.unwrap();
        String::from_utf8(resp).unwrap()
    }

    #[cfg(feature = "world-state")]
    async fn gopher_request(addr: SocketAddr, selector_line: &str) -> String {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_all(selector_line.as_bytes()).await.unwrap();
        let mut resp = Vec::new();
        stream.read_to_end(&mut resp).await.unwrap();
        String::from_utf8(resp).unwrap()
    }

    #[cfg(feature = "world-state")]
    async fn read_telnet_until(stream: &mut TcpStream, acc: &mut Vec<u8>, needle: &[u8]) {
        let mut buf = [0u8; 1024];
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !acc.windows(needle.len()).any(|w| w == needle) {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            let n = tokio::time::timeout(remaining, stream.read(&mut buf))
                .await
                .expect("timed out waiting for telnet bytes")
                .unwrap();
            assert!(n > 0, "unexpected EOF before {needle:?}");
            acc.extend_from_slice(&buf[..n]);
        }
    }

    #[cfg(feature = "world-state")]
    fn write_synthetic_app(root: &Path, id: &str, platforms_block: Option<&str>) {
        let dir = root.join(id);
        fs::create_dir_all(&dir).unwrap();
        let mut manifest = format!(
            "[app]\nid = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\ndescription = \"Synthetic {id}\"\n\n[interfaces.web]\nmode = \"adapter\"\nroute = \"/{id}\"\n"
        );
        if let Some(block) = platforms_block {
            manifest.push('\n');
            manifest.push_str(block);
        }
        fs::write(dir.join("app.toml"), manifest).unwrap();
    }

    /// Oracle: after an explicit catalog reload, the same executor Arc
    /// installed in a running host accepts exactly the freshly declared
    /// platform set, and the delta is the deterministic ID-sorted diff.
    #[cfg(all(feature = "web", feature = "sandbox-exec"))]
    #[test]
    fn serve_native_app_executor_reload_updates_shared_host_catalog() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("apps");
        write_synthetic_app(
            &apps_dir,
            "stable",
            Some("[platforms]\nsupported = [\"roc-html\"]\n"),
        );
        let executor = Arc::new(ServeNativeAppExecutor::load(&apps_dir));
        let host_executor: Arc<dyn id_web::default_home::NativeAppExecutor> = executor.clone();
        assert!(host_executor.supports_app("stable", PLATFORM_HTML));
        assert!(!host_executor.supports_app("stable", PLATFORM_GOPHER));
        assert!(!host_executor.supports_app("added", PLATFORM_HTML));

        write_synthetic_app(
            &apps_dir,
            "stable",
            Some("[platforms]\nsupported = [\"roc-gopher\"]\n"),
        );
        write_synthetic_app(
            &apps_dir,
            "added",
            Some("[platforms]\nsupported = [\"roc-html\"]\n"),
        );

        let delta = executor.reload();
        assert_eq!(delta.added, vec!["added".to_owned()]);
        assert_eq!(delta.changed, vec!["stable".to_owned()]);
        assert!(delta.removed.is_empty());
        assert!(!host_executor.supports_app("stable", PLATFORM_HTML));
        assert!(host_executor.supports_app("stable", PLATFORM_GOPHER));
        assert!(host_executor.supports_app("added", PLATFORM_HTML));
        assert_eq!(executor.reload(), AppCatalogDelta::default());
    }

    #[cfg(not(feature = "world-state"))]
    #[tokio::test]
    async fn html_gopher_gemini_listeners_refuse_cleanly_without_world_state() {
        for (label, opts) in [
            (
                "html",
                ProtocolServeOptions {
                    html_port: Some(0),
                    ..ProtocolServeOptions::default()
                },
            ),
            (
                "gopher",
                ProtocolServeOptions {
                    gopher_port: Some(0),
                    ..ProtocolServeOptions::default()
                },
            ),
            (
                "gemini",
                ProtocolServeOptions {
                    gemini_port: Some(0),
                    ..ProtocolServeOptions::default()
                },
            ),
        ] {
            let err = bind_protocol_listeners(&opts, IpAddr::V4(Ipv4Addr::LOCALHOST), &[])
                .await
                .err()
                .expect("listener must refuse when world-state feature is disabled");
            let msg = err.to_string();
            assert!(
                msg.contains("world-state"),
                "{label} refusal should mention world-state, got: {msg}"
            );
        }
    }

    #[cfg(feature = "world-state")]
    #[tokio::test]
    async fn manifest_platform_filtering_rejects_unsupported_apps_and_symlink_escapes() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("apps");
        fs::create_dir_all(&apps_dir).unwrap();

        write_synthetic_app(
            &apps_dir,
            "omni",
            Some(
                "[platforms]\nsupported = [\"roc-world\", \"roc-html\", \"roc-gopher\", \"roc-gemini\", \"roc-telnet\"]\n",
            ),
        );
        write_synthetic_app(
            &apps_dir,
            "webonly",
            Some("[platforms]\nsupported = [\"roc-world\", \"roc-html\"]\n"),
        );
        write_synthetic_app(&apps_dir, "legacy", None);

        // Create an outside WASM file and symlink it inside `omni/program/omni.wasm`.
        #[cfg(unix)]
        {
            let outside = tmp.path().join("escaped.wasm");
            fs::write(&outside, b"\0asm\x01\x00\x00\x00").unwrap();
            let program_dir = apps_dir.join("omni").join("program");
            fs::create_dir_all(&program_dir).unwrap();
            std::os::unix::fs::symlink(&outside, program_dir.join("omni.wasm")).unwrap();
        }

        let discovery = discover_apps(&apps_dir);
        assert!(
            discovery.errors.is_empty(),
            "unexpected discovery errors: {:?}",
            discovery.errors
        );
        assert_eq!(discovery.apps.len(), 3);

        let html_ids: Vec<&str> = filter_apps_for_platform(&discovery.apps, PLATFORM_HTML)
            .into_iter()
            .map(|a| a.manifest.app.id.as_str())
            .collect();
        assert_eq!(html_ids, vec!["omni", "webonly"]);
        for platform in [PLATFORM_GOPHER, PLATFORM_GEMINI, PLATFORM_TELNET] {
            let ids: Vec<&str> = filter_apps_for_platform(&discovery.apps, platform)
                .into_iter()
                .map(|a| a.manifest.app.id.as_str())
                .collect();
            assert_eq!(ids, vec!["omni"], "platform={platform}");
        }

        #[cfg(unix)]
        {
            let omni = discovery
                .apps
                .iter()
                .find(|a| a.manifest.app.id == "omni")
                .unwrap();
            assert!(
                resolve_program_wasm(omni).is_none(),
                "symlink escaping app dir must be rejected"
            );
        }

        let opts = ProtocolServeOptions {
            html_port: Some(0),
            gopher_port: Some(0),
            gemini_port: Some(0),
            telnet_port: Some(0),
            telnet_line_mode: true,
            ..ProtocolServeOptions::default()
        };
        let bound =
            bind_protocol_listeners(&opts, IpAddr::V4(Ipv4Addr::LOCALHOST), &discovery.apps)
                .await
                .unwrap();
        let lock = bound.lock_info();
        let html_addr: SocketAddr = lock.html_addr.as_deref().unwrap().parse().unwrap();
        let gopher_addr: SocketAddr = lock.gopher_addr.as_deref().unwrap().parse().unwrap();
        let gemini_addr: SocketAddr = lock.gemini_addr.as_deref().unwrap().parse().unwrap();
        let gemini_fp = lock.gemini_fingerprint.as_deref().unwrap().to_owned();
        let telnet_addr: SocketAddr = lock.telnet_addr.as_deref().unwrap().parse().unwrap();
        let handles = bound.spawn();

        // HTML: webonly -> 200, legacy -> 404.
        let webonly_html = http_request(
            html_addr,
            "GET /native/webonly HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(webonly_html.starts_with("HTTP/1.1 200 OK\r\n"));
        let legacy_html = http_request(
            html_addr,
            "GET /native/legacy HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(legacy_html.starts_with("HTTP/1.1 404 Not Found\r\n"));

        // Gopher: omni -> menu, webonly & legacy -> 3Unknown selector.
        let omni_gopher = gopher_request(gopher_addr, "/apps/omni\r\n").await;
        assert!(omni_gopher.ends_with(".\r\n"));
        assert!(!omni_gopher.starts_with('3'));
        let webonly_gopher = gopher_request(gopher_addr, "/apps/webonly\r\n").await;
        assert!(webonly_gopher.starts_with("3Unknown selector:"));
        let legacy_gopher = gopher_request(gopher_addr, "/apps/legacy\r\n").await;
        assert!(legacy_gopher.starts_with("3Unknown selector:"));

        // Gemini: omni -> 20 text/gemini, webonly & legacy -> 51.
        let (fp, omni_gem) = fetch_gemini_tofu(
            gemini_addr,
            "localhost",
            &format!("gemini://{gemini_addr}/apps/omni"),
        )
        .await
        .unwrap();
        assert_eq!(fp, gemini_fp);
        assert!(
            String::from_utf8(omni_gem)
                .unwrap()
                .starts_with("20 text/gemini\r\n")
        );
        for rejected in ["webonly", "legacy"] {
            let (_, raw) = fetch_gemini_tofu(
                gemini_addr,
                "localhost",
                &format!("gemini://{gemini_addr}/apps/{rejected}"),
            )
            .await
            .unwrap();
            assert!(
                String::from_utf8(raw).unwrap().starts_with("51 "),
                "expected 51 for {rejected}"
            );
        }

        // Telnet: /apps lists only omni; /use webonly fails with ERROR:; semantic/1 view is projected (no raw JSON).
        let mut telnet = TcpStream::connect(telnet_addr).await.unwrap();
        let mut tbuf = Vec::new();
        read_telnet_until(&mut telnet, &mut tbuf, b"WELCOME ID-TELNET\r\n").await;
        read_telnet_until(&mut telnet, &mut tbuf, b"[Action next] Next\r\n").await;
        telnet
            .write_all(b"/apps\r\n/use webonly\r\nhello-omni\r\n/quit\r\n")
            .await
            .unwrap();
        read_telnet_until(&mut telnet, &mut tbuf, b"APPS: omni\r\n").await;
        read_telnet_until(
            &mut telnet,
            &mut tbuf,
            b"ERROR: unknown or unsupported telnet app: webonly\r\n",
        )
        .await;
        read_telnet_until(&mut telnet, &mut tbuf, b"ECHO:hello-omni\r\n").await;
        read_telnet_until(&mut telnet, &mut tbuf, b"Last Input").await;
        let telnet_text = String::from_utf8_lossy(&tbuf);
        assert!(
            telnet_text.contains("Synthetic omni"),
            "expected projected semantic text on Telnet, got: {telnet_text}"
        );
        assert!(
            telnet_text.contains("hello-omni"),
            "expected updated input in projected semantic text, got: {telnet_text}"
        );
        assert!(
            !telnet_text.contains("\"kind\":\"semantic\""),
            "Telnet must not leak raw semantic/1 JSON: {telnet_text}"
        );
        assert!(
            !telnet_text.contains("\"kind\":\"screen\""),
            "Telnet must not leak raw screen/1 JSON: {telnet_text}"
        );

        handles.shutdown().await;
    }

    #[tokio::test]
    async fn telnet_q4_gate_rejects_non_loopback_before_bind_and_allows_overlay_override() {
        let non_local_ip: IpAddr = "203.0.113.10".parse().unwrap();
        let opts_remote = ProtocolServeOptions {
            telnet_port: Some(0),
            telnet_bind: Some(non_local_ip),
            ..ProtocolServeOptions::default()
        };
        let err_remote =
            bind_protocol_listeners(&opts_remote, IpAddr::V4(Ipv4Addr::LOCALHOST), &[])
                .await
                .err()
                .expect("203.0.113.10 must be rejected before bind");
        assert!(
            err_remote.to_string().contains("#13929 Q4 plaintext gate"),
            "unexpected error: {err_remote:#}"
        );

        let opts_unspec = ProtocolServeOptions {
            telnet_port: Some(0),
            telnet_bind: Some(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
            ..ProtocolServeOptions::default()
        };
        let err_unspec =
            bind_protocol_listeners(&opts_unspec, IpAddr::V4(Ipv4Addr::LOCALHOST), &[])
                .await
                .err()
                .expect("0.0.0.0 must be rejected under default policy");
        assert!(err_unspec.to_string().contains("#13929 Q4 plaintext gate"));

        let opts_bad_app = ProtocolServeOptions {
            telnet_port: Some(0),
            telnet_app: Some("does-not-exist".to_owned()),
            ..ProtocolServeOptions::default()
        };
        let err_bad_app =
            bind_protocol_listeners(&opts_bad_app, IpAddr::V4(Ipv4Addr::LOCALHOST), &[])
                .await
                .err()
                .expect("unknown --telnet-app must fail before bind");
        assert!(err_bad_app.to_string().contains("does-not-exist"));

        let opts_overlay = ProtocolServeOptions {
            telnet_port: Some(0),
            telnet_bind: Some(IpAddr::V4(Ipv4Addr::UNSPECIFIED)),
            telnet_allow_encrypted_overlay: true,
            telnet_line_mode: true,
            ..ProtocolServeOptions::default()
        };
        let bound = bind_protocol_listeners(&opts_overlay, IpAddr::V4(Ipv4Addr::LOCALHOST), &[])
            .await
            .expect("overlay opt-in must permit 0.0.0.0 bind");
        let telnet_addr: SocketAddr = bound.lock_info().telnet_addr.unwrap().parse().unwrap();
        assert_ne!(telnet_addr.port(), 0);
        bound.spawn().shutdown().await;
    }

    #[cfg(feature = "world-state")]
    #[tokio::test]
    async fn live_protocol_listeners_serve_real_repo_apps_end_to_end() {
        let apps_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps");
        let discovery = discover_apps(&apps_dir);
        assert!(
            discovery.apps.len() >= 40,
            "expected >= 40 real repo apps in {}, got {} (errors: {:?})",
            apps_dir.display(),
            discovery.apps.len(),
            discovery.errors
        );

        let opts = ProtocolServeOptions {
            html_port: Some(0),
            gopher_port: Some(0),
            gemini_port: Some(0),
            telnet_port: Some(0),
            telnet_line_mode: true,
            telnet_app: Some("tic-tac-toe".to_owned()),
            ..ProtocolServeOptions::default()
        };
        let bound =
            bind_protocol_listeners(&opts, IpAddr::V4(Ipv4Addr::LOCALHOST), &discovery.apps)
                .await
                .unwrap();
        let lock = bound.lock_info();
        let status = bound.status_lines();
        assert_eq!(status.len(), 5, "status lines: {status:?}");
        assert!(
            status
                .iter()
                .any(|l| l.starts_with("platform html: http://"))
        );
        assert!(
            status
                .iter()
                .any(|l| l.starts_with("platform gopher: gopher://"))
        );
        assert!(
            status
                .iter()
                .any(|l| l.starts_with("platform gemini: gemini://"))
        );
        assert!(
            status
                .iter()
                .any(|l| l.starts_with("platform gemini tls sha256: "))
        );
        assert!(
            status
                .iter()
                .any(|l| l.starts_with("platform telnet: telnet://"))
        );

        let html_addr: SocketAddr = lock.html_addr.as_deref().unwrap().parse().unwrap();
        let gopher_addr: SocketAddr = lock.gopher_addr.as_deref().unwrap().parse().unwrap();
        let gemini_addr: SocketAddr = lock.gemini_addr.as_deref().unwrap().parse().unwrap();
        let gemini_fp = lock.gemini_fingerprint.as_deref().unwrap().to_owned();
        let telnet_addr: SocketAddr = lock.telnet_addr.as_deref().unwrap().parse().unwrap();
        assert_eq!(gemini_fp.len(), 64);

        let handles = bound.spawn();

        // 1. HTML: GET /, GET/POST /native/tic-tac-toe (real WASM in sandbox builds!), GET /native/qotd
        let html_index = http_request(
            html_addr,
            "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(html_index.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(html_index.contains("/native/tic-tac-toe"));
        assert!(!html_index.contains("<script"));
        assert!(!html_index.contains("WebAssembly"));

        let ttt_get = http_request(
            html_addr,
            "GET /native/tic-tac-toe HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(ttt_get.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(!ttt_get.contains("<script"));
        assert!(!ttt_get.contains("WebAssembly"));
        #[cfg(feature = "sandbox-exec")]
        assert!(
            ttt_get.contains("---------  plays=0 next=X"),
            "expected live tic-tac-toe WASM init board, got: {ttt_get}"
        );

        let ttt_post1 = http_request(
            html_addr,
            "POST /native/tic-tac-toe HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 7\r\nConnection: close\r\n\r\ninput=0",
        )
        .await;
        assert!(ttt_post1.starts_with("HTTP/1.1 200 OK\r\n"));
        #[cfg(feature = "sandbox-exec")]
        assert!(
            ttt_post1.contains("X--------  plays=1 next=O"),
            "expected live tic-tac-toe WASM move 0, got: {ttt_post1}"
        );
        #[cfg(not(feature = "sandbox-exec"))]
        assert!(ttt_post1.contains('0'));

        let ttt_post2 = http_request(
            html_addr,
            "POST /native/tic-tac-toe HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: 7\r\nConnection: close\r\n\r\ninput=4",
        )
        .await;
        assert!(ttt_post2.starts_with("HTTP/1.1 200 OK\r\n"));
        #[cfg(feature = "sandbox-exec")]
        assert!(
            ttt_post2.contains("X---O----  plays=2 next=X"),
            "expected live tic-tac-toe WASM move 4, got: {ttt_post2}"
        );

        let qotd_get = http_request(
            html_addr,
            "GET /native/qotd HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(qotd_get.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(!qotd_get.contains("<script"));
        assert!(!qotd_get.contains("WebAssembly"));

        // 2. Gopher: root i/0/1/7/h, /search, /doc/1 dot-stuffing, /apps/tic-tac-toe
        let gopher_root = gopher_request(gopher_addr, "\r\n").await;
        assert!(!gopher_root.contains('\x1b'));
        assert!(gopher_root.ends_with("\r\n.\r\n"));
        assert!(gopher_root.contains("1tic-tac-toe\t/apps/tic-tac-toe\t"));
        let root_types: std::collections::BTreeSet<char> = gopher_root
            .strip_suffix(".\r\n")
            .unwrap()
            .split("\r\n")
            .filter_map(|l| l.chars().next())
            .collect();
        for kind in ['i', '0', '1', '7', 'h'] {
            assert!(root_types.contains(&kind), "missing type {kind:?}");
        }

        let gopher_search = gopher_request(gopher_addr, "/search\ttic\r\n").await;
        assert!(gopher_search.ends_with("\r\n.\r\n"));
        assert!(gopher_search.contains("1tic-tac-toe\t/apps/tic-tac-toe\t"));

        let gopher_doc = gopher_request(gopher_addr, "/doc/1\r\n").await;
        assert!(!gopher_doc.contains('\x1b'));
        assert!(gopher_doc.contains("\r\n..leading-dot\r\n"));
        assert!(gopher_doc.contains("\r\n..escaped leading dot\r\n"));
        assert!(gopher_doc.contains("\r\n..dot-stuffed"));
        assert!(gopher_doc.ends_with("\r\n.\r\n"));

        let gopher_ttt = gopher_request(gopher_addr, "/apps/tic-tac-toe\r\n").await;
        assert!(gopher_ttt.ends_with("\r\n.\r\n"));
        assert!(gopher_ttt.contains("7Send Command / Input\t/apps/tic-tac-toe/input\t"));
        #[cfg(feature = "sandbox-exec")]
        assert!(gopher_ttt.contains("---------  plays=0 next=X"));

        // Stateful Gopher E2E with per-session isolation:
        // Session A plays move 0 -> plays=1 next=O, then move 4 -> plays=2 next=X.
        let gopher_a1 =
            gopher_request(gopher_addr, "/apps/tic-tac-toe/s/sess-a/action/0\r\n").await;
        assert!(gopher_a1.ends_with("\r\n.\r\n"));
        assert!(gopher_a1.contains("/apps/tic-tac-toe/s/sess-a/input\t"));
        #[cfg(feature = "sandbox-exec")]
        assert!(
            gopher_a1.contains("X--------  plays=1 next=O"),
            "expected Gopher session A move 0, got: {gopher_a1}"
        );

        let gopher_a2 =
            gopher_request(gopher_addr, "/apps/tic-tac-toe/s/sess-a/input\t4\r\n").await;
        assert!(gopher_a2.ends_with("\r\n.\r\n"));
        #[cfg(feature = "sandbox-exec")]
        assert!(
            gopher_a2.contains("X---O----  plays=2 next=X"),
            "expected Gopher session A move 4, got: {gopher_a2}"
        );

        // Session B must remain isolated at initial state (plays=0).
        let gopher_b0 = gopher_request(gopher_addr, "/apps/tic-tac-toe/s/sess-b\r\n").await;
        assert!(gopher_b0.ends_with("\r\n.\r\n"));
        #[cfg(feature = "sandbox-exec")]
        assert!(
            gopher_b0.contains("---------  plays=0 next=X"),
            "expected isolated Gopher session B plays=0, got: {gopher_b0}"
        );

        // Queryless /input/<name> must NOT mutate state, and named /input/<name>\tval preserves `<name>=<val>`.
        let gopher_queryless =
            gopher_request(gopher_addr, "/apps/tic-tac-toe/s/sess-b/input/title\r\n").await;
        assert!(gopher_queryless.ends_with("\r\n.\r\n"));
        #[cfg(feature = "sandbox-exec")]
        assert!(
            gopher_queryless.contains("---------  plays=0 next=X"),
            "queryless /input/<name> must not mutate session B: {gopher_queryless}"
        );

        let fallback_driver = ServeAppDriver {
            template: AppTemplate {
                app_id: "notes-demo".to_owned(),
                name: "Notes Demo".to_owned(),
                description: "Named field test".to_owned(),
                #[cfg(feature = "sandbox-exec")]
                app_dir: PathBuf::from("."),
                #[cfg(feature = "sandbox-exec")]
                wasm_path: None,
                #[cfg(feature = "sandbox-exec")]
                compiled: Arc::new(OnceLock::new()),
            },
            sessions: Mutex::new(ProtocolSessionPool::default()),
        };
        let queryless_view = fallback_driver.handle_selector("/s/n1/input/title", None);
        assert!(
            queryless_view.contains("(none)"),
            "queryless /input/title must not mutate last_input: {queryless_view}"
        );
        let named_view = fallback_driver.handle_selector("/s/n1/input/title", Some("Hello"));
        assert!(
            named_view.contains("title=Hello"),
            "named /input/title must preserve field name: {named_view}"
        );
        let isolated_view = fallback_driver.handle_selector("/s/n2", None);
        assert!(
            isolated_view.contains("(none)"),
            "separate session n2 must not see n1 input: {isolated_view}"
        );
        // Bounded LRU pool never exceeds MAX_PROTOCOL_SESSIONS.
        for idx in 0..(MAX_PROTOCOL_SESSIONS + 16) {
            let _ = fallback_driver.handle_selector(&format!("/s/lru-{idx}"), None);
        }
        assert_eq!(
            fallback_driver
                .sessions
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .sessions
                .len(),
            MAX_PROTOCOL_SESSIONS
        );

        // 3. Gemini: real TLS TOFU SHA-256 verification, root Gemtext, status routes, apps
        let (fp_root, gem_root_bytes) = fetch_gemini_tofu(
            gemini_addr,
            "localhost",
            &format!("gemini://{gemini_addr}/"),
        )
        .await
        .unwrap();
        assert_eq!(fp_root, gemini_fp);
        let gem_root = String::from_utf8(gem_root_bytes).unwrap();
        assert!(gem_root.starts_with("20 text/gemini\r\n"));
        assert!(gem_root.contains("# id Gemini Platform"));
        assert!(gem_root.contains("## "));
        assert!(gem_root.contains("=> /apps/tic-tac-toe tic-tac-toe"));
        assert!(gem_root.contains("\n* "));
        assert!(gem_root.contains("\n> "));
        assert!(gem_root.contains("\n```"));

        for (path, expected_prefix) in [
            ("/input", "10 "),
            ("/secret", "11 "),
            ("/redirect", "30 "),
            ("/loop", "30 "),
            ("/temp-fail", "40 "),
            ("/missing", "51 "),
            ("/cert-required", "60 "),
            ("/apps/missing", "51 "),
        ] {
            let (fp, bytes) = fetch_gemini_tofu(
                gemini_addr,
                "localhost",
                &format!("gemini://{gemini_addr}{path}"),
            )
            .await
            .unwrap();
            assert_eq!(fp, gemini_fp);
            let text = String::from_utf8(bytes).unwrap();
            assert!(
                text.starts_with(expected_prefix),
                "path {path} expected {expected_prefix:?}, got {text:?}"
            );
            let (_, body) = text.split_once("\r\n").unwrap();
            assert!(body.is_empty(), "non-2x body must be empty for {path}");
        }

        let (fp_app, gem_ttt_bytes) = fetch_gemini_tofu(
            gemini_addr,
            "localhost",
            &format!("gemini://{gemini_addr}/apps/tic-tac-toe"),
        )
        .await
        .unwrap();
        assert_eq!(fp_app, gemini_fp);
        let gem_ttt = String::from_utf8(gem_ttt_bytes).unwrap();
        assert!(gem_ttt.starts_with("20 text/gemini\r\n"));
        #[cfg(feature = "sandbox-exec")]
        assert!(gem_ttt.contains("---------  plays=0 next=X"));

        // 4. Telnet: RFC 1073 NAWS 80x24 + RFC 1091 TTYPE SEND/IS + live tic-tac-toe moves + zero ESC
        let mut telnet = TcpStream::connect(telnet_addr).await.unwrap();
        let mut tbuf = Vec::new();
        read_telnet_until(&mut telnet, &mut tbuf, b"WELCOME ID-TELNET\r\n").await;
        assert!(tbuf.windows(3).any(|w| w == [IAC, DO, OPT_NAWS]));
        assert!(tbuf.windows(3).any(|w| w == [IAC, DO, OPT_TTYPE]));

        telnet
            .write_all(&[
                IAC, WILL, OPT_NAWS, IAC, SB, OPT_NAWS, 0, 80, 0, 24, IAC, SE, IAC, WILL, OPT_TTYPE,
            ])
            .await
            .unwrap();
        read_telnet_until(
            &mut telnet,
            &mut tbuf,
            &[IAC, SB, OPT_TTYPE, TTYPE_SEND, IAC, SE],
        )
        .await;
        read_telnet_until(&mut telnet, &mut tbuf, b"NAWS=80x24\r\n").await;

        let mut ttype_frame = vec![IAC, SB, OPT_TTYPE, TTYPE_IS];
        ttype_frame.extend_from_slice(b"xterm-256color");
        ttype_frame.extend_from_slice(&[IAC, SE]);
        telnet.write_all(&ttype_frame).await.unwrap();
        read_telnet_until(&mut telnet, &mut tbuf, b"TTYPE=xterm-256color\r\n").await;

        telnet.write_all(b"/apps\r\n").await.unwrap();
        read_telnet_until(&mut telnet, &mut tbuf, b"tic-tac-toe").await;

        telnet.write_all(b"/use tic-tac-toe\r\n").await.unwrap();
        read_telnet_until(&mut telnet, &mut tbuf, b"ACTIVE: tic-tac-toe\r\n").await;

        telnet.write_all(b"0\r\n").await.unwrap();
        read_telnet_until(&mut telnet, &mut tbuf, b"ECHO:0\r\n").await;
        #[cfg(feature = "sandbox-exec")]
        read_telnet_until(&mut telnet, &mut tbuf, b"X--------  plays=1 next=O\r\n").await;

        telnet.write_all(b"4\r\n").await.unwrap();
        read_telnet_until(&mut telnet, &mut tbuf, b"ECHO:4\r\n").await;
        #[cfg(feature = "sandbox-exec")]
        read_telnet_until(&mut telnet, &mut tbuf, b"X---O----  plays=2 next=X\r\n").await;

        // Switching to a semantic/1 app (`qotd`) must render projected text, never raw JSON.
        telnet
            .write_all(b"/use qotd\r\nnext\r\n/quit\r\n")
            .await
            .unwrap();
        read_telnet_until(&mut telnet, &mut tbuf, b"ACTIVE: qotd\r\n").await;
        read_telnet_until(&mut telnet, &mut tbuf, b"Quote of the Day").await;
        read_telnet_until(&mut telnet, &mut tbuf, b"ECHO:next\r\n").await;
        let qotd_telnet = String::from_utf8_lossy(&tbuf);
        assert!(
            !qotd_telnet.contains("\"kind\":\"semantic\""),
            "Telnet /use qotd must not leak raw semantic/1 JSON: {qotd_telnet}"
        );
        assert!(
            !qotd_telnet.contains("\"kind\":\"screen\""),
            "Telnet must not leak raw screen/1 JSON: {qotd_telnet}"
        );

        assert!(!tbuf.contains(&0x1b), "line_mode must emit zero ESC bytes");

        handles.shutdown().await;
    }

    #[cfg(feature = "sandbox-exec")]
    #[cfg(feature = "world-state")]
    #[tokio::test]
    async fn standalone_gemini_listener_updates_the_shipped_text_counter_and_records() {
        let tmp = tempfile::tempdir().unwrap();
        let apps_dir = tmp.path().join("apps");
        let app_dir = apps_dir.join("text-counter");
        let program_dir = app_dir.join("program");
        fs::create_dir_all(&program_dir).unwrap();
        fs::write(
            app_dir.join("app.toml"),
            "[app]\nid = \"text-counter\"\nname = \"Text Counter\"\nversion = \"0.1.0\"\n\n[interfaces.web]\nmode = \"adapter\"\nroute = \"/text-counter\"\n\n[program]\nkind = \"roc-world\"\nsource = \"program/\"\n\n[platforms]\nsupported = [\"roc-gemini\"]\n",
        )
        .unwrap();
        let artifact = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/roc-text-counter/text-counter.wasm");
        fs::copy(artifact, program_dir.join("text-counter.wasm")).unwrap();

        let discovery = discover_apps(&apps_dir);
        assert!(
            discovery.errors.is_empty(),
            "counter fixture should be discovered: {:?}",
            discovery.errors
        );
        let app = discovery
            .apps
            .iter()
            .find(|app| app.manifest.app.id == "text-counter")
            .expect("counter fixture is discovered");
        let driver = Arc::new(ServeAppDriver::from_discovered(app));
        let registry = GeminiRegistry::new();
        registry.register("text-counter", driver.clone());

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let tls_id =
            generate_self_signed_tls(vec!["localhost".into(), "127.0.0.1".into()]).unwrap();
        let expected_fingerprint = tls_id.sha256_fingerprint.clone();
        let acceptor = build_tls_acceptor(&tls_id).unwrap();
        let server = tokio::spawn(serve_gemini(listener, acceptor, registry));

        let base_url = format!("gemini://{addr}/apps/text-counter");
        let (initial_fingerprint, initial_bytes) = fetch_gemini_tofu(addr, "localhost", &base_url)
            .await
            .unwrap();
        assert_eq!(initial_fingerprint, expected_fingerprint);
        let initial = String::from_utf8(initial_bytes).unwrap();
        assert!(initial.starts_with("20 text/gemini\r\n"), "got {initial:?}");
        assert!(initial.contains("count=0"), "got {initial:?}");

        let (input_fingerprint, input_bytes) =
            fetch_gemini_tofu(addr, "localhost", &format!("{base_url}/action/inc"))
                .await
                .unwrap();
        assert_eq!(input_fingerprint, expected_fingerprint);
        let after_input = String::from_utf8(input_bytes).unwrap();
        // Oracle: the checked-in guest's view and records both derive from its Roc counter model.
        assert!(
            after_input.starts_with("20 text/gemini\r\n"),
            "got {after_input:?}"
        );
        assert!(after_input.contains("count=1"), "got {after_input:?}");

        let records = driver
            .sessions
            .lock()
            .unwrap()
            .sessions
            .get_mut(DEFAULT_PROTOCOL_SESSION_ID)
            .and_then(|state| state.instance.as_mut())
            .expect("Gemini request instantiated the counter")
            .records()
            .unwrap()
            .expect("counter publishes records");
        assert_eq!(records, br#"{"count":1}"#);

        server.abort();
        let _ = server.await;
    }

    #[test]
    fn telnet_session_driver_projects_semantic_and_screen_surfaces_without_json_leak() {
        let driver = TelnetSessionDriver::new(&BTreeMap::new(), None, true);
        let semantic_json = r#"{"kind":"semantic","version":1,"title":"Quote of the Day","root":{"kind":"page","attrs":{"title":"Quote of the Day"},"children":[{"kind":"text","text":"Keep it simple."}]},"actions":[{"id":"next","action":"next","label":"Next"}]}"#;
        let projected_semantic = driver.render_app_view(semantic_json);
        assert!(projected_semantic.contains("Quote of the Day"));
        assert!(projected_semantic.contains("Keep it simple."));
        assert!(projected_semantic.contains("[Action next] Next"));
        assert!(!projected_semantic.contains("\"kind\":\"semantic\""));

        let screen_json =
            r#"{"kind":"screen","version":1,"width":4,"height":2,"rows":["OK  ","DONE"]}"#;
        let projected_screen = driver.render_app_view(screen_json);
        assert!(projected_screen.contains("OK"));
        assert!(projected_screen.contains("DONE"));
        assert!(!projected_screen.contains("\"kind\":\"screen\""));
    }

    #[cfg(all(feature = "web", feature = "sandbox-exec"))]
    #[test]
    fn serve_native_app_executor_runs_real_wasmtime_apps_and_fails_closed_on_unknown() {
        use id_web::default_home::NativeAppExecutor as _;

        let apps_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("apps");
        let executor = ServeNativeAppExecutor::load(&apps_root);

        assert!(executor.supports_app("sheets", PLATFORM_HTML));
        assert!(executor.supports_app("docs-viewer", PLATFORM_GOPHER));
        assert!(executor.supports_app("docs-viewer", PLATFORM_GEMINI));
        assert!(!executor.supports_app("nonexistent-app", PLATFORM_HTML));
        assert!(
            executor
                .render_view("nonexistent-app", PLATFORM_HTML)
                .is_none()
        );

        // The apps' program/*.wasm files are untracked Roc build artifacts (each program
        // directory's .gitignore carries `*.wasm`); they are built by each program's
        // build.sh under the Roc toolchain, so in a plain cargo-test checkout they are
        // absent and real Wasmtime execution cannot run (code#20604, same class as
        // code#20577 in id-web). Sections whose program artifact is missing are skipped
        // with a note instead of failing, and the executor must fail closed with the
        // missing-program error; where the artifacts are built, every section runs.
        let has_wasm = |app_id: &str| {
            apps_root
                .join(app_id)
                .join("program")
                .join(format!("{app_id}.wasm"))
                .exists()
        };

        if has_wasm("sheets") {
            let sheets_after = executor
                .apply_input("sheets", PLATFORM_HTML, "SET A1 42")
                .expect("sheets discovered")
                .expect("sheets wasmtime exec");
            assert!(sheets_after.raw_view.contains("SET_OK A1=42"));
            assert!(sheets_after.raw_view.contains("92"));
        } else {
            eprintln!(
                "skipping sheets: apps/sheets/program/sheets.wasm not built in this checkout"
            );
            let sheets_err = executor
                .apply_input("sheets", PLATFORM_HTML, "SET A1 42")
                .expect("sheets discovered")
                .expect_err("sheets without its program artifact must fail closed");
            assert!(
                sheets_err.contains("missing program/sheets.wasm"),
                "got {sheets_err:?}"
            );
        }

        if has_wasm("docs-viewer") {
            let docs_next = executor
                .render_with_transient_input("docs-viewer", PLATFORM_GOPHER, "next")
                .expect("docs-viewer discovered")
                .expect("docs-viewer wasmtime exec");
            assert!(docs_next.raw_view.contains("Portable Document Export"));
        } else {
            eprintln!(
                "skipping docs-viewer: apps/docs-viewer/program/docs-viewer.wasm not built in this checkout"
            );
            let docs_err = executor
                .render_with_transient_input("docs-viewer", PLATFORM_GOPHER, "next")
                .expect("docs-viewer discovered")
                .expect_err("docs-viewer without its program artifact must fail closed");
            assert!(
                docs_err.contains("missing program/docs-viewer.wasm"),
                "got {docs_err:?}"
            );
        }
    }

    #[cfg(feature = "world-state")]
    #[test]
    fn malformed_session_prefix_and_empty_action_do_not_mutate_default_session() {
        let driver = ServeAppDriver {
            template: AppTemplate {
                app_id: "notes-demo".to_owned(),
                name: "Notes Demo".to_owned(),
                description: "Session safety test".to_owned(),
                #[cfg(feature = "sandbox-exec")]
                app_dir: PathBuf::from("."),
                #[cfg(feature = "sandbox-exec")]
                wasm_path: None,
                #[cfg(feature = "sandbox-exec")]
                compiled: Arc::new(OnceLock::new()),
            },
            sessions: Mutex::new(ProtocolSessionPool::default()),
        };

        let overlong = format!("/s/{}/action/reset", "a".repeat(65));
        for bad in [
            "/s",
            "/s/",
            "/s//action/0",
            overlong.as_str(),
            "/s/bad!sid/action/0",
            "/action/",
            "/action",
            "/s/valid-sid/action/",
        ] {
            let gopher_view = driver.handle_selector(bad, None);
            assert!(
                gopher_view.contains("(none)"),
                "Gopher path {bad:?} must not mutate session: {gopher_view}"
            );
            let gemini_view = driver.handle_path(bad, None);
            assert!(
                gemini_view.contains("(none)"),
                "Gemini path {bad:?} must not mutate session: {gemini_view}"
            );
        }

        // Even with a query, malformed /s/... must not mutate the shared default session.
        let with_query = driver.handle_selector(&overlong, Some("evil"));
        assert!(
            with_query.contains("(none)"),
            "overlong /s/... with query must not mutate default: {with_query}"
        );

        let default_view = driver.current_view_for(DEFAULT_PROTOCOL_SESSION_ID);
        assert!(
            default_view.contains("(none)"),
            "default session was mutated: {default_view}"
        );
    }
}
