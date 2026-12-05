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
use tokio::sync::Mutex;

#[derive(Clone, Deserialize)]
struct PilotConfig {
    #[serde(rename = "mcpServers")]
    mcp_servers: HashMap<String, UpstreamConfig>,
    pilot: PilotPolicy,
}

#[derive(Clone, Deserialize)]
struct UpstreamConfig {
    url: String,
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
    };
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
    addr: SocketAddr,
    config: String,
    contract: String,
}

fn parse_args(args: Vec<String>) -> Result<Args, String> {
    let mut addr = None;
    let mut config = None;
    let mut contract = None;
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if !matches!(flag, "--addr" | "--config" | "--contract") {
            return Err(format!("unknown argument: {flag}"));
        }
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("missing value for {flag}"))?;
        if value.starts_with('-') {
            return Err(format!("missing value for {flag}"));
        }
        match flag {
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
    let id = match request.get("id") {
        Some(id) => id.clone(),
        None => return StatusCode::ACCEPTED.into_response(),
    };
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
    Json(value).into_response()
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
    upstream: &str,
    method: &str,
    params: Value,
) -> Result<Value, reqwest::Error> {
    ensure_upstream(state, upstream).await?;
    let response = state
        .client
        .post(
            &state
                .config
                .mcp_servers
                .get(upstream)
                .expect("known pilot upstream")
                .url,
        )
        .header("accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", "2026-07-28")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
        .send()
        .await?
        .error_for_status()?;
    let envelope: Value = response.json().await?;
    Ok(envelope.get("result").cloned().unwrap_or_else(|| json!({})))
}

async fn ensure_upstream(state: &AppState, name: &str) -> Result<(), reqwest::Error> {
    let mut initialized = state.initialized.lock().await;
    if initialized.contains(name) {
        return Ok(());
    }
    let url = &state
        .config
        .mcp_servers
        .get(name)
        .expect("known pilot upstream")
        .url;
    let init = state.client.post(url)
        .header("accept", "application/json, text/event-stream")
        .json(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2026-07-28","capabilities":{},"clientInfo":{"name":"mcpx","version":"rust-pilot"}}}))
        .send().await?.error_for_status()?;
    let _: Value = init.json().await?;
    let _ = state
        .client
        .post(url)
        .header("accept", "application/json, text/event-stream")
        .header("MCP-Protocol-Version", "2026-07-28")
        .json(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
        .send()
        .await?
        .error_for_status()?;
    initialized.insert(name.to_string());
    Ok(())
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
        };
        let full = json!({"_meta":{"dev.mcpx/session":"full"}});
        let limited = json!({"_meta":{"dev.mcpx/session":"limited"}});
        assert!(allowed(&state, &full, "fanout"));
        assert!(!allowed(&state, &limited, "fanout"));
        assert!(!allowed(&state, &json!({}), "fanout"));
    }
}
