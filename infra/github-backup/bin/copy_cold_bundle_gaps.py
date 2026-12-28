#!/usr/bin/env python3
"""One-off, allowlisted R2 -> private Drive repair. Never deletes/overwrites."""

import datetime
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import urllib.parse
import urllib.request

FOLDER = "application/vnd.google-apps.folder"
MIGRATION = ("R2 Migration (2026-12-21)", "supabase-backups")
KEYS = (
    (
        "developing-today/code",
        "260ecb491a353eb704ebac1195270853a0a94696",
        "0d3ce54cf2e303ca813d6bdd3406e0fa7ae3934b60f19d4e5cee70ff72d04d40",
        483717031,
    ),
    (
        "developing-today-forks/opencode",
        "c836ec44338e769b161ef0b104c5695129bcd1df",
        "12fff8c2f9d3bd73490a7bab73f4195f724d1c0232d65afae756e00c81c2a0a4",
        697903954,
    ),
)


class Abort(Exception):
    """Only safe, fixed diagnostic text."""


def request(url, *, token=None, params=None, data=None):
    if params:
        url += "?" + urllib.parse.urlencode(params)
    headers = {"Authorization": "Bearer " + token} if token else {}
    body = urllib.parse.urlencode(data).encode() if data else None
    with urllib.request.urlopen(
        urllib.request.Request(url, body, headers), timeout=30
    ) as r:
        return json.load(r)


def run(args):
    proc = subprocess.run(
        args, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=False
    )
    if proc.returncode:
        raise Abort(f"{args[0]} operation failed (code {proc.returncode})")
    return proc.stdout


def digest(stream):
    sha = hashlib.sha256()
    size = 0
    while chunk := stream.read(1 << 20):
        sha.update(chunk)
        size += len(chunk)
    return sha.hexdigest(), size


def drive_digest(parent, name):
    with subprocess.Popen(
        drive_cmd("cat", parent, name),
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    ) as proc:
        observed = digest(proc.stdout)
        if proc.wait():
            raise Abort("Drive readback failed")
    return observed


def drive_cmd(verb, parent, name, *args):
    return ["rclone", verb, *args, "--drive-root-folder-id", parent, "gdrive:" + name]


def verify_bundle(path, head, work):
    run(["git", "init", "--quiet", "--bare", str(work)])
    run(["git", "-C", str(work), "bundle", "verify", str(path)])
    refs = run(["git", "bundle", "list-heads", str(path), "HEAD"]).splitlines()
    if refs != [head.encode() + b" HEAD"]:
        raise Abort("Bundle HEAD does not match allowlist")
    # verify only checks prerequisites and header; unbundle checks the pack.
    run(["git", "-C", str(work), "bundle", "unbundle", str(path)])
    run(["git", "-C", str(work), "cat-file", "-e", head + "^{commit}"])


class Drive:
    def __init__(self, token):
        self.token = token

    def api(self, path, **params):
        return request(
            "https://www.googleapis.com/drive/v3/files" + path,
            token=self.token,
            params=params,
        )

    def find(self, parent, name):
        def quote(value):
            return "'" + value.replace("\\", "\\\\").replace("'", "\\'") + "'"

        result = self.api(
            "",
            q=f"{quote(parent)} in parents and name = {quote(name)} and trashed = false",
            fields="nextPageToken,incompleteSearch,files(id,mimeType,size,sha256Checksum)",
            pageSize=100,
            spaces="drive",
        )
        files = result.get("files", [])
        if (
            result.get("nextPageToken")
            or result.get("incompleteSearch")
            or len(files) > 1
        ):
            raise Abort("Destination name not unique or listing incomplete")
        return files[0] if files else None

    def audience(self, item_id, allowed=None):
        result = self.api(
            "/" + urllib.parse.quote(item_id, safe="") + "/permissions",
            supportsAllDrives="true",
            pageSize=100,
            fields="nextPageToken,permissions(id,type,role,deleted,pendingOwner)",
        )
        permissions = result.get("permissions", [])
        if (
            result.get("nextPageToken")
            or not permissions
            or any(
                p.get("type") != "user"
                or not p.get("id")
                or p.get("deleted")
                or p.get("pendingOwner")
                for p in permissions
            )
            or not any(p.get("role") == "owner" for p in permissions)
        ):
            raise Abort("Destination ACL is not a verified private user-only audience")
        actual = {p["id"] for p in permissions}
        if allowed is not None and not actual <= allowed:
            raise Abort("Destination ACL exceeds approved backup folder audience")
        return actual

    def directory(self, parent, name):
        found = self.find(parent, name)
        if not found or found["mimeType"] != FOLDER:
            raise Abort(
                "Expected existing Drive directory missing or not a real folder"
            )
        return found["id"]

    def destination(self, repo):
        migration = self.directory("root", MIGRATION[0])
        self.audience(migration)
        parent = self.directory(migration, MIGRATION[1])
        allowed = self.audience(parent)
        for part in ("github-backup", "cold-bundles", *repo.split("/")):
            parent = self.directory(parent, part)
            self.audience(parent, allowed)
        return parent, allowed


def matches(file, sha, size):
    return str(file.get("size")) == str(size) and file.get("sha256Checksum") == sha


def migrate(drive, repo, head, sha, size):
    parent, allowed = drive.destination(repo)
    name = f"{head}-{sha}.bundle"
    existing = drive.find(parent, name)
    if existing:
        drive.audience(existing["id"], allowed)
        if not matches(existing, sha, size):
            raise Abort(
                "Existing destination is not a verified exact match; no overwrite"
            )
        print(f"{repo}: matching Drive bundle already present, no write", flush=True)
        return
    with tempfile.TemporaryDirectory(prefix="cold-bundle-") as tmp:
        path = Path(tmp) / name
        key = f"r2bak:supabase-backups/github-backup/cold-bundles/{repo}/{name}"
        # rclone copyto writes just one local file; never sync the bucket.
        run(["rclone", "copyto", key, str(path)])
        with path.open("rb") as stream:
            if digest(stream) != (sha, size):
                raise Abort("Source length or SHA-256 does not match allowlist")
        verify_bundle(path, head, Path(tmp) / "readback.git")
        # Re-resolve against Drive before writing, including all path ACLs.
        if drive.destination(repo) != (parent, allowed) or drive.find(parent, name):
            raise Abort(
                "Destination changed during source verification; retry after review"
            )
        run(drive_cmd("copyto", parent, name, "--immutable", str(path)))
        uploaded = drive.find(parent, name)
        if not uploaded:
            raise Abort("Uploaded Drive object is not visible")
        drive.audience(uploaded["id"], allowed)
        if not matches(uploaded, sha, size) or drive_digest(parent, name) != (
            sha,
            size,
        ):
            raise Abort(
                "New Drive object's full readback or metadata failed verification"
            )
        print(
            f"{repo}: {size} bytes copied and verified by full Drive readback",
            flush=True,
        )


def main():
    os.umask(0o077)
    env = os.environ
    oauth = request(
        "https://oauth2.googleapis.com/token",
        data=dict(
            client_id=env["BACKUP_DRIVE_CLIENT_ID"],
            client_secret=env["BACKUP_DRIVE_CLIENT_SECRET"],
            refresh_token=env["BACKUP_DRIVE_REFRESH_TOKEN"],
            grant_type="refresh_token",
        ),
    )
    token = oauth["access_token"]
    end = datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(
        seconds=int(oauth["expires_in"]) - 60
    )
    env.update(
        RCLONE_CONFIG_GDRIVE_TYPE="drive",
        RCLONE_CONFIG_GDRIVE_CLIENT_ID=env["BACKUP_DRIVE_CLIENT_ID"],
        RCLONE_CONFIG_GDRIVE_CLIENT_SECRET=env["BACKUP_DRIVE_CLIENT_SECRET"],
        RCLONE_CONFIG_GDRIVE_SCOPE="drive",
        RCLONE_CONFIG_GDRIVE_TOKEN=json.dumps(
            dict(
                access_token=token,
                token_type="Bearer",
                refresh_token=env["BACKUP_DRIVE_REFRESH_TOKEN"],
                expiry=end.isoformat(),
            )
        ),
    )
    drive = Drive(token)
    for item in KEYS:
        migrate(drive, *item)


if __name__ == "__main__":
    try:
        main()
    except Abort as err:
        raise SystemExit(str(err)) from None
    except Exception as err:
        # No endpoint, account, paths, credentials, API payload or Git output.
        raise SystemExit(f"Cold bundle copy failed: {type(err).__name__}") from None
