use std::{
    collections::{HashMap, HashSet},
    env, fs,
    net::SocketAddr,
    sync::Arc,
};

use axum::{
    Json, Router,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
};
use reqwest::Client;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::Mutex,
};

#[derive(Clone, Deserialize)]
struct PilotConfig {
    #[serde(rename = "mcpServers")]
    mcp_servers: HashMap<String, UpstreamConfig>,
    pilot: PilotPolicy,
}

#[derive(Clone, Deserialize)]
struct UpstreamConfig {
    url: Option<String>,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
}

struct StdioUpstream {
    _child: Child,
    input: ChildStdin,
    output: Lines<BufReader<ChildStdout>>,
}

impl StdioUpstream {
    async fn exchange(&mut self, request: &Value) -> Result<Value, String> {
        let mut frame = serde_json::to_vec(request).map_err(|e| e.to_string())?;
        frame.push(b'\n');
        self.input
            .write_all(&frame)
            .await
            .map_err(|e| e.to_string())?;
        self.input.flush().await.map_err(|e| e.to_string())?;
        if request.get("id").is_none() {
            return Ok(Value::Null);
        }
        loop {
            let line = self
                .output
                .next_line()
                .await
                .map_err(|e| e.to_string())?
                .ok_or("stdio upstream EOF")?;
            let value: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
            if value.get("id") == request.get("id") {
                return Ok(value);
            }
        }
    }
}

#[derive(Clone, Deserialize)]
struct PilotPolicy {
    clients: HashMap<String, Vec<String>>,
}

#[derive(Clone)]
struct AppState {
    config: Arc<PilotConfig>,
    contract: Arc<Value>,
    client: Client,
    initialized: Arc<Mutex<HashSet<String>>>,
    stdio: Arc<Mutex<HashMap<String, StdioUpstream>>>,
}

#[tokio::main]
async fn main() {
    let args = match parse_args(env::args().skip(1).collect()) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(2);
        }
    };

    let config_bytes = fs::read(&args.config).expect("read pilot config");
    let config: PilotConfig = serde_json::from_slice(&config_bytes).expect("decode pilot config");
    let contract_bytes = fs::read(&args.contract).expect("read Go protocol contract");
    let contract: Value =
        serde_json::from_slice(&contract_bytes).expect("decode Go protocol contract");
    let state = AppState {
        config: Arc::new(config),
        contract: Arc::new(contract),
        client: Client::builder()
            .pool_max_idle_per_host(64)
            .build()
            .expect("build HTTP client"),
        initialized: Arc::new(Mutex::new(HashSet::new())),
        stdio: Arc::new(Mutex::new(HashMap::new())),
    };
    if args.transport != "http" {
        let stdio_state = state.clone();
        let stdio = tokio::spawn(async move { serve_stdio(stdio_state).await });
        if args.transport == "stdio" {
            stdio.await.expect("stdio task").expect("serve stdio");
            return;
        }
    }
    let app = Router::new()
        .route("/_pilot/health", get(|| async { StatusCode::NO_CONTENT }))
        .route("/mcp", post(handle_mcp))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(args.addr)
        .await
        .expect("bind pilot listener");
    axum::serve(listener, app)
        .await
        .expect("serve pilot listener");
}

struct Args {
    transport: String,
    addr: SocketAddr,
    config: String,
    contract: String,
}

fn parse_args(args: Vec<String>) -> Result<Args, String> {
    let mut transport = "http".to_string();
    let mut addr = None;
    let mut config = None;
    let mut contract = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if !matches!(flag, "--addr" | "--config" | "--contract" | "--transport") {
            return Err(format!("unknown argument: {flag}"));
        }
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("missing value for {flag}"))?;
        if value.starts_with('-') {
            return Err(format!("missing value for {flag}"));
        }
        match flag {
            "--transport" => {
                if !matches!(value.as_str(), "http" | "stdio" | "mixed") {
                    return Err("--transport must be http, stdio or mixed".into());
                }
                transport = value.clone();
            }
            "--addr" => {
                addr = Some(
                    value
                        .parse::<SocketAddr>()
                        .map_err(|_| "invalid --addr".to_string())?,
                )
            }
            "--config" => config = Some(value.clone()),
            "--contract" => contract = Some(value.clone()),
            _ => unreachable!(),
        }
        i += 2;
    }
    Ok(Args {
        transport,
        addr: addr.ok_or_else(|| {
            "usage: mcpx-rust-pilot --addr ADDR --config PATH --contract PATH".to_string()
        })?,
        config: config.ok_or_else(|| {
            "usage: mcpx-rust-pilot --addr ADDR --config PATH --contract PATH".to_string()
        })?,
        contract: contract.ok_or_else(|| {
            "usage: mcpx-rust-pilot --addr ADDR --config PATH --contract PATH".to_string()
        })?,
    })
}

async fn handle_mcp(State(state): State<AppState>, Json(request): Json<Value>) -> Response {
    match dispatch(&state, request).await {
        Some(value) => Json(value).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

// One daemon, many logical clients: concurrent requests, one atomic frame writer.
async fn serve_stdio(state: AppState) -> Result<(), String> {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let output = Arc::new(Mutex::new(tokio::io::stdout()));
    let mut tasks = tokio::task::JoinSet::new();
    while let Some(line) = lines.next_line().await.map_err(|e| e.to_string())? {
        let request: Value = serde_json::from_str(&line).map_err(|e| e.to_string())?;
        let state = state.clone();
        let output = output.clone();
        tasks.spawn(async move {
            if let Some(value) = dispatch(&state, request).await {
                let mut frame = serde_json::to_vec(&value).expect("encode frame");
                frame.push(b'\n');
                let mut output = output.lock().await;
                output.write_all(&frame).await.expect("write frame");
                output.flush().await.expect("flush frame");
            }
        });
        while tasks.try_join_next().is_some() {}
    }
    while tasks.join_next().await.is_some() {}
    Ok(())
}

async fn dispatch(state: &AppState, request: Value) -> Option<Value> {
    let id = request.get("id")?.clone();
    let method = request.get("method").and_then(Value::as_str).unwrap_or("");
    let params = request.get("params").cloned().unwrap_or_else(|| json!({}));
    let value = match method {
        "initialize" => response_from_contract(&state, "initialize", id.clone()),
        "tools/list" => response_from_contract(&state, "tools", id.clone()),
        "resources/list" => response_from_contract(&state, "resources", id.clone()),
        "prompts/list" => response_from_contract(&state, "prompts", id.clone()),
        "tools/call" => match call_tool(&state, &params).await {
            Ok(value) => modern_success(id.clone(), value),
            Err(error) => modern_success(
                id.clone(),
                json!({"content":[{"type":"text","text":error}],"isError":true}),
            ),
        },
        "resources/read" => match read_resource(&state, &params).await {
            Ok(value) => modern_success(id.clone(), value),
            Err(error) => failure(id.clone(), -32603, error),
        },
        "prompts/get" => match get_prompt(&state, &params).await {
            Ok(value) => modern_success(id.clone(), value),
            Err(error) => failure(id.clone(), -32603, error),
        },
        "ping" => modern_success(id.clone(), json!({})),
        other => failure(id.clone(), -32601, format!("no method {other}")),
    };
    Some(value)
}

// modern_success mirrors the Go reference's 2026-07-28 result envelope:
// resultType is mandatory on every result, and every result carries
// _meta with serverInfo.
fn modern_success(id: Value, mut result: Value) -> Value {
    if let Some(object) = result.as_object_mut() {
        object.insert("resultType".into(), json!("complete"));
        object.insert(
            "_meta".into(),
            json!({"io.modelcontextprotocol/serverInfo":{"name":"mcpx","version":"rust-pilot"}}),
        );
    }
    success(id, result)
}

fn response_from_contract(state: &AppState, key: &str, id: Value) -> Value {
    let result = state
        .contract
        .get(key)
        .and_then(|envelope| envelope.get("result"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    success(id, result)
}

fn success(id: Value, result: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":result})
}

fn failure(id: Value, code: i64, message: String) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message,"data":{"mcpx":{"origin":"local"}}}})
}

fn client_id(params: &Value) -> &str {
    params
        .get("_meta")
        .and_then(|meta| {
            meta.get("dev.mcpx/session")
                .or_else(|| meta.get("ai.opencode/sessionID"))
        })
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn allowed(state: &AppState, params: &Value, operation: &str) -> bool {
    state
        .config
        .pilot
        .clients
        .get(client_id(params))
        .is_some_and(|tools| tools.iter().any(|tool| tool == operation))
}

async fn call_tool(state: &AppState, params: &Value) -> Result<Value, String> {
    if params.get("name").and_then(Value::as_str) != Some("mcpx_call") {
        return Err("unknown tool".into());
    }
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let namespace = args.get("namespace").and_then(Value::as_str).unwrap_or("");
    let tool = args.get("tool").and_then(Value::as_str).unwrap_or("");
    if namespace != "stub" || tool.is_empty() {
        return Err("namespace and tool are required".into());
    }
    if !allowed(state, params, tool) {
        return Err(format!("policy denied {tool:?}"));
    }
    let tool_args = args.get("arguments").cloned().unwrap_or_else(|| json!({}));
    match tool {
        "fanout" => {
            let left_args = tool_args.clone();
            let left = upstream(
                state,
                "alpha",
                "tools/call",
                json!({"name":"alpha","arguments":left_args}),
            );
            let right = upstream(
                state,
                "beta",
                "tools/call",
                json!({"name":"beta","arguments":tool_args}),
            );
            let (left, right) =
                tokio::try_join!(left, right).map_err(|_| "fanout upstream failed".to_string())?;
            let mut joined = Map::new();
            joined.insert("alpha".into(), left);
            joined.insert("beta".into(), right);
            let text = serde_json::to_string(&joined)
                .map_err(|_| "fanout aggregate failed".to_string())?;
            let inner = json!({"content":[{"type":"text","text":text}]});
            let text = serde_json::to_string(&inner)
                .map_err(|_| "fanout aggregate serialization failed".to_string())?;
            Ok(json!({"content":[{"type":"text","text":text}]}))
        }
        name => {
            let result = upstream(
                state,
                "stub",
                "tools/call",
                json!({"name":name,"arguments":tool_args}),
            )
            .await
            .map_err(|_| "stub upstream request failed".to_string())?;
            // The Go reference's `mcpx_call` tool returns serialized
            // upstream JSON as MCP text content; match that aggregation
            // boundary rather than exposing the upstream object directly.
            let text = serde_json::to_string(&result)
                .map_err(|_| "stub upstream result serialization failed".to_string())?;
            Ok(json!({"content":[{"type":"text","text":text}]}))
        }
    }
}

async fn read_resource(state: &AppState, params: &Value) -> Result<Value, String> {
    if !allowed(state, params, "resource") {
        return Err("policy denied resource".into());
    }
    let mut result = upstream(state, "stub", "resources/read", params.clone())
        .await
        .map_err(|_| "stub upstream request failed".to_string())?;
    // The Go reference marks a resource read private with no cache ttl;
    // mirror its cache contract so responses compare equal.
    if let Some(object) = result.as_object_mut() {
        object.insert("cacheScope".into(), json!("private"));
        object.insert("ttlMs".into(), json!(0));
    }
    Ok(result)
}

async fn get_prompt(state: &AppState, params: &Value) -> Result<Value, String> {
    if !allowed(state, params, "prompt") {
        return Err("policy denied prompt".into());
    }
    let result = upstream(state, "stub", "prompts/get", params.clone())
        .await
        .map_err(|_| "stub upstream request failed".to_string())?;
    // The Go reference returns the upstream prompt as serialized JSON in
    // a single text message; mirror that aggregation boundary.
    let text =
        serde_json::to_string(&result).map_err(|_| "prompt serialization failed".to_string())?;
    Ok(json!({"messages":[{"role":"user","content":{"type":"text","text":text}}]}))
}

async fn upstream(
    state: &AppState,
    name: &str,
    method: &str,
    params: Value,
) -> Result<Value, String> {
    tokio::time::timeout(Duration::from_secs(30), async {
        let config = state.config.mcp_servers.get(name).ok_or("unknown upstream")?;
        let request = json!({"jsonrpc":"2.0","id":1,"method":method,"params":params});
        let init = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"mcpx","version":"rust-pilot"}}});
        let notification = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        let envelope = if let Some(url) = &config.url {
            let mut initialized = state.initialized.lock().await;
            if !initialized.contains(name) {
                http_exchange(state, url, &init).await?;
                http_exchange(state, url, &notification).await?;
                initialized.insert(name.to_owned());
            }
            drop(initialized);
            http_exchange(state, url, &request).await?
        } else {
            let mut upstreams = state.stdio.lock().await;
            if !upstreams.contains_key(name) {
                let mut child = Command::new(config.command.as_ref().ok_or("missing command")?)
                    .args(&config.args).stdin(Stdio::piped()).stdout(Stdio::piped())
                    .stderr(Stdio::inherit()).kill_on_drop(true).spawn().map_err(|e| e.to_string())?;
                let mut upstream = StdioUpstream {
                    input: child.stdin.take().ok_or("missing stdin")?,
                    output: BufReader::new(child.stdout.take().ok_or("missing stdout")?).lines(),
                    _child: child,
                };
                upstream.exchange(&init).await?;
                upstream.exchange(&notification).await?;
                upstreams.insert(name.to_owned(), upstream);
            }
            upstreams.get_mut(name).expect("inserted upstream").exchange(&request).await?
        };
        if envelope.get("error").is_some() {
            return Err("upstream JSON-RPC error".into());
        }
        envelope.get("result").cloned().ok_or("missing upstream result".into())
    }).await.map_err(|_| "upstream timeout".to_string())?
}

async fn http_exchange(state: &AppState, url: &str, request: &Value) -> Result<Value, String> {
    let response = state
        .client
        .post(url)
        .header("accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", "2025-11-25")
        .json(request)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    if request.get("id").is_none() {
        return Ok(Value::Null);
    }
    response.json().await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_are_strict_before_startup() {
        assert!(
            parse_args(vec![
                "--addr".into(),
                "127.0.0.1:1".into(),
                "--config".into(),
                "c".into(),
                "--contract".into(),
                "k".into()
            ])
            .is_ok()
        );
        assert!(parse_args(vec!["--addr=127.0.0.1:1".into()]).is_err());
        assert!(
            parse_args(vec![
                "--addr".into(),
                "127.0.0.1:1".into(),
                "--config".into(),
                "c".into(),
                "--contract".into(),
                "k".into(),
                "--unknown".into()
            ])
            .is_err()
        );
    }

    #[test]
    fn policy_is_client_scoped_and_defaults_to_deny() {
        let state = AppState {
            config: Arc::new(PilotConfig {
                mcp_servers: HashMap::new(),
                pilot: PilotPolicy {
                    clients: HashMap::from([
                        ("full".into(), vec!["fanout".into()]),
                        ("limited".into(), vec!["echo".into()]),
                    ]),
                },
            }),
            contract: Arc::new(json!({})),
            client: Client::new(),
            initialized: Arc::new(Mutex::new(HashSet::new())),
            stdio: Arc::new(Mutex::new(HashMap::new())),
        };
        let full = json!({"_meta":{"dev.mcpx/session":"full"}});
        let limited = json!({"_meta":{"dev.mcpx/session":"limited"}});
        assert!(allowed(&state, &full, "fanout"));
        assert!(!allowed(&state, &limited, "fanout"));
        assert!(!allowed(&state, &json!({}), "fanout"));
    }
}
