"""Small local persistence model for portable citation shelves.

The shelf stores citation references and user organization only. It never stores
source excerpts or grants; callers must resolve every reference with current ID
session authority before showing or exporting its source.
"""

from contextlib import contextmanager
import json
import os
from pathlib import Path
import tempfile


class Shelf:
    VERSION = 1

    def __init__(self, path):
        self.path = Path(path)
        self.path.parent.mkdir(parents=True, exist_ok=True)
        self._read()  # Validate an existing file before admitting any operation.

    @staticmethod
    def _name(value):
        if not isinstance(value, str) or not value or len(value) > 256:
            raise ValueError("expected non-empty ID of at most 256 characters")
        if any(ord(char) < 0x20 for char in value):
            raise ValueError("IDs and names cannot contain control characters")
        return value

    @classmethod
    def _reference(cls, record):
        required = {"source_id", "revision_id"}
        if (not isinstance(record, dict) or not required <= record.keys()
                or record.keys() - (required | {"provenance_id"})):
            raise ValueError("expected source_id, revision_id and optionally provenance_id")
        return {key: cls._name(value) for key, value in record.items()}

    @contextmanager
    def _edit(self):
        # The data file is atomically replaced, so lock a stable sibling inode.
        # Closing the handle also releases the lock if a writer exits early.
        lock_path = self.path.with_name(self.path.name + ".lock")
        with lock_path.open("a+b") as lock:
            if os.name == "nt":
                import msvcrt
                lock.seek(0)
                msvcrt.locking(lock.fileno(), msvcrt.LK_LOCK, 1)
            else:
                import fcntl
                fcntl.flock(lock.fileno(), fcntl.LOCK_EX)
            state = self._read()
            yield state
            self._save(state)

    def _read(self):
        if not self.path.exists():
            return {
                "version": self.VERSION,
                "collections": {},
                "citations": {},
                "memberships": [],
                "tags": {},
            }
        state = json.loads(self.path.read_text(encoding="utf-8"))
        if (
            not isinstance(state, dict)
            or set(state) != {"version", "collections", "citations", "memberships", "tags"}
            or type(state["version"]) is not int
            or state["version"] != self.VERSION
            or not isinstance(state["collections"], dict)
            or not isinstance(state["citations"], dict)
            or not isinstance(state["memberships"], list)
            or not isinstance(state["tags"], dict)
        ):
            raise ValueError("invalid or unsupported shelf file")
        for collection_id, collection in state["collections"].items():
            self._name(collection_id)
            if not isinstance(collection, dict) or set(collection) != {"name"}:
                raise ValueError("invalid collection")
            self._name(collection["name"])
        for citation_id, record in state["citations"].items():
            self._name(citation_id)
            self._reference(record)
        memberships = state["memberships"]
        if any(
            not isinstance(pair, list)
            or len(pair) != 2
            or not all(isinstance(item, str) for item in pair)
            or pair[0] not in state["citations"]
            or pair[1] not in state["collections"]
            for pair in memberships
        ) or len({tuple(pair) for pair in memberships}) != len(memberships):
            raise ValueError("invalid collection membership")
        for tag, citation_ids in state["tags"].items():
            self._name(tag)
            if (
                not isinstance(citation_ids, list)
                or not all(isinstance(citation_id, str) for citation_id in citation_ids)
                or citation_ids != sorted(set(citation_ids))
                or any(citation_id not in state["citations"] for citation_id in citation_ids)
            ):
                raise ValueError("invalid citation tag")
        return state

    def _save(self, state):
        data = json.dumps(
            state, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False
        )
        fd, temporary = tempfile.mkstemp(prefix=".shelf-", dir=self.path.parent)
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as stream:
                stream.write(data)
                stream.flush()
                os.fsync(stream.fileno())
            os.replace(temporary, self.path)
            if os.name != "nt":
                directory_fd = os.open(self.path.parent, os.O_RDONLY)
                try:
                    os.fsync(directory_fd)
                finally:
                    os.close(directory_fd)
        except BaseException:
            try:
                os.unlink(temporary)
            except FileNotFoundError:
                pass
            raise

    def create_collection(self, collection_id, name):
        self._name(collection_id)
        self._name(name)
        with self._edit() as state:
            if collection_id in state["collections"]:
                raise ValueError("collection already exists")
            state["collections"][collection_id] = {"name": name}

    def save_citation(self, citation_id, record):
        self._name(citation_id)
        reference = self._reference(record)
        with self._edit() as state:
            existing = state["citations"].get(citation_id)
            if existing is not None and existing != reference:
                raise ValueError("citation ID already names a different reference")
            state["citations"][citation_id] = reference

    def add_to_collection(self, citation_id, collection_id):
        with self._edit() as state:
            if citation_id not in state["citations"] or collection_id not in state["collections"]:
                raise ValueError("unknown citation or collection")
            pair = [citation_id, collection_id]
            if pair not in state["memberships"]:
                state["memberships"].append(pair)
                state["memberships"].sort()

    def remove_from_collection(self, citation_id, collection_id):
        """Detach one membership without deleting the citation or collection."""
        self._name(citation_id)
        self._name(collection_id)
        with self._edit() as state:
            if citation_id not in state["citations"] or collection_id not in state["collections"]:
                raise ValueError("unknown citation or collection")
            pair = [citation_id, collection_id]
            if pair not in state["memberships"]:
                return False
            state["memberships"].remove(pair)
            return True

    def move_between_collections(self, citation_id, source_id, target_id):
        """Relocate one membership without touching the citation or its tags."""
        for value in (citation_id, source_id, target_id):
            self._name(value)
        with self._edit() as state:
            collections = state["collections"]
            if citation_id not in state["citations"] or source_id not in collections or target_id not in collections:
                raise ValueError("unknown citation or collection")
            before = [citation_id, source_id]
            after = [citation_id, target_id]
            memberships = state["memberships"]
            if before == after or before not in memberships:
                return False
            memberships.remove(before)
            if after not in memberships:
                memberships.append(after)
                memberships.sort()
            return True

    def remove_collection(self, collection_id):
        with self._edit() as state:
            if collection_id not in state["collections"]:
                raise ValueError("unknown collection")
            del state["collections"][collection_id]
            state["memberships"] = [pair for pair in state["memberships"] if pair[1] != collection_id]

    def add_tag(self, citation_id, tag):
        self._name(tag)
        with self._edit() as state:
            if citation_id not in state["citations"]:
                raise ValueError("unknown citation")
            citation_ids = state["tags"].setdefault(tag, [])
            if citation_id not in citation_ids:
                citation_ids.append(citation_id)
                citation_ids.sort()

    def merge_tags(self, source, target):
        self._name(source)
        self._name(target)
        if source == target:
            return
        with self._edit() as state:
            if source not in state["tags"]:
                raise ValueError("unknown source tag")
            merged = set(state["tags"].get(target, [])) | set(state["tags"][source])
            del state["tags"][source]
            state["tags"][target] = sorted(merged)

    def collections_for(self, citation_id):
        state = self._read()
        if citation_id not in state["citations"]:
            raise ValueError("unknown citation")
        return sorted(collection for saved, collection in state["memberships"] if saved == citation_id)

    def tags_for(self, citation_id):
        state = self._read()
        if citation_id not in state["citations"]:
            raise ValueError("unknown citation")
        return sorted(tag for tag, assigned in state["tags"].items() if citation_id in assigned)

    def citation(self, citation_id):
        try:
            return self._read()["citations"][citation_id]
        except KeyError as exc:
            raise ValueError("unknown citation") from exc
