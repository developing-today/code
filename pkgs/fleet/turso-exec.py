#!/usr/bin/env python3
"""Run SQL against a named libSQL database.

CLI contract: exactly turso-exec.py <db-name> <sql-file>. Parse the complete
command line before reading the SQL file, resolving credentials, or making
network requests. fleet-queue uses the D1 gateway; other databases retain the
Turso Platform token flow. Never prints tokens.
"""

import argparse
import json
import os
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path
from urllib.parse import urlsplit


TURSO_ORG = "dezren39"
FLEET_QUEUE_D1_URL = "https://d1-gateway.developing-today.workers.dev/db/fleet-queue"
FLEET_QUEUE_TOKEN_NAME = "turso.fleet-queue-rw-token"
D1_USER_AGENT = "fleet-d1-client/1"
TURSO_USER_AGENT = (
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 "
    "Chrome/131.0.0.0 Safari/537.36"
)


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def req(method, url, tok, body=None, *, user_agent=None, no_redirect=False):
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(url, data=data, method=method)
    request.add_header("Authorization", f"Bearer {tok}")
    request.add_header("Content-Type", "application/json")
    request.add_header("User-Agent", user_agent or TURSO_USER_AGENT)
    opener = urllib.request.build_opener(NoRedirect()) if no_redirect else None
    try:
        response = (
            opener.open(request, timeout=120)
            if opener is not None
            else urllib.request.urlopen(request, timeout=120)
        )
        with response:
            return response.status, response.read().decode()
    except urllib.error.HTTPError as error:
        return error.code, ""


def parse_args(argv=None):
    parser = argparse.ArgumentParser(prog="turso-exec.py")
    parser.add_argument("db_name")
    parser.add_argument("sql_file")
    args = parser.parse_args(argv)
    if args.db_name.startswith("-"):
        parser.error("db-name must be a positional database name")
    return args


def read_statements(sql_file):
    try:
        contents = Path(sql_file).expanduser().read_text(encoding="utf-8")
    except OSError:
        raise RuntimeError("could not read SQL file") from None
    statements = [
        statement.strip() for statement in contents.split(";\n") if statement.strip()
    ]
    if not statements:
        raise RuntimeError("SQL file contains no statements")
    return statements


def queue_d1_url():
    url = os.environ.get("TURSO_QUEUE_URL", FLEET_QUEUE_D1_URL)
    if url.startswith("libsql://"):
        url = "https://" + url[len("libsql://") :]
    url = url.rstrip("/")
    try:
        parsed = urlsplit(url)
        port = parsed.port
    except ValueError:
        raise ValueError(
            "TURSO_QUEUE_URL must identify the fleet-queue D1 gateway"
        ) from None
    if (
        parsed.scheme != "https"
        or parsed.hostname != "d1-gateway.developing-today.workers.dev"
        or parsed.username
        or parsed.password
        or port not in (None, 443)
        or parsed.path != "/db/fleet-queue"
        or parsed.query
        or parsed.fragment
    ):
        raise ValueError("TURSO_QUEUE_URL must identify the fleet-queue D1 gateway")
    return url


def queue_d1_token():
    token = os.environ.get("TURSO_QUEUE_TOKEN", "").strip()
    token_file = os.environ.get("TURSO_QUEUE_TOKEN_FILE") or os.environ.get(
        "EVENT_DRAIN_TOKEN_FILE"
    )
    if not token and token_file:
        try:
            token = Path(token_file).expanduser().read_text(encoding="utf-8").strip()
        except OSError:
            raise RuntimeError("could not read fleet-queue credential file") from None
    if not token:
        try:
            result = subprocess.run(
                ["fleet", "secrets", "get", FLEET_QUEUE_TOKEN_NAME],
                capture_output=True,
                text=True,
                timeout=60,
            )
        except (OSError, subprocess.SubprocessError):
            raise RuntimeError("could not resolve fleet-queue credential") from None
        if result.returncode:
            raise RuntimeError("could not resolve fleet-queue credential")
        token = result.stdout.strip()
    if not token:
        raise RuntimeError("empty fleet-queue credential")
    return token


def pipeline_body(statements):
    return {
        "requests": [
            {"type": "execute", "stmt": {"sql": statement}} for statement in statements
        ]
        + [{"type": "close"}]
    }


def legacy_turso_query(db_name, statements):
    settings_path = Path("~/.config/turso/settings.json").expanduser()
    try:
        settings = json.loads(settings_path.read_text(encoding="utf-8"))
        platform_token = settings["token"]
    except (OSError, KeyError, TypeError, json.JSONDecodeError):
        raise RuntimeError("could not read Turso Platform credentials") from None
    status, body = req(
        "POST",
        f"https://api.turso.tech/v1/organizations/{TURSO_ORG}/databases/{db_name}/auth/tokens",
        platform_token,
        {},
    )
    if status != 200:
        raise RuntimeError(f"Turso DB token mint failed (HTTP {status})")
    try:
        db_token = json.loads(body)["jwt"]
    except (KeyError, TypeError, json.JSONDecodeError):
        raise RuntimeError("Turso DB token response was invalid") from None
    return req(
        "POST",
        f"https://{db_name}-{TURSO_ORG}.aws-us-east-1.turso.io/v2/pipeline",
        db_token,
        pipeline_body(statements),
    )


def fleet_queue_query(statements):
    url = queue_d1_url()
    token = queue_d1_token()
    return req(
        "POST",
        url + "/v2/pipeline",
        token,
        pipeline_body(statements),
        user_agent=D1_USER_AGENT,
        no_redirect=True,
    )


def main(argv=None):
    args = parse_args(argv)
    try:
        statements = read_statements(args.sql_file)
        if args.db_name == "fleet-queue":
            status, body = fleet_queue_query(statements)
        else:
            status, body = legacy_turso_query(args.db_name, statements)
        print("HTTP", status)
        if status != 200:
            print("pipeline request failed", status, file=sys.stderr)
            return 1
        output = json.loads(body)
        results = output.get("results") if isinstance(output, dict) else None
        expected = ["execute"] * len(statements) + ["close"]
        if not isinstance(results, list) or len(results) != len(expected):
            raise RuntimeError("incomplete pipeline response")
        # Validate the full response before emitting any successful rows. An
        # earlier statement may already have committed, so never auto-retry.
        for index, (item, kind) in enumerate(zip(results, expected)):
            reply = item.get("response") if isinstance(item, dict) else None
            if (
                not isinstance(reply, dict)
                or item.get("type") != "ok"
                or reply.get("type") != kind
                or (kind == "execute" and not isinstance(reply.get("result"), dict))
            ):
                raise RuntimeError(f"pipeline {kind} failed at index {index}")
        for index, result in enumerate(results[:-1]):
            response = result["response"]["result"]
            rows = response.get("rows", [])
            print(
                f"[{index}] ok affected={response.get('affected_row_count')} "
                f"rowid={response.get('last_insert_rowid')} rows={rows}"
            )
        return 0
    except (
        OSError,
        ValueError,
        RuntimeError,
        TypeError,
        json.JSONDecodeError,
    ) as error:
        print(f"turso-exec: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
