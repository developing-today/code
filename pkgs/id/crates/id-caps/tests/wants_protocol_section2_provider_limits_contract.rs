//! Contract tests locking the 22 provider-specific enforced limit constants in
//! `id_caps::{http_request, http_fetch_url, portal, ws_connect}` and their
//! `PRODUCTION_CATALOG_ENTRIES` manifest bounds against `WANTS_PROTOCOL.md`
//! `## 2. Enforced Limits`.
//!
//! `WANTS_PROTOCOL.md` `## 2.2 Provider-Specific Limits` currently documents
//! `chat.history`, `schedule.*`, `kv.*`, `blob.*`, `http.fetch`, `notify`,
//! `records.read`, `device.info`, `client.file.read`, and `client.notify`, but
//! omits the provider-specific limits for `http.request`, `http.fetch` sources,
//! `portal.*`, and `ws.connect` / `net.*`. These tests pin the authoritative
//! code values and catalog manifest bounds so spec updates stay locked to code.
//!
//! Refs #534, #838, #1068, #21547.

use std::fmt::Debug;

use id_caps::http_fetch_url::MAX_HTTP_FETCH_SOURCES;
use id_caps::http_request::{
    MAX_HOST_HEADER_BINDINGS, MAX_HTTP_REQUEST_BODY_BYTES, MAX_HTTP_REQUEST_HEADERS,
    MAX_HTTP_REQUEST_HEADER_VALUE_BYTES, MAX_HTTP_REQUEST_RESPONSE_BYTES,
    MAX_HTTP_RESPONSE_HEADERS, MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES, MAX_SECRET_NAME_BYTES,
};
use id_caps::portal::{MAX_PORTAL_MESSAGE_BYTES, PORTAL_RATE_LIMIT, PORTAL_RATE_WINDOW_MS};
use id_caps::world_caps::{
    MAX_ARGS_BYTES, MAX_HTTP_FETCH_RESPONSE_BYTES, MAX_HTTP_FETCH_URL_BYTES,
    PRODUCTION_CATALOG_ENTRIES, ProviderBound, ProviderManifest,
};
use id_caps::ws_connect::{
    DEFAULT_WS_CLIENT_MESSAGE_BYTES, DEFAULT_WS_IDLE_TIMEOUT_MS, MAX_NET_READ_CHUNK_BYTES,
    MAX_NET_SEND_BYTES, MAX_OUTBOUND_SOCKETS_PER_WORLD, MAX_WS_CLIENT_MESSAGE_BYTES,
    MAX_WS_CONNECT_PROTOCOLS, MAX_WS_IDLE_TIMEOUT_MS, MAX_WS_PROTOCOL_BYTES,
    MIN_WS_IDLE_TIMEOUT_MS,
};

fn check_eq<T: PartialEq + Debug>(actual: &T, expected: &T, context: &str) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!("{context}: expected {expected:?}, got {actual:?}"))
    }
}

fn find_manifest(name: &str) -> Result<&'static ProviderManifest, String> {
    PRODUCTION_CATALOG_ENTRIES
        .iter()
        .find(|entry| entry.name == name)
        .ok_or_else(|| format!("missing PRODUCTION_CATALOG_ENTRIES manifest for {name}"))
}

#[test]
fn http_request_and_fetch_source_limits_match_authoritative_code() -> Result<(), String> {
    check_eq(
        &MAX_HTTP_REQUEST_HEADERS,
        &16usize,
        "MAX_HTTP_REQUEST_HEADERS",
    )?;
    check_eq(
        &MAX_HTTP_REQUEST_HEADER_VALUE_BYTES,
        &1_024usize,
        "MAX_HTTP_REQUEST_HEADER_VALUE_BYTES",
    )?;
    check_eq(
        &MAX_HTTP_REQUEST_BODY_BYTES,
        &(MAX_ARGS_BYTES / 2),
        "MAX_HTTP_REQUEST_BODY_BYTES must equal MAX_ARGS_BYTES / 2 (4096)",
    )?;
    check_eq(
        &MAX_HTTP_REQUEST_BODY_BYTES,
        &4_096usize,
        "MAX_HTTP_REQUEST_BODY_BYTES",
    )?;
    check_eq(
        &MAX_HTTP_REQUEST_RESPONSE_BYTES,
        &MAX_HTTP_FETCH_RESPONSE_BYTES,
        "MAX_HTTP_REQUEST_RESPONSE_BYTES must match MAX_HTTP_FETCH_RESPONSE_BYTES (32768)",
    )?;
    check_eq(
        &MAX_HTTP_REQUEST_RESPONSE_BYTES,
        &32_768usize,
        "MAX_HTTP_REQUEST_RESPONSE_BYTES",
    )?;
    check_eq(
        &MAX_HTTP_RESPONSE_HEADERS,
        &32usize,
        "MAX_HTTP_RESPONSE_HEADERS",
    )?;
    check_eq(
        &MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES,
        &2_048usize,
        "MAX_HTTP_RESPONSE_HEADER_VALUE_BYTES",
    )?;
    check_eq(
        &MAX_HOST_HEADER_BINDINGS,
        &64usize,
        "MAX_HOST_HEADER_BINDINGS",
    )?;
    check_eq(&MAX_SECRET_NAME_BYTES, &64usize, "MAX_SECRET_NAME_BYTES")?;
    check_eq(
        &MAX_HTTP_FETCH_SOURCES,
        &64usize,
        "MAX_HTTP_FETCH_SOURCES",
    )?;

    let manifest = find_manifest("http.request")?;
    check_eq(
        &manifest.bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
            ProviderBound::ResponseBytes(MAX_HTTP_REQUEST_RESPONSE_BYTES),
        ]
        .as_slice(),
        "http.request catalog bounds",
    )?;
    Ok(())
}

#[test]
fn portal_limits_and_catalog_bounds_match_authoritative_code() -> Result<(), String> {
    check_eq(
        &MAX_PORTAL_MESSAGE_BYTES,
        &16_384usize,
        "MAX_PORTAL_MESSAGE_BYTES (16 KiB)",
    )?;
    check_eq(&PORTAL_RATE_LIMIT, &32u32, "PORTAL_RATE_LIMIT")?;
    check_eq(
        &PORTAL_RATE_WINDOW_MS,
        &60_000u64,
        "PORTAL_RATE_WINDOW_MS (60s)",
    )?;

    let manifest = find_manifest("portal.send")?;
    check_eq(
        &manifest.bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::ResponseBytes(MAX_PORTAL_MESSAGE_BYTES),
        ]
        .as_slice(),
        "portal.send catalog bounds",
    )?;
    Ok(())
}

#[test]
fn ws_connect_and_net_limits_and_catalog_bounds_match_authoritative_code() -> Result<(), String> {
    check_eq(
        &MAX_WS_CONNECT_PROTOCOLS,
        &8usize,
        "MAX_WS_CONNECT_PROTOCOLS",
    )?;
    check_eq(&MAX_WS_PROTOCOL_BYTES, &64usize, "MAX_WS_PROTOCOL_BYTES")?;
    check_eq(
        &MAX_WS_CLIENT_MESSAGE_BYTES,
        &1_048_576u32,
        "MAX_WS_CLIENT_MESSAGE_BYTES (1 MiB)",
    )?;
    check_eq(
        &DEFAULT_WS_CLIENT_MESSAGE_BYTES,
        &65_536u32,
        "DEFAULT_WS_CLIENT_MESSAGE_BYTES (64 KiB)",
    )?;
    check_eq(
        &MIN_WS_IDLE_TIMEOUT_MS,
        &1_000u64,
        "MIN_WS_IDLE_TIMEOUT_MS (1s)",
    )?;
    check_eq(
        &MAX_WS_IDLE_TIMEOUT_MS,
        &300_000u64,
        "MAX_WS_IDLE_TIMEOUT_MS (300s)",
    )?;
    check_eq(
        &DEFAULT_WS_IDLE_TIMEOUT_MS,
        &60_000u64,
        "DEFAULT_WS_IDLE_TIMEOUT_MS (60s)",
    )?;
    check_eq(
        &MAX_OUTBOUND_SOCKETS_PER_WORLD,
        &8usize,
        "MAX_OUTBOUND_SOCKETS_PER_WORLD",
    )?;
    check_eq(
        &MAX_NET_SEND_BYTES,
        &65_536usize,
        "MAX_NET_SEND_BYTES (64 KiB)",
    )?;
    check_eq(
        &MAX_NET_READ_CHUNK_BYTES,
        &16_384usize,
        "MAX_NET_READ_CHUNK_BYTES (16 KiB)",
    )?;

    let ws_manifest = find_manifest("ws.connect")?;
    check_eq(
        &ws_manifest.bounds,
        &[
            ProviderBound::ArgsBytes(MAX_ARGS_BYTES),
            ProviderBound::IdentifierBytes(MAX_HTTP_FETCH_URL_BYTES),
            ProviderBound::ResponseBytes(1_048_576usize),
            ProviderBound::Items(MAX_OUTBOUND_SOCKETS_PER_WORLD),
        ]
        .as_slice(),
        "ws.connect catalog bounds",
    )?;

    let net_manifest = find_manifest("net.send")?;
    check_eq(
        &net_manifest.bounds,
        &[
            ProviderBound::ArgsBytes(2 * MAX_NET_SEND_BYTES),
            ProviderBound::ResponseBytes(MAX_NET_SEND_BYTES),
        ]
        .as_slice(),
        "net.send catalog bounds",
    )?;
    Ok(())
}
