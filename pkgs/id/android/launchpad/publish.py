#!/usr/bin/env python3
"""Usage: publish.py [--actions-run RUN_ID --sha SHA [--export-dir DIR]]

No arguments: the laptop fallback signer. Installed on the trusted
Fleet host, it scans for successful Deploy runs in
developing-today/code and publishes the newest pending one.

--actions-run: the workflow's own publish job, signing the unsigned
input artifact its android job just uploaded in the same run. The
release contract (assets, channel, never-replace) is identical;
only the artifact's provenance check differs, because the run is
still in progress. Signing entries come from the Secrets Door via
fetch_signing_secrets.py, never from GitHub secrets.

--export-dir: optional directory (only with --actions-run/--sha)
where the 6 prepared release artifacts are copied before the
temporary working directory is cleaned up, so CI can attest and
SBOM-scan the final signed artifacts.

Never checks out, imports or executes anything from a workflow
artifact or a release tag.
"""

import base64
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import zipfile

REPO = "developing-today/code"
WORKFLOW = ".github/workflows/id-explorer-deploy.yml"
ARTIFACT = "id-launchpad-android-input"
CHANNEL = "id-launchpad-android"
PACKAGE = "today.developing.id.launchpad"
PROPERTIES = "pkgs/id/android/launchpad/release.properties"
SIGNER = Path(__file__).resolve().with_name("sign-apk.sh")
VERSION = r"(?:0|[1-9][0-9]{0,8})(?:\.(?:0|[1-9][0-9]{0,8})){2}"
SHA = r"[0-9a-f]{40}"
LIMITS = {"REVISION": 41, "release-unsigned.apk": 128 << 20, "id-launchpad-web.tar.gz": 256 << 20}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def api(path, *, optional=False):
    result = subprocess.run(
        ["gh", "api", f"repos/{REPO}/{path}"], capture_output=True, check=False,
    )
    if result.returncode:
        # A parsed 404 response is the one optional miss. Empty or malformed
        # stdout, and any other API error, must surface the command failure --
        # not a JSONDecodeError that hides what gh actually said.
        try:
            payload = json.loads(result.stdout)
        except json.JSONDecodeError:
            payload = None
        if optional and isinstance(payload, dict) and payload.get("status") in ("404", 404):
            return None
        stderr = (result.stderr or b"").decode("utf-8", "replace").strip()
        detail = stderr.splitlines()[-1] if stderr else "no stderr"
        raise ValueError(f"gh api {path} failed with exit {result.returncode}: {detail}")
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError as exc:
        raise ValueError(f"gh api {path} returned invalid JSON") from exc


def release(*args):
    subprocess.run(["gh", "release", *args, "--repo", REPO], check=True)


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def trusted(run, artifact):
    if not isinstance(run, dict) or not isinstance(artifact, dict):
        return False
    origin = artifact.get("workflow_run")
    repo = run.get("repository")
    head_repo = run.get("head_repository")
    head_sha = run.get("head_sha")
    size = artifact.get("size_in_bytes")
    if (
        not isinstance(origin, dict)
        or not isinstance(repo, dict)
        or not isinstance(head_repo, dict)
        or not isinstance(head_sha, str)
        or type(size) is not int
    ):
        return False
    return (
        run.get("path") == WORKFLOW
        and run.get("status") == "completed"
        and run.get("conclusion") == "success"
        and repo.get("full_name") == REPO
        and head_repo.get("full_name") == REPO
        and run.get("id") == origin.get("id")
        and head_sha == origin.get("head_sha")
        and bool(re.fullmatch(SHA, head_sha))
        and artifact.get("name") == ARTIFACT
        and artifact.get("expired") is False
        and 0 < size <= sum(LIMITS.values()) + 65536
        and (
            (run.get("event") in ("push", "workflow_dispatch") and run.get("head_branch") == "main")
            or run.get("event") == "release"
        )
    )


def version_at(sha):
    data = api(f"contents/{PROPERTIES}?ref={sha}")
    try:
        raw_content = data["content"]
        props = base64.b64decode(raw_content, validate=False).decode("ascii")
    except (KeyError, TypeError, ValueError, UnicodeDecodeError) as exc:
        raise ValueError("Invalid release.properties") from exc
    match = re.fullmatch(r"versionCode=([1-9][0-9]{0,9})\nversionName=(" + VERSION + r")\n?", props)
    require(match and int(match[1]) <= 2100000000, "Invalid release.properties")
    return int(match[1]), match[2]


def unpack(path, out, expected, sha):
    require(isinstance(expected, str) and "sha256:" + digest(path) == expected, "GitHub artifact digest mismatch")
    with zipfile.ZipFile(path) as z:
        require(sorted(z.namelist()) == sorted(LIMITS), "Unexpected release inputs")
        for name, bound in LIMITS.items():
            info = z.getinfo(name)
            require(0 < info.file_size <= bound, "Bad input size")
            with z.open(name) as member:
                data = member.read(bound + 1)
            require(len(data) == info.file_size and 0 < len(data) <= bound, "Bad input size")
            (out / name).write_bytes(data)
    require((out / "REVISION").read_text(encoding="utf-8", errors="strict") == sha + "\n", "Wrong workflow revision")


def read_channel(info):
    if not info:
        return None
    require(not info["draft"] and not info["prerelease"], "Unexpected channel type")
    meta = next((a for a in info["assets"] if a["name"] == "latest.json"), None)
    if not meta:
        # An interrupted clobber can remove latest.json. Never treat a missing
        # pointer as permission to forget the last verified Android version.
        meta = next((a for a in info["assets"] if a["name"] == "previous.json"), None)
    require(meta and 0 < meta["size"] <= 4096, "Incomplete update channel")
    raw = subprocess.check_output([
        "gh", "api", "-H", "Accept: application/octet-stream",
        f"repos/{REPO}/releases/assets/{meta['id']}",
    ])
    require("sha256:" + hashlib.sha256(raw).hexdigest() == meta["digest"], "Bad channel digest")
    try:
        value = json.loads(raw)
    except json.JSONDecodeError as exc:
        raise ValueError("Invalid channel") from exc
    require(
        isinstance(value, dict)
        and value.get("schema") == 1
        and value.get("package") == PACKAGE
        and type(value.get("versionCode")) is int
        and 0 < value["versionCode"] <= 2100000000
        and isinstance(value.get("versionName"), str)
        and re.fullmatch(VERSION, value["versionName"])
        and isinstance(value.get("commit"), str)
        and re.fullmatch(SHA, value["commit"]),
        "Invalid channel",
    )
    return value


def latest_pointer_missing(info):
    """True when the channel release exists but its public pointer is gone.

    An interrupted clobber can remove latest.json while previous.json
    survives. That state is repairable; a healthy channel is not touched.
    """
    return bool(info) and not any(a["name"] == "latest.json" for a in info["assets"])


def repair_latest_pointer(channel, value, work):
    """Restore a missing latest.json from the verified channel value.

    Only the pointer is re-uploaded: numbered release assets are never
    signed, replaced, or re-uploaded here. The restored pointer must
    read back through the same channel validation before this returns.
    """
    require(latest_pointer_missing(channel), "Latest pointer is not missing")
    meta = work / "latest.json"
    meta.write_text(json.dumps(value, indent=2) + "\n")
    release("upload", CHANNEL, str(meta), "--clobber")
    require(read_channel(api(f"releases/tags/{CHANNEL}")) == value,
            "Channel repair verification failed")
    print(f"Repaired missing latest.json for {value['versionName']}")


def advances(before, code, name):
    if before is None:
        return True
    if before["versionCode"] > code:
        return False
    if before["versionCode"] == code:
        require(before["versionName"] == name, "Android version code reused")
        return False
    require(tuple(map(int, name.split("."))) > tuple(map(int, before["versionName"].split("."))),
            "Release version must increase")
    return True


def generate_sbom(signed, web, code, name, sha, out_path):
    """Generate a CycloneDX 1.5 SBOM for the signed APK (syft if available, else manifest SBOM)."""
    syft = shutil.which("syft")
    if syft:
        subprocess.run([syft, f"file:{signed}", "-o", f"cyclonedx-json={out_path}"], check=True)
        return out_path
    sbom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "version": 1,
        "metadata": {
            "component": {
                "type": "application",
                "name": PACKAGE,
                "version": name,
                "properties": [
                    {"name": "android:versionCode", "value": str(code)},
                    {"name": "vcs:commit", "value": sha},
                    {"name": "sbom:generator", "value": "publish.py-manifest-fallback"},
                ],
                "hashes": [{"alg": "SHA-256", "content": digest(signed)}],
            }
        },
        "components": [
            {
                "type": "file",
                "bom-ref": signed.name,
                "name": signed.name,
                "version": name,
                "hashes": [{"alg": "SHA-256", "content": digest(signed)}],
            },
            {
                "type": "library",
                "bom-ref": web.name,
                "name": web.name,
                "version": name,
                "hashes": [{"alg": "SHA-256", "content": digest(web)}],
            },
        ],
    }
    out_path.write_text(json.dumps(sbom, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return out_path


def generate_receipt(signed, web, sbom, code, name, sha, out_path):
    """Emit a deterministic provenance receipt binding the signed APK, web bundle, and SBOM."""
    receipt = {
        "schema": "id.launchpad.apk.receipt/v1",
        "package": PACKAGE,
        "versionCode": code,
        "versionName": name,
        "commit": sha,
        "apk": {"name": signed.name, "sha256": digest(signed), "size": signed.stat().st_size},
        "web": {"name": web.name, "sha256": digest(web), "size": web.stat().st_size},
        "sbom": {"name": sbom.name, "sha256": digest(sbom), "format": "cyclonedx-json"},
    }
    out_path.write_text(json.dumps(receipt, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    return out_path


def prepare(work, code, name, sha):
    unsigned = work / "release-unsigned.apk"
    aapt = Path(os.environ["ANDROID_BUILD_TOOLS"]) / "aapt"
    line = subprocess.check_output([aapt, "dump", "badging", unsigned], text=True).splitlines()[0]
    require(line.startswith(f"package: name='{PACKAGE}' versionCode='{code}' versionName='{name}' "),
            "APK does not match release.properties")
    signed = work / f"ID-Launchpad-{name}.apk"
    subprocess.run(["bash", SIGNER, "release", unsigned, signed], check=True)
    size = signed.stat().st_size
    require(0 < size <= LIMITS["release-unsigned.apk"], "Signed APK size out of range")
    web = (work / "id-launchpad-web.tar.gz").rename(work / f"ID-Launchpad-web-{name}.tar.gz")
    sbom = generate_sbom(signed, web, code, name, sha, work / f"ID-Launchpad-{name}.apk.cdx.json")
    receipt = generate_receipt(signed, web, sbom, code, name, sha, work / f"ID-Launchpad-{name}.receipt.json")
    meta = work / "latest.json"
    meta.write_text(json.dumps({
        "schema": 1, "package": PACKAGE, "versionCode": code, "versionName": name,
        "commit": sha, "sha256": digest(signed), "size": size,
        "sbom": sbom.name, "sbomSha256": digest(sbom),
        "receipt": receipt.name, "receiptSha256": digest(receipt),
    }, indent=2) + "\n")
    checks = work / "SHA256SUMS"
    checks.write_text("".join(f"{digest(p)}  {p.name}\n" for p in [signed, web, sbom, receipt, meta]))
    return [signed, web, sbom, receipt, checks, meta]


def missing_assets(info, files):
    """Retry partial uploads. Versioned releases are strictly append-only."""
    assets = {a["name"]: a for a in info["assets"]}
    require(not info["draft"] and not info["prerelease"], "Only stable releases are supported")
    require(not any(n.endswith(".apk") and n != files[0].name for n in assets), "Extra APK in release")
    for p in files:
        if p.name in assets:
            a = assets[p.name]
            require(a["digest"] == "sha256:" + digest(p) and a["size"] == p.stat().st_size,
                    f"Refusing to replace {p.name}")
    return [str(p) for p in files if p.name not in assets]


def list_artifacts():
    """Read every page so pending receipts cannot be hidden by newer artifacts."""
    result = []
    page = 1
    while True:
        items = api(
            f"actions/artifacts?name={ARTIFACT}&per_page=100&page={page}"
        )["artifacts"]
        result.extend(items)
        if len(items) < 100:
            return result
        page += 1


def pending_artifacts(artifacts, done):
    """Keep the existing newest-first processing order across all pages."""
    return sorted(
        (item for item in artifacts if str(item["id"]) not in done and not item["expired"]),
        key=lambda item: item["id"],
        reverse=True,
    )


def check_tag(tag, sha):
    require(api(f"commits/{tag}")["sha"] == sha, "Version tag points at a different commit")


def publish(files, name, sha, run):
    tag = "id-launchpad-v" + name
    title = "ID Launchpad " + name
    url = f"https://github.com/{REPO}/releases/download/{tag}/{files[0].name}"
    notes = (f"[Install ID Launchpad {name} for Android]({url})\n\n"
             f"[Launch in a browser](https://id-launchpad.developing-today.workers.dev/) · "
             f"[Build and Worker deployments](https://github.com/{REPO}/actions/runs/{run})")
    info = api(f"releases/tags/{tag}", optional=True)
    if info:
        check_tag(tag, sha)
        pending = missing_assets(info, files)
        if pending:
            release("upload", tag, *pending)
    else:
        if api(f"git/ref/tags/{tag}", optional=True):
            check_tag(tag, sha)
        release("create", tag, "--target", sha, "--latest=false", "--title", title,
                "--notes", notes, *map(str, files))
    check_tag(tag, sha)
    require(not missing_assets(api(f"releases/tags/{tag}"), files), "Incomplete GitHub release")
    meta = files[-1]
    value = json.loads(meta.read_text())
    channel = api(f"releases/tags/{CHANNEL}", optional=True)
    if channel:
        current = read_channel(channel)
        if not advances(current, value["versionCode"], name):
            # Same version, but the public pointer was lost to an
            # interrupted clobber: restore it from the verified value
            # instead of leaving the fixed URL missing (#30577). A
            # healthy same-version channel remains a no-op, and an
            # older artifact never repairs over a newer channel.
            if (latest_pointer_missing(channel)
                    and current["versionCode"] == value["versionCode"]
                    and current["versionName"] == name
                    and current["commit"] == sha):
                repair_latest_pointer(channel, current, meta.parent)
            return
        if any(a["name"] == "latest.json" for a in channel["assets"]):
            previous = meta.with_name("previous.json")
            previous.write_text(json.dumps(current) + "\n")
            release("upload", CHANNEL, str(previous), "--clobber")
        release("edit", CHANNEL, "--notes", notes, "--latest=false")
        release("upload", CHANNEL, str(meta), "--clobber")
    else:
        release("create", CHANNEL, "--target", sha, "--latest=false", "--title",
                "ID Launchpad Android updates", "--notes", notes, str(meta))
    require(read_channel(api(f"releases/tags/{CHANNEL}")) == value, "Channel verification failed")
    print(f"Published and verified {url}")


def actions_artifact(artifacts, run_id, sha):
    """The one unsigned-input artifact of this run, or fail closed."""
    matches = [
        item for item in artifacts
        if isinstance(item, dict)
        and item.get("name") == ARTIFACT
        and item.get("expired") is False
        and isinstance(item.get("workflow_run"), dict)
        and item["workflow_run"].get("id") == run_id
        and item["workflow_run"].get("head_sha") == sha
        and type(item.get("size_in_bytes")) is int
        and 0 < item["size_in_bytes"] <= sum(LIMITS.values()) + 65536
    ]
    require(len(matches) == 1, "Expected exactly one unsigned signing input in this run")
    return matches[0]


def export_prepared_files(files, export_dir):
    """Copy prepared release artifacts into export_dir before TemporaryDirectory exits."""
    dest = Path(export_dir)
    dest.mkdir(parents=True, exist_ok=True)
    exported = []
    for src in files:
        target = dest / src.name
        shutil.copy2(src, target)
        exported.append(target)
    return exported


def actions_main(run_id, sha, export_dir=None):
    """Publish this run's artifact. Mirrors the laptop loop's checks:
    main ancestry, monotonic channel, append-only numbered release.
    A channel already at this version is a verified no-op, which is
    what makes the laptop fallback safe to wake up afterwards."""
    require(api(f"compare/{sha}...main?per_page=1")["status"] in ("ahead", "identical"),
            "Run is not on main")
    code, name = version_at(sha)
    channel = api(f"releases/tags/{CHANNEL}", optional=True)
    before = read_channel(channel)
    if not advances(before, code, name):
        if (before and latest_pointer_missing(channel)
                and before["versionCode"] == code
                and before["versionName"] == name
                and before["commit"] == sha):
            with tempfile.TemporaryDirectory() as tmp:
                repair_latest_pointer(channel, before, Path(tmp))
        else:
            print(f"Channel already serves {before['versionName']} "
                  f"({before['versionCode']}); nothing to publish")
        return
    if before:
        require(api(f"compare/{before['commit']}...{sha}?per_page=1")["status"] == "ahead",
                "Refusing an older or unrelated build")
    item = actions_artifact(
        api(f"actions/runs/{run_id}/artifacts?per_page=100")["artifacts"], run_id, sha)
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        path = work / "input.zip"
        with path.open("wb") as f:
            subprocess.run(["gh", "api", f"repos/{REPO}/actions/artifacts/{item['id']}/zip"],
                           check=True, stdout=f)
        unpack(path, work, item["digest"], sha)
        files = prepare(work, code, name, sha)
        publish(files, name, sha, run_id)
        if export_dir is not None:
            export_prepared_files(files, export_dir)


USAGE = "Usage: publish.py [--actions-run RUN_ID --sha SHA [--export-dir DIR]]"


def parse_actions_args(argv):
    """Strict #3352 CLI parser for actions mode; returns (run_id, sha, export_dir) or None for laptop mode."""
    if len(argv) == 1:
        return None
    if len(argv) not in (5, 7) or argv[1] != "--actions-run" or argv[3] != "--sha":
        sys.exit(USAGE)
    run_id, sha = argv[2], argv[4]
    if not run_id.isdigit() or not re.fullmatch(SHA, sha):
        sys.exit(USAGE)
    export_dir = None
    if len(argv) == 7:
        if argv[5] != "--export-dir":
            sys.exit(USAGE)
        raw_export = argv[6]
        if not raw_export or not raw_export.strip() or "\x00" in raw_export or raw_export.startswith("-"):
            sys.exit(USAGE)
        export_dir = Path(raw_export)
    return int(run_id), sha, export_dir


def main():
    parsed = parse_actions_args(sys.argv)
    if parsed is not None:
        run_id, sha, export_dir = parsed
        actions_main(run_id, sha, export_dir=export_dir)
        return
    state = Path.home() / ".local/state/id-launchpad"
    state.mkdir(parents=True, exist_ok=True)
    last = state / "published"
    done = set(last.read_text().split()) if last.exists() else set()
    artifacts = list_artifacts()
    # Keep receipts only while GitHub still retains their artifacts. A rerun of
    # an older commit can finish after the next version, so process all pages
    # newest-first rather than allowing newer completed items to hide it.
    done.intersection_update(str(a["id"]) for a in artifacts)
    for item in pending_artifacts(artifacts, done):
        run = api(f"actions/runs/{item['workflow_run']['id']}")
        if not trusted(run, item):
            continue
        sha = run["head_sha"]
        require(api(f"compare/{sha}...main?per_page=1")["status"] in ("ahead", "identical"),
                "Run is not on main")
        code, name = version_at(sha)
        if run["event"] == "release":
            check_tag("id-launchpad-v" + name, sha)
        channel = api(f"releases/tags/{CHANNEL}", optional=True)
        before = read_channel(channel)
        if advances(before, code, name):
            if before:
                require(api(f"compare/{before['commit']}...{sha}?per_page=1")["status"] == "ahead",
                        "Refusing an older or unrelated build")
            with tempfile.TemporaryDirectory() as tmp:
                work = Path(tmp)
                path = work / "input.zip"
                with path.open("wb") as f:
                    subprocess.run(["gh", "api", f"repos/{REPO}/actions/artifacts/{item['id']}/zip"],
                                   check=True, stdout=f)
                unpack(path, work, item["digest"], sha)
                files = prepare(work, code, name, sha)
                publish(files, name, sha, run["id"])
        elif (before and latest_pointer_missing(channel)
                and before["versionCode"] == code
                and before["versionName"] == name
                and before["commit"] == sha):
            # The trusted artifact matches the verified previous
            # pointer, but latest.json itself is missing: restore the
            # public pointer without a version bump (#30577). Older
            # or unrelated artifacts fall through as a plain no-op,
            # and malformed previous metadata already failed closed
            # in read_channel above.
            with tempfile.TemporaryDirectory() as tmp:
                repair_latest_pointer(channel, before, Path(tmp))
        tmp = last.with_suffix(".tmp")
        done.add(str(item["id"]))
        tmp.write_text("\n".join(sorted(done)) + "\n")
        tmp.replace(last)
        break


if __name__ == "__main__":
    main()
