#!/usr/bin/env python3
"""Import the weekly ChatGPT export's native IDs and explicit Fleet assignments.

CLI contract: --export-root PATH, --mapping PATH, and --out-dir DIR are
optional value flags; anything else is a usage error (exit 2). Parse the
whole command line before reading files, creating locks, writing outputs,
or starting another process. No network or subprocess is used.

R3 (#2072/#16909): ChatGPT owns conversation_id; the Fleet queue owns
asg_ assigned session IDs. The importer joins only through an explicit
mapping JSONL row and never guesses from worker names or timestamps.
"""

from __future__ import annotations

import argparse
import datetime as dt
import hashlib
import json
import math
import os
import re
import sys
import tempfile
import zipfile
from pathlib import Path
from typing import Any

SERVICE = "chatgpt"
SOURCE = "file-export/chatgpt-usage-laptop"
MAX_EXPORT_AGE_SECONDS = 10 * 24 * 60 * 60
MAX_SHARD_BYTES = 256 * 1024 * 1024
ASSIGNED_ID = re.compile(r"^asg_[0-9a-f]{32}$")
EXIT_CODES = {
    "ok": 0,
    "export-missing": 3,
    "export-stale": 4,
    "mapping-missing": 5,
    "mapping-incomplete": 6,
    "export-invalid": 7,
    "mapping-invalid": 8,
}


class ImportFailure(Exception):
    def __init__(self, status: str, detail: str):
        super().__init__(detail)
        self.status = status
        self.detail = detail


def utc_now() -> dt.datetime:
    return dt.datetime.now(dt.timezone.utc)


def iso(value: dt.datetime) -> str:
    return (
        value.astimezone(dt.timezone.utc)
        .isoformat(timespec="seconds")
        .replace("+00:00", "Z")
    )


def _home(env: dict[str, str]) -> Path:
    home = env.get("HOME")
    if not home or not home.strip():
        raise ImportFailure(
            "export-invalid",
            "HOME is unset or empty; explicit input and output paths are required",
        )
    return Path(home)


def _resolve_paths(
    args: argparse.Namespace, env: dict[str, str]
) -> tuple[Path, Path, Path]:
    configured = (
        args.export_root or env.get("CHATGPT_USAGE_EXPORT_ROOT"),
        args.mapping or env.get("CHATGPT_USAGE_MAPPING_FILE"),
        args.out_dir or env.get("CHATGPT_USAGE_OUT_DIR"),
    )
    needs_home = any(
        value is None or str(value).startswith("~") for value in configured
    )
    home = _home(env) if needs_home else None
    base = (home / "atlas" / "chatgpt-usage-export") if home else None

    def path_arg(value: str | Path | None, env_name: str, default: Path | None) -> Path:
        raw_value = value if value is not None else env.get(env_name)
        if raw_value is None:
            if default is None:
                raise ImportFailure(
                    "export-invalid", f"{env_name}: no default path is available"
                )
            return default
        raw = str(raw_value)
        if raw == "~":
            if home is None:
                return _home(env)
            return home
        if raw.startswith("~/"):
            if home is None:
                return _home(env) / raw[2:]
            return home / raw[2:]
        return Path(raw)

    return (
        path_arg(
            args.export_root,
            "CHATGPT_USAGE_EXPORT_ROOT",
            base / "inbox" if base else None,
        ),
        path_arg(
            args.mapping,
            "CHATGPT_USAGE_MAPPING_FILE",
            base / "mapping.jsonl" if base else None,
        ),
        path_arg(args.out_dir, "CHATGPT_USAGE_OUT_DIR", base if base else None),
    )


def parser() -> argparse.ArgumentParser:
    value = argparse.ArgumentParser(
        description="Import ChatGPT conversation IDs linked to Fleet assigned sessions"
    )
    value.add_argument(
        "--export-root",
        metavar="PATH",
        help="weekly export ZIP, unpacked export directory, or inbox directory",
    )
    value.add_argument(
        "--mapping",
        metavar="PATH",
        help="JSONL map from conversation_id to an asg_ session ID",
    )
    value.add_argument(
        "--out-dir", metavar="DIR", help="directory for latest.json and history.jsonl"
    )
    return value


def discover_export(root: Path) -> Path:
    if not root.exists():
        raise ImportFailure(
            "export-missing", f"weekly export input does not exist: {root}"
        )
    if root.is_file():
        if root.suffix.lower() not in {".zip", ".json"}:
            raise ImportFailure(
                "export-invalid", f"unsupported export file type: {root.name}"
            )
        return root
    if not root.is_dir():
        raise ImportFailure(
            "export-invalid", f"export input is not a regular file or directory: {root}"
        )
    archives = sorted(
        (p for p in root.glob("*.zip") if p.is_file()),
        key=lambda p: (p.stat().st_mtime_ns, p.name),
    )
    if archives:
        return archives[-1]
    shards = sorted(p for p in root.glob("conversations*.json") if p.is_file())
    if shards:
        return root
    raise ImportFailure(
        "export-missing",
        f"no ChatGPT export ZIP or conversations*.json shards in {root}",
    )


def _decode_shard(name: str, raw: bytes) -> list[dict[str, Any]]:
    try:
        decoded = json.loads(raw)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ImportFailure(
            "export-invalid", f"{name}: invalid JSON: {error}"
        ) from error
    if not isinstance(decoded, list):
        raise ImportFailure(
            "export-invalid", f"{name}: expected a JSON array of conversations"
        )
    conversations: list[dict[str, Any]] = []
    for index, value in enumerate(decoded):
        if not isinstance(value, dict):
            raise ImportFailure(
                "export-invalid", f"{name}[{index}]: conversation is not an object"
            )
        conversation_id = value.get("conversation_id") or value.get("id")
        if not isinstance(conversation_id, str) or not conversation_id.strip():
            raise ImportFailure(
                "export-invalid", f"{name}[{index}]: missing conversation_id/id"
            )
        conversation_id = conversation_id.strip()
        mapping = value.get("mapping", {})
        if mapping is not None and not isinstance(mapping, dict):
            raise ImportFailure(
                "export-invalid", f"{name}[{index}].mapping: expected an object"
            )
        models: set[str] = set()
        message_count = 0
        last_seen: str | None = None
        current = value.get("current_node")
        seen_nodes: set[str] = set()
        while (
            isinstance(mapping, dict)
            and isinstance(current, str)
            and current not in seen_nodes
        ):
            seen_nodes.add(current)
            node = mapping.get(current)
            if not isinstance(node, dict):
                break
            message = node.get("message")
            if isinstance(message, dict):
                message_count += 1
                metadata = message.get("metadata")
                model = (
                    metadata.get("model_slug") if isinstance(metadata, dict) else None
                )
                if isinstance(model, str) and model.strip():
                    models.add(model.strip())
                timestamp_iso = normalize_timestamp(message.get("create_time"))
                if timestamp_iso and (last_seen is None or timestamp_iso > last_seen):
                    last_seen = timestamp_iso
            current = node.get("parent")
        created = normalize_timestamp(value.get("create_time"))
        updated = normalize_timestamp(value.get("update_time")) or last_seen or created
        conversations.append(
            {
                "conversationId": conversation_id,
                "createdAt": created,
                "lastSeenAt": updated,
                "models": sorted(models),
                "messageCount": message_count,
            }
        )
    return conversations


def normalize_timestamp(value: Any) -> str | None:
    if isinstance(value, bool):
        return None
    if isinstance(value, (int, float)) and math.isfinite(value):
        try:
            return iso(dt.datetime.fromtimestamp(float(value), dt.timezone.utc))
        except (OverflowError, OSError, ValueError):
            return None
    if isinstance(value, str):
        raw = value.strip()
        if not raw:
            return None
        try:
            parsed = dt.datetime.fromisoformat(raw.replace("Z", "+00:00"))
        except ValueError:
            return None
        if parsed.tzinfo is None:
            parsed = parsed.replace(tzinfo=dt.timezone.utc)
        return iso(parsed)
    return None


def read_conversations(root: Path) -> list[dict[str, Any]]:
    shards: list[tuple[str, bytes]] = []
    if root.is_file() and root.suffix.lower() == ".zip":
        try:
            with zipfile.ZipFile(root) as archive:
                infos = sorted(
                    (
                        info
                        for info in archive.infolist()
                        if not info.is_dir()
                        and Path(info.filename).name.startswith("conversations")
                        and Path(info.filename).name.endswith(".json")
                    ),
                    key=lambda info: info.filename,
                )
                if not infos:
                    raise ImportFailure(
                        "export-invalid", f"{root}: no conversations*.json shards"
                    )
                total_bytes = 0
                for info in infos:
                    if info.file_size > MAX_SHARD_BYTES:
                        raise ImportFailure(
                            "export-invalid",
                            f"{info.filename}: shard exceeds the size limit",
                        )
                    total_bytes += info.file_size
                    if total_bytes > MAX_SHARD_BYTES * 4:
                        raise ImportFailure(
                            "export-invalid",
                            "export exceeds the uncompressed size limit",
                        )
                    shards.append((f"{root.name}!{info.filename}", archive.read(info)))
        except ImportFailure:
            raise
        except (OSError, zipfile.BadZipFile, RuntimeError) as error:
            raise ImportFailure(
                "export-invalid", f"cannot read export ZIP {root}: {error}"
            ) from error
    elif root.is_file() and root.suffix.lower() == ".json":
        try:
            if root.stat().st_size > MAX_SHARD_BYTES:
                raise ImportFailure(
                    "export-invalid", f"{root.name}: shard exceeds the size limit"
                )
            raw = root.read_bytes()
        except ImportFailure:
            raise
        except OSError as error:
            raise ImportFailure(
                "export-invalid", f"cannot read {root}: {error}"
            ) from error
        shards.append((root.name, raw))
    elif root.is_dir():
        files = sorted(p for p in root.glob("conversations*.json") if p.is_file())
        for path in files:
            try:
                raw = path.read_bytes()
            except OSError as error:
                raise ImportFailure(
                    "export-invalid", f"cannot read {path}: {error}"
                ) from error
            if len(raw) > MAX_SHARD_BYTES:
                raise ImportFailure(
                    "export-invalid", f"{path.name}: shard exceeds the size limit"
                )
            shards.append((path.name, raw))
    else:
        raise ImportFailure("export-invalid", f"unsupported export root: {root}")
    conversations: list[dict[str, Any]] = []
    seen: set[str] = set()
    for name, raw in shards:
        for conversation in _decode_shard(name, raw):
            conversation_id = conversation["conversationId"]
            if conversation_id in seen:
                raise ImportFailure(
                    "export-invalid",
                    f"duplicate conversation id in export: {conversation_id}",
                )
            seen.add(conversation_id)
            conversations.append(conversation)
    if not conversations:
        raise ImportFailure(
            "export-invalid", "export contains no conversations with stable IDs"
        )
    return conversations


def read_mapping(path: Path) -> tuple[dict[str, dict[str, str]], str]:
    try:
        mapping_bytes = path.read_bytes()
        text = mapping_bytes.decode("utf-8")
    except FileNotFoundError as error:
        raise ImportFailure(
            "mapping-missing", f"assignment mapping file does not exist: {path}"
        ) from error
    except (OSError, UnicodeDecodeError) as error:
        raise ImportFailure(
            "mapping-invalid", f"cannot read assignment mapping {path}: {error}"
        ) from error
    mapping: dict[str, dict[str, str]] = {}
    for line_number, raw_line in enumerate(text.splitlines(), start=1):
        line = raw_line.strip()
        if not line:
            continue
        try:
            value = json.loads(line)
        except json.JSONDecodeError as error:
            raise ImportFailure(
                "mapping-invalid", f"{path}:{line_number}: invalid JSON: {error}"
            ) from error
        if not isinstance(value, dict):
            raise ImportFailure(
                "mapping-invalid", f"{path}:{line_number}: expected an object"
            )
        conversation_id = value.get("conversation_id")
        assigned_id = value.get("assigned_session_id")
        worker_id = value.get("worker_id")
        if not isinstance(conversation_id, str) or not conversation_id.strip():
            raise ImportFailure(
                "mapping-invalid", f"{path}:{line_number}: conversation_id is required"
            )
        if not isinstance(assigned_id, str) or not ASSIGNED_ID.fullmatch(assigned_id):
            raise ImportFailure(
                "mapping-invalid",
                f"{path}:{line_number}: assigned_session_id must be an R1 asg_ id",
            )
        if not isinstance(worker_id, str) or not worker_id.strip():
            raise ImportFailure(
                "mapping-invalid", f"{path}:{line_number}: worker_id is required"
            )
        conversation_id = conversation_id.strip()
        if conversation_id in mapping:
            raise ImportFailure(
                "mapping-invalid",
                f"{path}:{line_number}: duplicate conversation_id {conversation_id}",
            )
        mapping[conversation_id] = {
            "assignedSessionId": assigned_id,
            "workerId": worker_id.strip(),
        }
    if not mapping:
        raise ImportFailure("mapping-missing", f"assignment mapping is empty: {path}")
    return mapping, hashlib.sha256(mapping_bytes).hexdigest()


def match_conversations(
    conversations: list[dict[str, Any]], mapping: dict[str, dict[str, str]]
) -> list[dict[str, Any]]:
    exported = {item["conversationId"] for item in conversations}
    mapped = set(mapping)
    missing = sorted(exported - mapped)
    extra = sorted(mapped - exported)
    if missing or extra:
        details = []
        if missing:
            details.append(
                f"unmapped export conversation ids: {', '.join(missing[:20])}"
            )
        if extra:
            details.append(f"mapping ids absent from export: {', '.join(extra[:20])}")
        raise ImportFailure("mapping-incomplete", "; ".join(details))
    return [
        {**conversation, **mapping[conversation["conversationId"]]}
        for conversation in conversations
    ]


def hash_export(root: Path) -> str:
    digest = hashlib.sha256()
    if root.is_file():
        paths = [root]
        prefix = root.name
    else:
        paths = sorted(p for p in root.glob("conversations*.json") if p.is_file())
        prefix = ""
    for path in paths:
        relative = path.name if not prefix else path.relative_to(root).as_posix()
        digest.update(relative.encode("utf-8"))
        digest.update(b"\0")
        with path.open("rb") as source:
            for chunk in iter(lambda: source.read(1024 * 1024), b""):
                digest.update(chunk)
    return digest.hexdigest()


def file_export_time(root: Path) -> dt.datetime:
    try:
        if root.is_dir():
            files = sorted(p for p in root.glob("conversations*.json") if p.is_file())
            if not files:
                raise ImportFailure(
                    "export-missing", f"no conversations*.json shards in {root}"
                )
            modified = max(path.stat().st_mtime for path in files)
        else:
            modified = root.stat().st_mtime
        return dt.datetime.fromtimestamp(modified, dt.timezone.utc)
    except ImportFailure:
        raise
    except OSError as error:
        raise ImportFailure(
            "export-invalid", f"cannot stat export {root}: {error}"
        ) from error


def atomic_write(path: Path, text: str) -> None:
    path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    fd, temp_name = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as target:
            target.write(text)
            target.flush()
            os.fsync(target.fileno())
        os.chmod(temp_name, 0o600)
        os.replace(temp_name, path)
    except BaseException:
        try:
            os.unlink(temp_name)
        except OSError:
            pass
        raise


def write_document(out_dir: Path, document: dict[str, Any]) -> None:
    out_dir.mkdir(mode=0o700, parents=True, exist_ok=True)
    serialized = json.dumps(document, sort_keys=True, separators=(",", ":")) + "\n"
    atomic_write(out_dir / "latest.json", serialized)
    history_fd = os.open(
        out_dir / "history.jsonl", os.O_APPEND | os.O_CREAT | os.O_WRONLY, 0o600
    )
    os.fchmod(history_fd, 0o600)
    with os.fdopen(history_fd, "a", encoding="utf-8") as history:
        history.write(serialized)
        history.flush()
        os.fsync(history.fileno())


def failure(status: str, detail: str, now: dt.datetime) -> dict[str, Any]:
    return {
        "service": SERVICE,
        "source": SOURCE,
        "status": status,
        "attemptedAt": iso(now),
        "detail": detail,
        "sessions": [],
    }


def run(
    args: argparse.Namespace,
    env: dict[str, str] | None = None,
    now: dt.datetime | None = None,
) -> tuple[int, tuple[Path | None, dict[str, Any]]]:
    env = env if env is not None else dict(os.environ)
    now = now or utc_now()
    try:
        export_root, mapping_path, out_dir = _resolve_paths(args, env)
        export_file = discover_export(export_root)
        exported_at = file_export_time(export_file)
        age = (now - exported_at).total_seconds()
        if age > MAX_EXPORT_AGE_SECONDS:
            raise ImportFailure(
                "export-stale",
                f"latest export is {int(age // 86400)} days old (limit {MAX_EXPORT_AGE_SECONDS // 86400} days): {export_file}",
            )
        conversations = read_conversations(export_file)
        mapping, mapping_hash = read_mapping(mapping_path)
        sessions = match_conversations(conversations, mapping)
        content_hash = hash_export(export_file)
        document = {
            "service": SERVICE,
            "source": SOURCE,
            "status": "ok",
            "measuredAt": iso(now),
            "exportedAt": iso(exported_at),
            "exportName": export_file.name,
            "exportSha256": content_hash,
            "mappingSha256": mapping_hash,
            "identityKey": "conversation_id-to-assigned_session_id",
            "sessions": sessions,
            "totals": {
                "conversations": len(conversations),
                "mapped": len(sessions),
                "messages": sum(item["messageCount"] for item in sessions),
                "modelIds": sorted(
                    {model for item in sessions for model in item["models"]}
                ),
                "tokenUsage": None,
            },
        }
        return EXIT_CODES["ok"], (out_dir, document)
    except ImportFailure as error:
        try:
            _, _, out_dir = _resolve_paths(args, env)
        except ImportFailure:
            # The command has no usable HOME and no explicit output path;
            # report the configuration error without attempting a write.
            document = failure(error.status, error.detail, now)
            return EXIT_CODES.get(error.status, 9), (None, document)
        document = failure(error.status, error.detail, now)
        return EXIT_CODES.get(error.status, 9), (out_dir, document)


def main(argv: list[str] | None = None) -> int:
    args = parser().parse_args(argv)
    code, result = run(args)
    out_dir, document = result
    if out_dir is not None:
        write_document(out_dir, document)
    print(json.dumps(document, sort_keys=True))
    return code


if __name__ == "__main__":
    raise SystemExit(main())
