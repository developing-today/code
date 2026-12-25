#!/usr/bin/env python3
"""Replay the versioned MCP pilot workload against Go and Rust.

CLI contract: --go-bin PATH --rust-bin PATH [--clients 1,10,50]
             [--warmup N] [--requests N] [--contract-only]
Every argument is parsed strictly before opening files, starting processes,
or listening on a port. The benchmark uses only loopback stub upstreams.
Optional --go-source-commit supplies the exact Go-source commit when the
runner checkout is shallow and cannot resolve origin/main.
"""

import argparse
import base64
import concurrent.futures
import hashlib
import http.client
import http.server
import json
import os
import platform
import queue
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request


ROOT = Path(__file__).resolve().parents[4]
WORKLOAD = Path(__file__).with_name("workload-v1.json")
PROTOCOL = "2026-07-28"
META_KEY = "dev.mcpx/session"
META_PROTOCOL = "io.modelcontextprotocol/protocolVersion"
META_CAPABILITIES = "io.modelcontextprotocol/clientCapabilities"


class StubHandler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_args):
        pass

    def do_GET(self):
        self.send_response(204 if self.path == "/_pilot/health" else 404)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def do_POST(self):
        try:
            request = json.loads(
                self.rfile.read(int(self.headers.get("Content-Length", "0")))
            )
            if "id" not in request:
                self.send_response(202)
                self.send_header("Content-Length", "0")
                self.end_headers()
                return
            method = request.get("method")
            params = request.get("params") or {}
            body = stdio_frame(request).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        except Exception:
            body = b'{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"stub failure"}}'
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    def answer(self, method, params):
        if method == "tools/call":
            name = params.get("name", "")
            value = (params.get("arguments") or {}).get("payload", "")
            if name == "upstream-error":
                return {
                    "content": [{"type": "text", "text": "fixed upstream error"}],
                    "isError": True,
                }
            return {
                "content": [{"type": "text", "text": f"{name}:{value}"}],
                "isError": False,
            }
        if method == "resources/read":
            uri = params.get("uri", "stub://doc/1")
            return {
                "contents": [{"uri": uri, "mimeType": "text/plain", "text": "R" * 4096}]
            }
        if method == "prompts/get":
            topic = (params.get("arguments") or {}).get("topic", "")
            return {
                "messages": [
                    {
                        "role": "user",
                        "content": {"type": "text", "text": f"summary:{topic}"},
                    }
                ]
            }
        if method == "initialize":
            # The Go reference currently speaks legacy upstream MCP only;
            # keep the stub within its supported upstream protocol range.
            return {
                "protocolVersion": "2025-11-25",
                "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
                "serverInfo": {"name": "pilot-stub", "version": "1"},
            }
        if method == "tools/list":
            return {"tools": []}
        if method == "resources/list":
            return {
                "resources": [
                    {"uri": "stub://doc/1", "name": "doc", "mimeType": "text/plain"}
                ]
            }
        if method == "prompts/list":
            return {
                "prompts": [
                    {
                        "name": "summary",
                        "arguments": [{"name": "topic", "required": True}],
                    }
                ]
            }
        raise ValueError("unsupported stub method")


def stub_response(request):
    if "id" not in request:
        return None
    try:
        result = StubHandler.answer(
            None, request.get("method"), request.get("params") or {}
        )
        return {"jsonrpc": "2.0", "id": request["id"], "result": result}
    except ValueError:
        return {
            "jsonrpc": "2.0",
            "id": request["id"],
            "error": {"code": -32601, "message": "unsupported stub method"},
        }


def stdio_frame(request):
    # Both stubs use exactly the same sorted JSON bytes, including embedded strings.
    return (
        json.dumps(stub_response(request), sort_keys=True, separators=(",", ":")) + "\n"
    )


def upstream_config(urls):
    config = {
        name: {"url": url, "protocol": "force-initialize"} for name, url in urls.items()
    }
    config["beta"] = {
        "command": sys.executable,
        "args": ["-I", str(Path(__file__).resolve()), "--stdio-stub"],
        "protocol": "force-initialize",
    }
    return config


def transport_for(index):
    return "stdio" if index % 2 == 0 else "http"


class StdioConnection:
    """One process/pipe shared by every logical client; IDs multiplex replies."""

    def __init__(self, process):
        self.process = process
        self.lock = threading.Lock()
        self.pending = {}
        self.next_id = 0
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        try:
            for line in self.process.stdout:
                value = json.loads(line)
                with self.lock:
                    waiter = self.pending.get(value.get("id"))
                if waiter:
                    waiter.put(value)
        finally:
            with self.lock:
                for waiter in self.pending.values():
                    waiter.put(RuntimeError("stdio process EOF"))

    def request(self, body):
        with self.lock:
            self.next_id += 1
            wire = {**body}
            waiter = queue.Queue()
            if "id" in body:
                wire["id"] = self.next_id
                self.pending[self.next_id] = waiter
            self.process.stdin.write(json.dumps(wire, separators=(",", ":")) + "\n")
            self.process.stdin.flush()
        if "id" not in body:
            return 202, None, None
        try:
            value = waiter.get(timeout=30)
            if isinstance(value, Exception):
                raise value
            value["id"] = body["id"]
            return 200, value, None
        finally:
            with self.lock:
                self.pending.pop(wire["id"], None)

    def close(self):
        pass  # A logical client must never close the shared daemon pipe.


class MixedConnection:
    def __init__(self, endpoint):
        self.stdio = endpoint.stdio
        self.http = http.client.HTTPConnection(
            endpoint.url.split("://", 1)[-1], timeout=30
        )
        self.session = None

    def request(self, body):
        if body.get("method") == "initialize" or "id" not in body:
            left = self.stdio.request(body)
            status, value, self.session = request(self.http, body, self.session)
            if left[:2] != (status, value):
                raise RuntimeError("stdio/HTTP initialization mismatch")
            return status, value, None
        if transport_for(body["id"]) == "stdio":
            return self.stdio.request(body)
        status, value, self.session = request(self.http, body, self.session)
        return status, value, None

    def close(self):
        self.http.close()


class Endpoint:
    def __init__(self, url, process, schedule=None):
        self.url = url
        self.stdio = StdioConnection(process)
        self.schedule = schedule

    def connect(self, client_id):
        selected = self.schedule or transport_for(
            int(client_id.rsplit("-", 1)[-1]) if "-" in client_id else 0
        )
        if selected == "stdio":
            return self.stdio
        return (
            MixedConnection(self)
            if self.schedule == "mixed"
            else http.client.HTTPConnection(self.url.split("://", 1)[-1], timeout=30)
        )


def free_addr():
    sock = socket.socket()
    sock.bind(("127.0.0.1", 0))
    host, port = sock.getsockname()
    sock.close()
    return f"{host}:{port}"


def wait_ready(url, process, timeout=30):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError("pilot process exited before health check")
        try:
            with urllib.request.urlopen(url + "/_pilot/health", timeout=1):
                return time.monotonic()
        except Exception:
            time.sleep(0.02)
    raise RuntimeError("pilot health check timed out")


def name_for(method, params):
    """Return the Mcp-Name body value for methods that require one."""
    if not params:
        return None
    if method in ("tools/call", "prompts/get"):
        return params.get("name")
    if method == "resources/read":
        return params.get("uri")
    return None


def encode_header(value):
    """Mirror mcpheaders.Encode: Base64 sentinel when plain form is unsafe."""
    safe = all(0x20 <= b <= 0x7E or b == 0x09 for b in value.encode())
    if safe and not (value.startswith("=?base64?") and value.endswith("?=")):
        return value
    return "=?base64?" + base64.b64encode(value.encode()).decode() + "?="


def request(conn, body, session=None):
    if isinstance(conn, (StdioConnection, MixedConnection)):
        return conn.request(body)
    headers = {
        "Content-Type": "application/json",
        "Accept": "application/json, text/event-stream",
    }
    method = body.get("method")
    if method != "initialize":
        headers["MCP-Protocol-Version"] = PROTOCOL
    if body.get("id") is not None and method:
        headers["Mcp-Method"] = method
        name = name_for(method, body.get("params"))
        if isinstance(name, str) and name:
            headers["Mcp-Name"] = encode_header(name)
    if session:
        headers["Mcp-Session-Id"] = session
    conn.request(
        "POST", "/mcp", body=json.dumps(body, separators=(",", ":")), headers=headers
    )
    response = conn.getresponse()
    payload = response.read()
    new_session = response.getheader("Mcp-Session-Id") or session
    if response.status == 202:
        return response.status, None, new_session
    content_type = response.getheader("Content-Type", "")
    if content_type.startswith("text/event-stream"):
        lines = [
            line[6:]
            for line in payload.decode().splitlines()
            if line.startswith("data: ")
        ]
        payload = (lines[-1] if lines else "{}").encode()
    return response.status, json.loads(payload), new_session


def initialize(url, client_id):
    conn = (
        url.connect(client_id)
        if isinstance(url, Endpoint)
        else http.client.HTTPConnection(url.split("://", 1)[-1], timeout=30)
    )
    init = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": PROTOCOL,
            "capabilities": {},
            "clientInfo": {"name": "pilot-replay", "version": "1"},
        },
    }
    status, result, session = request(conn, init)
    if status != 200 or not result or "result" not in result:
        conn.close()
        raise RuntimeError("MCP initialize failed")
    request(conn, {"jsonrpc": "2.0", "method": "notifications/initialized"}, session)
    return conn, session, result


def corpus(index, client_id):
    client_id = client_id.split("-", 1)[0]
    payload = "x" * (1024 if index % 4 == 0 else 32)
    meta = {META_KEY: client_id, META_PROTOCOL: PROTOCOL, META_CAPABILITIES: {}}
    classes = [
        "tools-list",
        "resources-list",
        "prompts-list",
        "tool-echo-small",
        "tool-echo-large",
        "tool-fanout",
        "tool-upstream-error",
        "tool-policy-denied",
        "resource-read",
        "prompt-get",
    ]
    kind = classes[index % len(classes)]
    request_id = index + 10
    if kind == "tools-list":
        body = {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "tools/list",
            "params": {"_meta": meta},
        }
    elif kind == "resources-list":
        body = {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "resources/list",
            "params": {"_meta": meta},
        }
    elif kind == "prompts-list":
        body = {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "prompts/list",
            "params": {"_meta": meta},
        }
    elif kind in (
        "tool-echo-small",
        "tool-echo-large",
        "tool-fanout",
        "tool-upstream-error",
        "tool-policy-denied",
    ):
        tool = {
            "tool-echo-small": "echo",
            "tool-echo-large": "echo",
            "tool-fanout": "fanout",
            "tool-upstream-error": "upstream-error",
            "tool-policy-denied": "fanout",
        }[kind]
        if kind == "tool-policy-denied":
            meta = {META_KEY: "limited", META_PROTOCOL: PROTOCOL, META_CAPABILITIES: {}}
        body = {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "tools/call",
            "params": {
                "name": "mcpx_call",
                "arguments": {
                    "namespace": "stub",
                    "tool": tool,
                    "arguments": {"payload": payload},
                },
                "_meta": meta,
            },
        }
    elif kind == "resource-read":
        body = {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "resources/read",
            "params": {"uri": "stub://doc/1", "_meta": meta},
        }
    else:
        body = {
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "prompts/get",
            "params": {
                "name": "summary",
                "arguments": {"topic": "pilot"},
                "_meta": meta,
            },
        }
    return kind, body


def canonical(value):
    return json.dumps(value, ensure_ascii=False, sort_keys=True, separators=(",", ":"))


def response_digest(value):
    return hashlib.sha256(canonical(value).encode()).hexdigest()


def binary_provenance(path):
    binary = Path(path)
    return {
        "path": str(binary.resolve()),
        "bytes": binary.stat().st_size,
        "sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "build_mode": "release" if binary.parent.name == "release" else "unspecified",
    }


def compare_results(go_result, rust_result):
    """Return True when parsed JSON responses differ after key-order normalization.

    MCP text content is application data, even when it happens to contain
    serialized JSON. Do not parse or rewrite strings inside the response.
    """
    return canonical(go_result) != canonical(rust_result)


def contract_check(go_endpoint, rust_endpoint):
    cases = 0
    for transport in ("stdio", "http", "mixed"):
        go_endpoint.schedule = rust_endpoint.schedule = transport
        cases += contract_transport_check(go_endpoint, rust_endpoint)
    go_endpoint.schedule = rust_endpoint.schedule = "mixed"
    return cases


def contract_transport_check(go_endpoint, rust_endpoint):
    # Reference oracle: all success/error classes on EACH client transport.
    corpus_size = 20
    go_conn, go_session, go_initialize = initialize(go_endpoint, "full")
    rust_conn, rust_session, rust_initialize = initialize(rust_endpoint, "full")
    try:
        if canonical(go_initialize) != canonical(rust_initialize):
            raise RuntimeError("response mismatch in initialize")
        for index in range(corpus_size):
            client = "limited" if index % 10 == 7 else "full"
            kind, body = corpus(index, client)
            go_status, go_result, go_session = request(go_conn, body, go_session)
            rust_status, rust_result, rust_session = request(
                rust_conn, body, rust_session
            )
            if go_status != rust_status or compare_results(go_result, rust_result):
                left = response_digest(go_result)
                right = response_digest(rust_result)
                raise RuntimeError(
                    f"response mismatch in {kind}: Go {left}, Rust {right}"
                )
    finally:
        # Never close the shared stdio pipe: only HTTP clients own their connection.
        for conn in (go_conn, rust_conn):
            if hasattr(conn, "http"):
                conn.http.close()
            elif isinstance(conn, http.client.HTTPConnection):
                conn.close()
    return corpus_size


def proc_stats(process):
    pid = process.pid
    try:
        status = Path(f"/proc/{pid}/status").read_text()
        rss_kb = int(
            next(
                line.split()[1]
                for line in status.splitlines()
                if line.startswith("VmHWM:")
            )
        )
        stat = Path(f"/proc/{pid}/stat").read_text().split()
        ticks = int(stat[13]) + int(stat[14])
        return rss_kb * 1024, ticks / os.sysconf("SC_CLK_TCK")
    except Exception:
        return 0, 0.0


def percentile(values, fraction):
    ordered = sorted(values)
    return ordered[max(0, int((len(ordered) * fraction + 0.999999)) - 1)]


def measured_window(results):
    """Measure only the synchronized request phase, excluding setup/warm-up."""
    return max(result[1] for result in results) - min(result[0] for result in results)


def tool_call_p99(latencies):
    """Pool all tool-call request classes before computing the p99 oracle."""
    samples = [
        sample
        for request_class, values in latencies.items()
        if request_class.startswith("tool-")
        for sample in values
    ]
    return percentile(samples, 0.99) if samples else None


def missing_required_transports(workload):
    coverage = workload["transport_coverage"]
    return sorted(set(coverage["required"]) - set(coverage["implemented"]))


def missing_acceptance_requirements(workload, rust_build_mode):
    missing = [f"transport:{name}" for name in missing_required_transports(workload)]
    if workload["transport_coverage"].get("ratio_source") != "normal-lane-day-logs":
        missing.append("transport:normal-lane-day-ratio")
    if rust_build_mode != "release":
        missing.append("rust:optimized-release-build")
    return missing


def decision_for(throughput_ratio, p99_improvement, rss_ratio):
    if rss_ratio <= 1.25 and (throughput_ratio >= 2.0 or p99_improvement >= 0.40):
        return "adopt"
    if throughput_ratio < 1.25 and p99_improvement < 0.15:
        return "reject"
    return "one-extension"


def client_run(url, client_id, start_index, total, warmup, measured_barrier):
    conn, session, _initialize = initialize(url, client_id)
    latencies = {}
    hashes = []
    errors = 0
    try:
        for index in range(start_index, start_index + warmup):
            kind, body = corpus(index, client_id)
            status, result, session = request(conn, body, session)
            if status != 200 or result is None:
                errors += 1
        measured_barrier.wait()
        started_at = time.perf_counter()
        for index in range(start_index + warmup, start_index + warmup + total):
            kind, body = corpus(index, client_id)
            before = time.perf_counter_ns()
            status, result, session = request(conn, body, session)
            duration = (time.perf_counter_ns() - before) / 1_000_000
            if status != 200 or result is None:
                errors += 1
            latencies.setdefault(kind, []).append(duration)
            hashes.append((index, kind, response_digest(result)))
        finished_at = time.perf_counter()
    finally:
        conn.close()
    return started_at, finished_at, latencies, hashes, errors


def benchmark_point(endpoint, process, clients, warmup, requests):
    end = (
        endpoint
        if isinstance(endpoint, Endpoint)
        else Endpoint(endpoint, process, "http")
    )
    per_warmup = warmup // clients
    per_request = requests // clients
    before_rss, before_cpu = proc_stats(process)
    # Barrier action samples CPU only after ALL warmup requests finish.
    measured_start = []
    measured_barrier = threading.Barrier(
        clients, action=lambda: measured_start.append(proc_stats(process)[1])
    )
    with concurrent.futures.ThreadPoolExecutor(max_workers=clients) as executor:
        futures = [
            executor.submit(
                client_run,
                end,
                ("limited" if i % 5 == 4 else "full"),
                i * (per_warmup + per_request),
                per_request,
                per_warmup,
                measured_barrier,
            )
            for i in range(clients)
        ]
        results = [future.result() for future in futures]
    elapsed = measured_window(results)
    rss, cpu = proc_stats(process)
    cpu_start = measured_start[0] if measured_start else before_cpu
    cpu_seconds = max(0, cpu - cpu_start)
    latencies = {}
    hashes = []
    errors = 0
    for _, _, per_class, digests, errs in results:
        errors += errs
        hashes.extend(digests)
        for kind, values in per_class.items():
            latencies.setdefault(kind, []).extend(values)
    pooled_tool_p99 = tool_call_p99(latencies)
    metrics = {
        "clients": clients,
        "warmup_requests": per_warmup * clients,
        "measured_requests": per_request * clients,
        "wall_seconds": round(elapsed, 6),
        "throughput_rps": round(requests / elapsed, 3),
        "cpu_seconds": round(cpu_seconds, 6),
        "peak_rss_bytes": max(before_rss, rss),
        "errors": errors,
        "tool_call_p99_ms": round(pooled_tool_p99, 6)
        if pooled_tool_p99 is not None
        else None,
        "latency_ms": {
            kind: {
                "n": len(values),
                "p50": round(percentile(values, 0.50), 6),
                "p95": round(percentile(values, 0.95), 6),
                "p99": round(percentile(values, 0.99), 6),
            }
            for kind, values in sorted(latencies.items())
        },
    }
    return metrics, hashes


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--go-bin", required=True)
    parser.add_argument("--rust-bin", required=True)
    parser.add_argument("--clients", default="1,10,50")
    parser.add_argument("--warmup", type=int, default=500)
    parser.add_argument("--requests", type=int, default=10_000)
    parser.add_argument(
        "--contract-only",
        action="store_true",
        help="run only the response-equivalence corpus",
    )
    parser.add_argument(
        "--go-source-commit", help="exact Go-source commit for shallow runner checkouts"
    )
    args = parser.parse_args(argv)
    if args.go_source_commit and (
        len(args.go_source_commit) != 40
        or any(c not in "0123456789abcdef" for c in args.go_source_commit)
    ):
        parser.error(
            "--go-source-commit must be a full lowercase 40-character commit SHA"
        )
    try:
        args.client_counts = [int(value) for value in args.clients.split(",")]
    except ValueError:
        parser.error("--clients must be a comma-separated list of positive integers")
    if not args.contract_only and args.client_counts != [1, 10, 50]:
        parser.error("pre-registered load points are exactly 1,10,50 clients")
    if not args.contract_only and (args.warmup != 500 or args.requests != 10_000):
        parser.error(
            "pre-registered run requires 500 warm-up and 10000 measured requests per point"
        )
    for binary in (args.go_bin, args.rust_bin):
        if not Path(binary).is_file():
            parser.error(f"binary does not exist: {binary}")
    return args


def main(argv=None):
    # All argv validation precedes file writes, sockets and subprocesses.
    args = parse_args(argv)
    workload = json.loads(WORKLOAD.read_text())
    policy = workload["client_policies"]
    stubs = []
    upstreams = {}
    for name in ("stub", "alpha"):
        stub = http.server.ThreadingHTTPServer(("127.0.0.1", 0), StubHandler)
        stub.name = name
        threading.Thread(target=stub.serve_forever, daemon=True).start()
        stubs.append(stub)
        upstreams[name] = f"http://127.0.0.1:{stub.server_port}/mcp"

    with tempfile.TemporaryDirectory(prefix="mcpx-rust-pilot-") as temp:
        root = Path(temp)
        config_path = root / "config.json"
        config_path.write_text(
            json.dumps(
                {
                    "mcpServers": upstream_config(upstreams),
                    "pilot": {"clients": policy},
                },
                sort_keys=True,
            )
        )
        processes = []
        results = {}
        response_digests = {}
        try:
            go_addr = free_addr()
            go_env = os.environ.copy()
            go_env.update(
                {
                    "MCPX_PILOT_CONFIG": str(config_path),
                    "MCPX_PILOT_ADDR": go_addr,
                    "NO_PROXY": "localhost,127.0.0.1",
                    "no_proxy": "localhost,127.0.0.1",
                }
            )
            go_start = time.perf_counter()
            go_process = subprocess.Popen(
                [args.go_bin, "--transport", "mixed"],
                env=go_env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                text=True,
            )
            processes.append(go_process)
            go_startup = (wait_ready("http://" + go_addr, go_process) - go_start) * 1000
            with urllib.request.urlopen(
                "http://" + go_addr + "/_pilot/contract", timeout=10
            ) as response:
                contract = json.loads(response.read())
            contract_path = root / "contract.json"
            contract_path.write_text(json.dumps(contract, sort_keys=True))
            rust_addr = free_addr()
            rust_start = time.perf_counter()
            rust_process = subprocess.Popen(
                [
                    args.rust_bin,
                    "--transport",
                    "mixed",
                    "--addr",
                    rust_addr,
                    "--config",
                    str(config_path),
                    "--contract",
                    str(contract_path),
                ],
                env=go_env,
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                text=True,
            )
            processes.append(rust_process)
            rust_startup = (
                wait_ready("http://" + rust_addr, rust_process) - rust_start
            ) * 1000

            corpus_cases = contract_check(
                Endpoint("http://" + go_addr, go_process, "mixed"),
                Endpoint("http://" + rust_addr, rust_process, "mixed"),
            )
            if args.contract_only:
                print(
                    json.dumps(
                        {
                            "format": "mcpx-rust-pilot-contract/v1",
                            "cases": corpus_cases,
                            "equivalence": "canonical outer JSON; all string values compared exactly",
                        },
                        sort_keys=True,
                    )
                )
                return 0
            stop(rust_process)
            processes.remove(rust_process)
            stop(go_process)
            processes.remove(go_process)

            for name, binary in (("go", args.go_bin), ("rust", args.rust_bin)):
                addr = free_addr()
                start = time.perf_counter()
                if name == "go":
                    process = subprocess.Popen(
                        [binary, "--transport", "mixed"],
                        env={**go_env, "MCPX_PILOT_ADDR": addr},
                        stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE,
                        stderr=subprocess.DEVNULL,
                        text=True,
                    )
                else:
                    process = subprocess.Popen(
                        [
                            binary,
                            "--transport",
                            "mixed",
                            "--addr",
                            addr,
                            "--config",
                            str(config_path),
                            "--contract",
                            str(contract_path),
                        ],
                        env=go_env,
                        stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE,
                        stderr=subprocess.DEVNULL,
                        text=True,
                    )
                processes.append(process)
                startup_ms = (wait_ready("http://" + addr, process) - start) * 1000
                endpoint = Endpoint("http://" + addr, process, "mixed")
                idle_status = Path(f"/proc/{process.pid}/status").read_text()
                idle_rss = (
                    int(
                        next(
                            line.split()[1]
                            for line in idle_status.splitlines()
                            if line.startswith("VmRSS:")
                        )
                    )
                    * 1024
                )
                points = []
                digests = {}
                for clients in args.client_counts:
                    point, hashes = benchmark_point(
                        endpoint, process, clients, args.warmup, args.requests
                    )
                    points.append(point)
                    digests[clients] = hashes
                rss, cpu = proc_stats(process)
                results[name] = {
                    "idle_rss_bytes": idle_rss,
                    "binary": binary_provenance(binary),
                    "cold_start_ms": round(startup_ms, 3),
                    "peak_rss_bytes": rss,
                    "cpu_seconds_total": round(cpu, 6),
                    "load_points": points,
                }
                response_digests[name] = digests
                stop(process)
                processes.remove(process)

            for name in ("go", "rust"):
                if any(point["errors"] for point in results[name]["load_points"]):
                    raise RuntimeError(
                        f"{name} pilot had transport errors in the measured workload"
                    )

            digest_summaries = {}
            for clients in args.client_counts:
                left = response_digests["go"][clients]
                right = response_digests["rust"][clients]
                if left != right:
                    raise RuntimeError(f"response mismatch at {clients} clients")
                digest_summaries[clients] = hashlib.sha256(
                    "".join(item[2] for item in left).encode()
                ).hexdigest()
            go50 = results["go"]["load_points"][-1]
            rust50 = results["rust"]["load_points"][-1]
            throughput_ratio = (
                rust50["throughput_rps"] / go50["throughput_rps"]
                if go50["throughput_rps"]
                else 0
            )
            go_tool = go50["tool_call_p99_ms"] or 0
            rust_tool = rust50["tool_call_p99_ms"] or 0
            p99_improvement = 1 - rust_tool / go_tool if go_tool else 0
            rss_ratio = (
                rust50["peak_rss_bytes"] / go50["peak_rss_bytes"]
                if go50["peak_rss_bytes"]
                else 0
            )
            threshold_outcome = decision_for(
                throughput_ratio, p99_improvement, rss_ratio
            )
            missing_transports = missing_required_transports(workload)
            missing_requirements = missing_acceptance_requirements(
                workload, results["rust"]["binary"]["build_mode"]
            )
            acceptance_eligible = not missing_requirements
            decision = (
                threshold_outcome
                if acceptance_eligible
                else "not-evaluable-requirement-gap"
            )
            go_source_sha = (
                args.go_source_commit
                or subprocess.check_output(
                    ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
                ).strip()
            )
            pilot_sha = subprocess.check_output(
                ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
            ).strip()
            workload_sha = hashlib.sha256(WORKLOAD.read_bytes()).hexdigest()
            print(
                json.dumps(
                    {
                        "format": "mcpx-rust-pilot-report/v1",
                        "workload": workload,
                        "contract_cases": corpus_cases,
                        "workload_response_sha256_by_clients": digest_summaries,
                        "go_reference_source_commit": go_source_sha,
                        "pilot_harness_commit": pilot_sha,
                        "rust_pilot_source_commit": pilot_sha,
                        "workload_sha256": workload_sha,
                        "command_line": sys.argv,
                        "host": {
                            "platform": platform.platform(),
                            "cpu_count": os.cpu_count(),
                        },
                        "toolchain": {
                            "go": subprocess.check_output(
                                ["go", "version"], text=True
                            ).strip(),
                            "rustc": subprocess.check_output(
                                ["rustc", "-Vv"], text=True
                            ).strip(),
                            "cargo": subprocess.check_output(
                                ["cargo", "-V"], text=True
                            ).strip(),
                        },
                        "response_equivalence": "canonical outer JSON; all string values compared exactly",
                        "acceptance_eligible": acceptance_eligible,
                        "missing_required_transports": missing_transports,
                        "missing_acceptance_requirements": missing_requirements,
                        "threshold_outcome": threshold_outcome,
                        "decision": decision,
                        "thresholds": {
                            "adopt_throughput_ratio_50": 2.0,
                            "adopt_p99_improvement": 0.40,
                            "max_rss_ratio": 1.25,
                            "reject_throughput_ratio": 1.25,
                            "reject_p99_improvement": 0.15,
                        },
                        "throughput_ratio_at_50": round(throughput_ratio, 3),
                        "tool_call_p99_improvement_at_50": round(p99_improvement, 4),
                        "peak_rss_ratio_at_50": round(rss_ratio, 3),
                        "implementations": results,
                    },
                    sort_keys=True,
                    indent=2,
                )
            )
        finally:
            for process in reversed(processes):
                stop(process)
            for stub in stubs:
                stub.shutdown()
                stub.server_close()
    return 0


if __name__ == "__main__":
    if len(sys.argv) == 2 and sys.argv[1] == "--stdio-stub":
        for line in sys.stdin:
            frame = json.loads(line)
            if "id" in frame:
                sys.stdout.write(stdio_frame(frame))
                sys.stdout.flush()
    else:
        main()
