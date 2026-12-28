#!/usr/bin/env python3
"""Read-only, bounded recovery proof for the dedicated OpenCode Drive backup."""

import datetime as dt
import json
import os
from pathlib import Path
import re
import resource
import shutil
import signal
import sqlite3
import subprocess
import tempfile
import time
import urllib.parse
import urllib.request

SCOPE = "https://www.googleapis.com/auth/drive.readonly"
FOLDERS = ("R2 Migration (2026-12-21)", "supabase-backups", "restic-opencode-db")
TAG = "opencode-db-daily"
BASE = "/home/user/backups/opencode-db-staging/"
SMALL = BASE + "opencode-local.db"
PRIMARY = BASE + "opencode.db"
MIB = 1024 * 1024
ID = re.compile(r"^[A-Za-z0-9_-]{8,128}$")
SHA = re.compile(r"^[a-f0-9]{64}$")
UUID = re.compile(r"^[a-f0-9-]{36}$")


class Refuse(RuntimeError):
    """Only use fixed, log-safe messages."""


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args, **kwargs):
        return None


def request_json(url, data=None, token=None):
    headers = {"Accept": "application/json"}
    if token:
        headers["Authorization"] = f"Bearer {token}"
    encoded = urllib.parse.urlencode(data).encode() if data else None
    req = urllib.request.Request(url, data=encoded, headers=headers)
    with urllib.request.build_opener(NoRedirect()).open(req, timeout=25) as response:
        return json.loads(response.read(MIB))


def readonly_access(env, request=request_json):
    names = ("CLIENT_ID", "CLIENT_SECRET", "REFRESH_TOKEN")
    creds = {key.lower(): env.get(f"BACKUP_DRIVE_{key}") for key in names}
    if not all(creds.values()):
        raise Refuse("Protected Drive credentials are missing.")
    token = request(
        "https://oauth2.googleapis.com/token",
        dict(creds, grant_type="refresh_token", scope=SCOPE),
    )
    # Sending 'scope' alone is not a security guarantee. Fail closed if
    # Google returns a writer token, mixed scopes, or no scope attestation.
    if set(token.get("scope", "").split()) != {SCOPE}:
        raise Refuse("Drive credential was not attested as read-only.")
    try:
        expiry_seconds = int(token.get("expires_in", 0))
    except (ValueError, TypeError):
        expiry_seconds = 0
    access = token.get("access_token")
    if not isinstance(access, str) or not access or expiry_seconds < 600:
        raise Refuse("Read-only Drive access token has insufficient lifetime.")
    expires = dt.datetime.now(dt.timezone.utc) + dt.timedelta(seconds=expiry_seconds)
    return {
        "access_token": access,
        "token_type": "Bearer",
        "expiry": expires.isoformat(),
    }


def drive_folder(token, pinned, owner, request=request_json):
    if not ID.fullmatch(pinned or "") or not ID.fullmatch(owner or ""):
        raise Refuse(
            "The protected dedicated Drive folder pin is missing or malformed."
        )

    def get(endpoint, **params):
        url = "https://www.googleapis.com/drive/v3/" + endpoint
        return request(url + "?" + urllib.parse.urlencode(params), token=token)

    parent = "root"
    approved = None
    for name in FOLDERS:
        reply = get(
            "files",
            q=f"'{parent}' in parents and name = '{name}' and trashed = false",
            pageSize="100",
            fields="nextPageToken,incompleteSearch,files(id,mimeType)",
        )
        files = reply.get("files", [])
        if (
            reply.get("nextPageToken")
            or reply.get("incompleteSearch")
            or len(files) != 1
        ):
            raise Refuse("Dedicated Drive folder path was missing or ambiguous.")
        item = files[0]
        parent = item.get("id", "")
        if (
            not ID.fullmatch(parent)
            or item.get("mimeType") != "application/vnd.google-apps.folder"
        ):
            raise Refuse("Dedicated Drive path contained a shortcut or non-folder.")
        acl = get(
            f"files/{parent}/permissions",
            pageSize="100",
            fields="nextPageToken,permissions(id,type,role,deleted,pendingOwner)",
        )
        perms = acl.get("permissions", [])
        if (
            acl.get("nextPageToken")
            or not perms
            or any(
                entry.get("type") != "user"
                or not entry.get("id")
                or entry.get("deleted")
                or entry.get("pendingOwner")
                for entry in perms
            )
            or {entry["id"] for entry in perms if entry.get("role") == "owner"}
            != {owner}
        ):
            raise Refuse(
                "Dedicated Drive path ACL was not confirmed private user-only."
            )
        audience = {entry["id"] for entry in perms}
        if approved is not None and not audience <= approved:
            raise Refuse("A child folder expands the approved private audience.")
        approved = audience
    if parent != pinned:
        raise Refuse("The dedicated Drive folder did not match its protected pin.")
    return parent


def run(args, env, stage, timeout, output=None, limit=8 * MIB):
    def cap():
        resource.setrlimit(resource.RLIMIT_FSIZE, (limit, limit))

    path = output or stage / "metadata.json"
    with path.open("wb") as writer:
        proc = subprocess.Popen(
            args,
            stdin=subprocess.DEVNULL,
            stdout=writer,
            stderr=subprocess.DEVNULL,
            env=env,
            preexec_fn=cap,
            start_new_session=True,
        )
        try:
            status = proc.wait(timeout)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.wait()
            raise Refuse("A bounded verification step timed out.") from None
    if status != 0:
        raise Refuse("A bounded verification step failed; raw diagnostics suppressed.")
    return path


def snapshot_id(records, now):
    candidates = []
    for item in records:
        if TAG not in item.get("tags", []) or set(item.get("paths", [])) != {
            PRIMARY,
            SMALL,
        }:
            continue
        stamp = dt.datetime.fromisoformat(item["time"])
        if not SHA.fullmatch(item.get("id", "")) or stamp.tzinfo is None:
            raise Refuse("Tagged OpenCode snapshot metadata was invalid.")
        candidates.append((stamp, item["id"]))
    if not candidates:
        raise Refuse("No tagged snapshot contains both expected database paths.")
    stamp, selected = max(candidates)
    if stamp > now + dt.timedelta(minutes=5) or stamp < now - dt.timedelta(hours=48):
        raise Refuse("The newest matching snapshot is not current (48-hour gate).")
    return selected


def sizes(lines, limit):
    files = {}
    for line in lines:
        item = json.loads(line)
        name = item.get("path")
        if item.get("type") != "file" or name not in (SMALL, PRIMARY):
            continue
        value = item.get("size")
        if name in files or type(value) is not int or value < 512:
            raise Refuse("Snapshot file metadata was ambiguous or invalid.")
        files[name] = value
    if set(files) != {SMALL, PRIMARY} or files[SMALL] > limit:
        raise Refuse(
            "Snapshot does not contain a small database within the configured limit."
        )
    return files


def verify_sqlite(path):
    deadline = time.monotonic() + 30
    try:
        with sqlite3.connect(f"{path.as_uri()}?mode=ro&immutable=1", uri=True) as conn:
            conn.execute("PRAGMA trusted_schema=OFF")
            conn.set_progress_handler(lambda: time.monotonic() >= deadline, 1024)
            if conn.execute("PRAGMA integrity_check").fetchall() != [("ok",)]:
                raise Refuse("Scratch SQLite integrity check did not pass.")
    except sqlite3.Error:
        raise Refuse("Scratch SQLite integrity check did not pass.") from None


def pilot(env, stage, limit):
    token = readonly_access(env)
    directory = drive_folder(
        token["access_token"],
        env.get("OPENCODE_RECOVERY_DRIVE_FOLDER_ID"),
        env.get("OPENCODE_RECOVERY_DRIVE_OWNER_ID"),
    )
    child = {"PATH": env["PATH"], "HOME": str(stage), "RCLONE_CONFIG": "/dev/null"}
    secret_id = env.get("OPENCODE_RECOVERY_BWS_SECRET_ID", "")
    if not UUID.fullmatch(secret_id) or not env.get("BWS_ACCESS_TOKEN"):
        raise Refuse("Protected Restic password secret mapping is missing.")
    result = subprocess.run(
        ["bws", "secret", "get", secret_id],
        env=dict(child, BWS_ACCESS_TOKEN=env["BWS_ACCESS_TOKEN"]),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        timeout=30,
        check=False,
    )
    if result.returncode or len(result.stdout) > 64 * 1024:
        raise Refuse("Could not read the single mapped Bitwarden item.")
    secret = json.loads(result.stdout)
    if secret.get("key") != "restic.repo-archive-password" or not secret.get("value"):
        raise Refuse(
            "Mapped Bitwarden secret did not match the expected Restic password key."
        )
    child.update(
        RESTIC_PASSWORD=secret["value"],
        RCLONE_CONFIG_RECOVERY_TYPE="drive",
        RCLONE_CONFIG_RECOVERY_SCOPE="drive.readonly",
        RCLONE_CONFIG_RECOVERY_ROOT_FOLDER_ID=directory,
        RCLONE_CONFIG_RECOVERY_TOKEN=json.dumps(token),
        RCLONE_CONFIG_RECOVERY_PACER_MIN_SLEEP="100ms",
    )
    base = [
        "restic",
        "--no-lock",
        "--no-cache",
        "-r",
        "rclone:recovery:",
        "-o",
        "rclone.args=serve restic --stdio",
    ]
    listing = run(base + ["snapshots", "--tag", TAG, "--json"], child, stage, 90)
    selected = snapshot_id(
        json.loads(listing.read_text()), dt.datetime.now(dt.timezone.utc)
    )
    listing = run(
        base + ["ls", "--json", selected, BASE.removesuffix("/")], child, stage, 90
    )
    file_sizes = sizes(listing.read_text().splitlines(), limit)
    free = shutil.disk_usage(stage).free
    if free < limit + 32 * MIB:
        raise Refuse("Runner scratch space is too small for the bounded pilot.")
    if free < file_sizes[PRIMARY] + 2 * 1024 * MIB:
        print("Primary restore not attempted: insufficient runner scratch capacity.")
    else:
        print("Primary restore not attempted: no approved full-restore mode.")
    run(base + ["check"], child, stage, 240)
    small = stage / "opencode-local.db"
    run(base + ["dump", selected, SMALL], child, stage, 120, output=small, limit=limit)
    if small.stat().st_size != file_sizes[SMALL]:
        raise Refuse("Scratch database byte count did not match snapshot metadata.")
    verify_sqlite(small)


def main():
    os.umask(0o077)
    try:
        mib = int(os.environ.get("OPENCODE_RECOVERY_SMALL_LIMIT_MIB", "32"))
        if not 1 <= mib <= 64:
            raise Refuse("The small-file budget must be 1-64 MiB.")
        with tempfile.TemporaryDirectory(prefix="opencode-recovery-") as tmp:
            pilot(os.environ, Path(tmp), mib * MIB)
    except Refuse as exc:
        print(f"OpenCode recovery not verified: {exc}")
        return 1
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        subprocess.TimeoutExpired,
    ):
        print(
            "OpenCode recovery not verified: preflight or metadata failed; details suppressed."
        )
        return 1
    print(
        "OPENCODE_DRIVE_SMALL_ONLY_OK: Restic metadata and opencode-local.db SQLite verified; opencode.db was NOT restored."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
