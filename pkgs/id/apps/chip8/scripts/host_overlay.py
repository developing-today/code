"""Host-only CHIP-8 overlay schema and archive-binding validator."""

from __future__ import annotations

from pathlib import Path

import import_chip8_archive as archive

SCHEMA_ID = "id.chip8.host-overlay/v1"


def validate_overlay(
    envelope: object,
    manifest: object,
    roms_dir: Path = archive.DEFAULT_ROMS_DIR,
) -> list[str]:
    """Validate a host overlay envelope against the checked-in ROM archive."""
    return ["host overlay validator is not implemented"]
