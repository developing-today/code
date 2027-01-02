"""Host-only CHIP-8 overlay schema and archive-binding validator."""

from __future__ import annotations

import math
from pathlib import Path
import re
from typing import Any

import import_chip8_archive as archive

SCHEMA_ID = "id.chip8.host-overlay/v1"
PROFILES = frozenset({"chip8", "superchip", "xochip"})
HEX_KEY_RE = re.compile(r"^[0-9A-F]$")


def _object(
    value: object,
    path: str,
    required: set[str],
    allowed: set[str],
    errors: list[str],
) -> dict[str, Any] | None:
    if not isinstance(value, dict):
        errors.append(f"{path} must be an object")
        return None
    missing = sorted(required - set(value))
    extra = sorted(set(value) - allowed)
    if missing:
        errors.append(f"{path} missing required keys: {missing}")
    if extra:
        errors.append(f"{path} has unexpected keys: {extra}")
    return value


def _nonempty_string(value: object, path: str, errors: list[str]) -> bool:
    if not isinstance(value, str) or not value.strip():
        errors.append(f"{path} must be a non-empty string")
        return False
    return True


def _integer(value: object, path: str, minimum: int, maximum: int, errors: list[str]) -> None:
    if isinstance(value, bool) or not isinstance(value, int) or not minimum <= value <= maximum:
        errors.append(f"{path} must be an integer from {minimum} through {maximum}")


def _number(value: object, path: str, minimum: float, maximum: float, errors: list[str]) -> None:
    if isinstance(value, bool) or not isinstance(value, (int, float)):
        errors.append(f"{path} must be a number from {minimum:g} through {maximum:g}")
        return
    if not math.isfinite(value) or not minimum <= value <= maximum:
        errors.append(f"{path} must be a number from {minimum:g} through {maximum:g}")


def _validate_predicate(value: object, path: str, errors: list[str]) -> None:
    if not isinstance(value, dict):
        errors.append(f"{path} must be an object")
        return
    kind = value.get("kind")
    shapes: dict[str, tuple[set[str], set[str]]] = {
        "frame-count-at-least": ({"kind", "value"}, {"kind", "value"}),
        "program-counter-equals": ({"kind", "address"}, {"kind", "address"}),
        "register-equals": ({"kind", "index", "value"}, {"kind", "index", "value"}),
        "memory-byte-equals": ({"kind", "address", "value"}, {"kind", "address", "value"}),
        "sound-active": ({"kind", "value"}, {"kind", "value"}),
    }
    shape = shapes.get(kind) if isinstance(kind, str) else None
    if shape is None:
        errors.append(f"{path}.kind must name a supported host-observable predicate")
        return
    required, allowed = shape
    predicate = _object(value, path, required, allowed, errors)
    if predicate is None:
        return
    if kind == "frame-count-at-least":
        _integer(predicate.get("value"), f"{path}.value", 0, 2**31 - 1, errors)
    elif kind == "program-counter-equals":
        _integer(predicate.get("address"), f"{path}.address", 0, 0xFFFF, errors)
    elif kind == "register-equals":
        _integer(predicate.get("index"), f"{path}.index", 0, 15, errors)
        _integer(predicate.get("value"), f"{path}.value", 0, 255, errors)
    elif kind == "memory-byte-equals":
        _integer(predicate.get("address"), f"{path}.address", 0, 0xFFFF, errors)
        _integer(predicate.get("value"), f"{path}.value", 0, 255, errors)
    elif kind == "sound-active" and not isinstance(predicate.get("value"), bool):
        errors.append(f"{path}.value must be a boolean")


def _validate_controls(value: object, path: str, errors: list[str]) -> None:
    controls = _object(value, path, set(), {"mappings", "keyLabels"}, errors)
    if controls is None:
        return
    mappings = controls.get("mappings", [])
    if not isinstance(mappings, list):
        errors.append(f"{path}.mappings must be an array")
    else:
        for index, raw in enumerate(mappings):
            item_path = f"{path}.mappings[{index}]"
            mapping = _object(
                raw,
                item_path,
                {"source", "action"},
                {"source", "action", "key", "label", "holdRepeatMs", "pullDistancePx"},
                errors,
            )
            if mapping is None:
                continue
            source = mapping.get("source")
            if not isinstance(source, str) or source not in {"keypad", "touch", "joystick"}:
                errors.append(f"{item_path}.source must be keypad, touch, or joystick")
            _nonempty_string(mapping.get("action"), f"{item_path}.action", errors)
            if "key" in mapping:
                if not isinstance(mapping["key"], str) or not HEX_KEY_RE.fullmatch(mapping["key"]):
                    errors.append(f"{item_path}.key must be one uppercase CHIP-8 key from 0 through F")
            elif source == "keypad":
                errors.append(f"{item_path}.key is required for keypad mappings")
            if "label" in mapping:
                _nonempty_string(mapping["label"], f"{item_path}.label", errors)
            if "holdRepeatMs" in mapping:
                _integer(mapping["holdRepeatMs"], f"{item_path}.holdRepeatMs", 1, 60_000, errors)
            if "pullDistancePx" in mapping:
                if source != "touch":
                    errors.append(f"{item_path}.pullDistancePx is only valid for touch mappings")
                _number(mapping["pullDistancePx"], f"{item_path}.pullDistancePx", 0, 512, errors)

    key_labels = controls.get("keyLabels", {})
    if not isinstance(key_labels, dict):
        errors.append(f"{path}.keyLabels must be an object")
    else:
        for key, label in key_labels.items():
            if not isinstance(key, str) or not HEX_KEY_RE.fullmatch(key):
                errors.append(f"{path}.keyLabels has invalid CHIP-8 key {key!r}")
            _nonempty_string(label, f"{path}.keyLabels[{key!r}]", errors)


def _validate_id_list(
    value: object,
    path: str,
    required: set[str],
    allowed: set[str],
    errors: list[str],
    *,
    text_fields: tuple[str, ...],
) -> None:
    if not isinstance(value, list):
        errors.append(f"{path} must be an array")
        return
    seen: set[str] = set()
    for index, raw in enumerate(value):
        item_path = f"{path}[{index}]"
        item = _object(raw, item_path, required, allowed, errors)
        if item is None:
            continue
        item_id = item.get("id")
        if _nonempty_string(item_id, f"{item_path}.id", errors):
            if item_id in seen:
                errors.append(f"{item_path}.id duplicates {item_id!r} in {path}")
            seen.add(item_id)
        for field in text_fields:
            _nonempty_string(item.get(field), f"{item_path}.{field}", errors)
        _validate_predicate(item.get("when"), f"{item_path}.when", errors)


def _validate_entry_metadata(entry: dict[str, Any], path: str, profile: str, known_ids: set[str], errors: list[str]) -> None:
    if "controls" in entry:
        _validate_controls(entry["controls"], f"{path}.controls", errors)
    if "autoHints" in entry:
        _validate_id_list(
            entry["autoHints"],
            f"{path}.autoHints",
            {"id", "text", "when"},
            {"id", "text", "title", "when"},
            errors,
            text_fields=("text",),
        )
        if isinstance(entry["autoHints"], list):
            for index, hint in enumerate(entry["autoHints"]):
                if isinstance(hint, dict) and "title" in hint:
                    _nonempty_string(hint["title"], f"{path}.autoHints[{index}].title", errors)

    graph_links = entry.get("graphLinks", [])
    if not isinstance(graph_links, list):
        errors.append(f"{path}.graphLinks must be an array")
    else:
        seen_links: set[tuple[str, str]] = set()
        for index, raw in enumerate(graph_links):
            item_path = f"{path}.graphLinks[{index}]"
            link = _object(raw, item_path, {"target", "id"}, {"target", "id", "label"}, errors)
            if link is None:
                continue
            target = link.get("target")
            target_id = link.get("id")
            target_valid = isinstance(target, str) and target in {
                "cartridge", "documentation", "issue", "save"
            }
            if not target_valid:
                errors.append(f"{item_path}.target must be cartridge, documentation, issue, or save")
            if _nonempty_string(target_id, f"{item_path}.id", errors):
                pair = (target, target_id) if isinstance(target, str) else None
                if pair is not None and pair in seen_links:
                    errors.append(f"{item_path} duplicates graph link {pair!r}")
                if pair is not None:
                    seen_links.add(pair)
                if target == "cartridge" and target_id not in known_ids:
                    errors.append(f"{item_path} references unknown cartridgeId {target_id!r}")
            if "label" in link:
                _nonempty_string(link["label"], f"{item_path}.label", errors)

    if "achievements" in entry:
        _validate_id_list(
            entry["achievements"],
            f"{path}.achievements",
            {"id", "title", "when"},
            {"id", "title", "description", "when"},
            errors,
            text_fields=("title",),
        )
        if isinstance(entry["achievements"], list):
            for index, achievement in enumerate(entry["achievements"]):
                if isinstance(achievement, dict) and "description" in achievement:
                    _nonempty_string(
                        achievement["description"],
                        f"{path}.achievements[{index}].description",
                        errors,
                    )

    annotations = entry.get("saveAnnotations", [])
    if not isinstance(annotations, list):
        errors.append(f"{path}.saveAnnotations must be an array")
    else:
        seen_annotations: set[str] = set()
        for index, raw in enumerate(annotations):
            item_path = f"{path}.saveAnnotations[{index}]"
            annotation = _object(
                raw,
                item_path,
                {"id", "label", "profileId"},
                {"id", "label", "profileId", "tags"},
                errors,
            )
            if annotation is None:
                continue
            annotation_id = annotation.get("id")
            if _nonempty_string(annotation_id, f"{item_path}.id", errors):
                if annotation_id in seen_annotations:
                    errors.append(f"{item_path}.id duplicates {annotation_id!r}")
                seen_annotations.add(annotation_id)
            _nonempty_string(annotation.get("label"), f"{item_path}.label", errors)
            if not isinstance(annotation.get("profileId"), str) or annotation.get("profileId") not in PROFILES:
                errors.append(f"{item_path}.profileId must be one of {sorted(PROFILES)}")
            elif annotation.get("profileId") != profile:
                errors.append(f"{item_path}.profileId does not match overlay profile {profile!r}")
            tags = annotation.get("tags", [])
            if not isinstance(tags, list) or any(not isinstance(tag, str) or not tag.strip() for tag in tags):
                errors.append(f"{item_path}.tags must be an array of non-empty strings")


def validate_overlay(
    envelope: object,
    manifest: object,
    roms_dir: Path = archive.DEFAULT_ROMS_DIR,
) -> list[str]:
    """Validate a host overlay envelope against the checked-in ROM archive."""
    errors: list[str] = []
    top = _object(envelope, "overlay", {"schema", "entries"}, {"schema", "entries"}, errors)
    if top is None:
        return errors
    if top.get("schema") != SCHEMA_ID:
        errors.append(f"overlay.schema must be {SCHEMA_ID!r}")
    raw_entries = top.get("entries")
    if not isinstance(raw_entries, list):
        errors.append("overlay.entries must be an array")
        return errors

    if not isinstance(manifest, dict) or manifest.get("schema") != "id.cartridge-manifest/v1":
        errors.append("manifest must be an id.cartridge-manifest/v1 object")
        return errors
    manifest_entries = manifest.get("cartridges")
    if not isinstance(manifest_entries, list):
        errors.append("manifest.cartridges must be an array")
        return errors

    by_id: dict[str, dict[str, Any]] = {}
    for index, item in enumerate(manifest_entries):
        if not isinstance(item, dict) or not isinstance(item.get("cartridgeId"), str):
            errors.append(f"manifest.cartridges[{index}] must have a string cartridgeId")
            continue
        cartridge_id = item["cartridgeId"]
        if cartridge_id in by_id:
            errors.append(f"manifest has duplicate cartridgeId {cartridge_id!r}")
        by_id[cartridge_id] = item
    known_ids = set(by_id)

    seen: set[str] = set()
    for index, raw_entry in enumerate(raw_entries):
        path = f"overlay.entries[{index}]"
        entry = _object(
            raw_entry,
            path,
            {"cartridgeId", "profileId", "romBinding"},
            {
                "cartridgeId",
                "profileId",
                "romBinding",
                "controls",
                "autoHints",
                "graphLinks",
                "achievements",
                "saveAnnotations",
            },
            errors,
        )
        if entry is None:
            continue
        cartridge_id = entry.get("cartridgeId")
        if not isinstance(cartridge_id, str) or not cartridge_id.strip():
            errors.append(f"{path}.cartridgeId must be a non-empty string")
            continue
        if cartridge_id in seen:
            errors.append(f"{path} has duplicate cartridgeId {cartridge_id!r}")
        seen.add(cartridge_id)
        manifest_entry = by_id.get(cartridge_id)
        if manifest_entry is None:
            errors.append(f"{path} has unknown cartridgeId {cartridge_id!r}")
            continue

        profile = entry.get("profileId")
        manifest_profile = manifest_entry.get("profileId")
        if not isinstance(profile, str) or profile not in PROFILES:
            errors.append(f"{path}.profileId must be one of {sorted(PROFILES)}")
        elif profile != manifest_profile:
            errors.append(
                f"{path}.profileId {profile!r} does not match manifest profileId {manifest_profile!r}"
            )

        binding = _object(
            entry.get("romBinding"),
            f"{path}.romBinding",
            {"sha256", "gitBlobSha1"},
            {"sha256", "gitBlobSha1"},
            errors,
        )
        if binding is None:
            continue
        upstream_id = archive.extract_upstream_id(manifest_entry.get("upstreamUrl"))
        if upstream_id is None:
            errors.append(f"{path} cannot resolve archive ROM for cartridgeId {cartridge_id!r}")
            continue
        try:
            rom_bytes = archive.read_regular_bytes(Path(roms_dir) / f"{upstream_id}.ch8")
        except (OSError, ValueError) as exc:
            errors.append(f"{path} cannot read archive ROM for cartridgeId {cartridge_id!r}: {exc}")
            continue

        expected_sha256 = archive.sha256_hex(rom_bytes)
        expected_git_blob_sha1 = archive.git_blob_sha1(rom_bytes)
        manifest_sha256 = manifest_entry.get("sha256")
        if manifest_sha256 != expected_sha256:
            errors.append(
                f"{path} archive manifest sha256 mismatch for {cartridge_id!r}: "
                f"manifest {manifest_sha256!r}, archive {expected_sha256}"
            )
        if binding.get("sha256") != expected_sha256:
            errors.append(
                f"{path}.romBinding.sha256 mismatch for {cartridge_id!r}: "
                f"overlay {binding.get('sha256')!r}, archive {expected_sha256}"
            )
        if binding.get("gitBlobSha1") != expected_git_blob_sha1:
            errors.append(
                f"{path}.romBinding.gitBlobSha1 mismatch for {cartridge_id!r}: "
                f"overlay {binding.get('gitBlobSha1')!r}, archive {expected_git_blob_sha1}"
            )
        if not isinstance(binding.get("sha256"), str) or not re.fullmatch(r"[0-9a-f]{64}", binding["sha256"]):
            errors.append(f"{path}.romBinding.sha256 must be a lowercase SHA-256 hex digest")
        if not isinstance(binding.get("gitBlobSha1"), str) or not re.fullmatch(r"[0-9a-f]{40}", binding["gitBlobSha1"]):
            errors.append(f"{path}.romBinding.gitBlobSha1 must be a lowercase Git blob SHA-1 digest")

        if isinstance(profile, str) and profile in PROFILES:
            _validate_entry_metadata(entry, path, profile, known_ids, errors)
    return errors
