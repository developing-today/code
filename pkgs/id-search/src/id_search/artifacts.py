"""Content-addressed artifact store, independent of any queue.

Artifacts are addressed by sha256 of their canonical bytes and sharded on
disk (``ab/cd/<hash>``). Identical content dedupes to one file. This module
imports nothing from the queue: artifacts survive queue clears/releases.
"""

from __future__ import annotations

import hashlib
import json
from pathlib import Path
from typing import Any


def canonical_bytes(content: Any) -> bytes:
    if isinstance(content, bytes):
        return content
    if isinstance(content, str):
        return content.encode()
    return json.dumps(
        content, sort_keys=True, separators=(",", ":"), default=str
    ).encode()


def content_id(content: Any) -> str:
    return hashlib.sha256(canonical_bytes(content)).hexdigest()


class ArtifactStore:
    def __init__(self, root: str | Path):
        self.root = Path(root)
        self.root.mkdir(parents=True, exist_ok=True)

    def _path(self, artifact_id: str) -> Path:
        if len(artifact_id) != 64 or any(
            c not in "0123456789abcdef" for c in artifact_id
        ):
            raise ValueError(f"not a content id: {artifact_id!r}")
        return self.root / artifact_id[:2] / artifact_id[2:4] / artifact_id

    def put(self, content: Any) -> str:
        """Store content, return its id. Re-putting identical content is a no-op."""
        data = canonical_bytes(content)
        artifact_id = hashlib.sha256(data).hexdigest()
        path = self._path(artifact_id)
        if not path.exists():
            path.parent.mkdir(parents=True, exist_ok=True)
            tmp = path.with_suffix(".tmp")
            tmp.write_bytes(data)
            tmp.replace(path)  # atomic publish
        return artifact_id

    def get(self, artifact_id: str) -> bytes:
        return self._path(artifact_id).read_bytes()

    def get_json(self, artifact_id: str) -> Any:
        return json.loads(self.get(artifact_id))

    def exists(self, artifact_id: str) -> bool:
        try:
            return self._path(artifact_id).exists()
        except ValueError:
            return False

    def __contains__(self, artifact_id: str) -> bool:
        return self.exists(artifact_id)

    def ids(self) -> list[str]:
        return sorted(
            p.name for p in self.root.glob("*/*/*") if p.is_file() and len(p.name) == 64
        )
