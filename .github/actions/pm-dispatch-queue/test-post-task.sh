#!/usr/bin/env bash
# Focused oracle for post-task.sh's retry classification (#36624):
#   - 429 is transient (edge rate limiting) and retries under RETRYABLE,
#   - 502 is transient only under RETRYABLE,
#   - 401 "token expired" is retried WITHOUT a dedupe key once a fresh OIDC
#     token can be minted, and the retry carries the fresh token,
#   - a 401 that cannot be re-minted fails immediately, and no request is
#     replayed without a new token.
# The server is a local python scripted responder; nothing leaves the host
# and no real credentials are used.
set -euo pipefail

script_path="$(readlink -f "$0")" || script_path=""
if [[ -z $script_path || ! -f $script_path ]]; then
  echo "test-post-task: cannot resolve script path: $0" >&2
  exit 2
fi
post_task="$(dirname "$script_path")/post-task.sh"
test -f "$post_task" || {
  echo "test-post-task: post-task.sh not found next to $0" >&2
  exit 2
}
command -v python3 >/dev/null || {
  echo "test-post-task: python3 is required for the scripted responder" >&2
  exit 2
}
# post-task.sh only speaks https (it refuses any other scheme, which is a
# property worth keeping), so the responder serves TLS with a throwaway
# self-signed certificate that curl trusts through CURL_CA_BUNDLE.
command -v openssl >/dev/null || {
  echo "test-post-task: openssl is required to mint the responder certificate" >&2
  exit 2
}

tmp="$(mktemp -d)"
trap 'kill "${server_pid:-}" 2>/dev/null || true; rm -rf "$tmp"' EXIT

cat >"$tmp/server.py" <<'PY'
"""Scripted pm-dispatch: one task endpoint + one token endpoint."""
import json, os, sys
from http.server import BaseHTTPRequestHandler, HTTPServer

script = json.load(open(os.environ["SCRIPT"]))
step = {"tasks": 0, "tokens": 0}
log = open(os.environ["REQUESTS"], "a", encoding="utf-8", buffering=1)


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_args):
        pass

    def handle_error(self, *_args):
        # A readiness probe closing early is noise, not a case failure.
        pass

    def do_GET(self):
        if self.path.startswith("/health"):
            self.send_response(200)
            self.send_header("content-length", "0")
            self.end_headers()
            return
        if not self.path.startswith("/token"):
            self.send_error(404)
            return
        step["tokens"] += 1
        log.write(f"token {self.path} {self.headers.get('authorization')}\n")
        log.flush()
        body = json.dumps({"value": f"fresh-{step['tokens']}"}).encode()
        self.send_response(200)
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        length = int(self.headers.get("content-length") or 0)
        payload = self.rfile.read(length).decode()
        step["tasks"] += 1
        log.write(f"task {step['tasks']} {self.headers.get('authorization')}\n")
        log.flush()
        response = {"code": 200, "body": '{"task_id":7}', "delay": 0}
        matched = -1
        for future, code, body, delay in script:
            if step["tasks"] >= future and future >= matched:
                matched = future
                response = {"code": code, "body": body, "delay": delay}
        if response["delay"]:
            import time
            time.sleep(response["delay"])
        data = response["body"].encode()
        self.send_response(response["code"])
        self.send_header("content-type", "application/json")
        self.send_header("content-length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


import ssl
context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.load_cert_chain(os.environ["CERT"], os.environ["KEY"])
server = HTTPServer(("127.0.0.1", int(sys.argv[1])), Handler)
server.socket = context.wrap_socket(server.socket, server_side=True)
server.serve_forever()
PY

openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=127.0.0.1" \
  -addext "subjectAltName=IP:127.0.0.1" \
  -keyout "$tmp/key.pem" -out "$tmp/cert.pem" >/dev/null 2>&1 || {
  echo "test-post-task: could not mint the responder certificate" >&2
  exit 2
}

port="$(
  python3 - <<'PY'
import socket
s = socket.socket()
s.bind(("127.0.0.1", 0))
print(s.getsockname()[1])
s.close()
PY
)"

start_server() {
  # $1 = JSON script of [["from_task", code, body, delay], ...]
  printf '%s' "$1" >"$tmp/script.json"
  : >"$tmp/requests.log"
  SCRIPT="$tmp/script.json" REQUESTS="$tmp/requests.log" \
    CERT="$tmp/cert.pem" KEY="$tmp/key.pem" \
    python3 "$tmp/server.py" "$port" &
  server_pid=$!
  for _ in $(seq 1 200); do
    if curl -fsS --cacert "$tmp/cert.pem" --connect-timeout 1 --max-time 2 \
      -o /dev/null "https://127.0.0.1:$port/health" 2>/dev/null; then
      return 0
    fi
    sleep 0.05
  done
  echo "test-post-task: scripted responder did not start" >&2
  exit 1
}

stop_server() {
  kill "$server_pid" 2>/dev/null || true
  wait "$server_pid" 2>/dev/null || true
  server_pid=""
}

run_case() {
  # $1 name, $2 script json, $3 retryable, $4 extra env ("K=V" pairs), $5 expect status
  local name="$1" script="$2" retryable="$3" extra="$4" expect="$5"
  local powers
  start_server "$script"
  set +e
  env -i PATH="$PATH" HOME="${HOME:-/tmp}" TMPDIR="${TMPDIR:-/tmp}" \
    CURL_CA_BUNDLE="$tmp/cert.pem" \
    OIDC_TOKEN="stale-token" PAYLOAD='{"repo":"developing-today/code","title":"t","prompt":"p","issue":false,"dedupe_key":"test-1"}' \
    RETRYABLE="$retryable" PM_DISPATCH_URL="https://127.0.0.1:$port/v1/tasks" \
    PM_DISPATCH_MAX_ATTEMPTS=3 PM_DISPATCH_RETRY_DELAY=0 PM_DISPATCH_MAX_TIME=10 \
    $extra bash "$post_task" >"$tmp/$name.out" 2>"$tmp/$name.err"
  powers=$?
  set -e
  stop_server
  if [[ $expect == "ok" && $powers -ne 0 ]]; then
    echo "FAIL $name: expected success, exit $powers" >&2
    cat "$tmp/$name.err" >&2
    exit 1
  fi
  if [[ $expect == "fail" && $powers -eq 0 ]]; then
    echo "FAIL $name: expected a visible failure, exited 0" >&2
    exit 1
  fi
  cp "$tmp/requests.log" "$tmp/$name.log"
  echo "ok $name (exit $powers)"
}

run_case rate-limited '[[1,429,"{\"error\":\"rate limited\"}",0],[2,200,"{\"task_id\":7}",0]]' true '' ok
run_case gateway-without-key '[[1,502,"{\"error\":\"bad gateway\"}",0]]' false '' fail
run_case expired-token-unrecoverable '[[1,401,"{\"error\":\"oidc: token expired\"}",0]]' false '' fail
run_case expired-token-reminted \
  '[[1,401,"{\"error\":\"oidc: token expired\"}",0],[2,200,"{\"task_id\":7}",0]]' false \
  "ACTIONS_ID_TOKEN_REQUEST_URL=https://127.0.0.1:$port/token?x=1 ACTIONS_ID_TOKEN_REQUEST_TOKEN=request-token" ok

# --- assertions on the recorded requests ---

fail() {
  echo "FAIL $*" >&2
  for log in "$tmp"/*.log; do
    echo "--- $log" >&2
    cat "$log" >&2
  done
  exit 1
}

grep -q "task 1 Bearer stale-token" "$tmp/rate-limited.log" ||
  fail "rate-limited: first request must carry the minted token"
[[ $(grep -c "task " "$tmp/rate-limited.log") -eq 2 ]] ||
  fail "rate-limited: a 429 must be retried once under RETRYABLE=true"
[[ $(grep -c "task " "$tmp/gateway-without-key.log") -eq 1 ]] ||
  fail "gateway-without-key: a 502 without a dedupe key must not be retried"
[[ $(grep -c "task " "$tmp/expired-token-unrecoverable.log") -eq 1 ]] ||
  fail "expired-token-unrecoverable: a 401 with no token endpoint must not be retried"
[[ $(grep -c "task " "$tmp/expired-token-reminted.log") -eq 2 ]] ||
  fail "expired-token-reminted: an expired-token 401 must be retried after a re-mint"
grep -q "task 2 Bearer fresh-1" "$tmp/expired-token-reminted.log" ||
  fail "expired-token-reminted: the retry must carry the fresh token"
grep -q "token " "$tmp/expired-token-reminted.log" ||
  fail "expired-token-reminted: the token endpoint must be called before the retry"

echo "test-post-task: all cases passed"
