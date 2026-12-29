"""Small local persistence model for portable citation shelves.

The shelf stores citation references and user organization only. It never stores
source excerpts or grants; callers must resolve every reference with current ID
session authority before showing or exporting its source.
"""

import argparse
from contextlib import contextmanager
import heapq
import json
import os
from pathlib import Path
import tempfile


BROWSE_FILE_BYTES = 4 * 1024 * 1024
MAX_BOUNDED_FILE_BYTES = 16 * 1024 * 1024


class Shelf:
    VERSION = 1

    def __init__(self, path, *, max_file_bytes=None):
        if max_file_bytes is not None and (
            type(max_file_bytes) is not int or not (1 <= max_file_bytes <= MAX_BOUNDED_FILE_BYTES)
        ):
            raise ValueError(f"max_file_bytes must be 1 through {MAX_BOUNDED_FILE_BYTES}")
        self.path = Path(path)
        self.max_file_bytes = max_file_bytes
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
        if self.max_file_bytes is None:
            content = self.path.read_text(encoding="utf-8")
        else:
            with self.path.open("rb") as stream:
                content = self._bounded_bytes(stream.read(self.max_file_bytes + 1)).decode("utf-8")
        state = json.loads(content)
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

    def _bounded_bytes(self, content):
        if self.max_file_bytes is not None and len(content) > self.max_file_bytes:
            raise ValueError(f"shelf exceeds {self.max_file_bytes} bytes")
        return content

    def _save(self, state):
        data = self._bounded_bytes(json.dumps(
            state, ensure_ascii=False, sort_keys=True, separators=(",", ":"), allow_nan=False
        ).encode("utf-8"))
        fd, temporary = tempfile.mkstemp(prefix=".shelf-", dir=self.path.parent)
        try:
            with os.fdopen(fd, "wb") as stream:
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

    def browse_ids(self, *, collection=None, tag=None, after=None, limit=25):
        """Return one read-only page of local IDs, not references or source text.

        Filters intersect and the cursor is the last returned ID. Counts and
        IDs are private shelf metadata. Separate calls read the current file;
        this cursor is not a stable snapshot or any form of reader authority.
        """
        if type(limit) is not int or not (1 <= limit <= 100):
            raise ValueError("limit must be between 1 and 100")
        for name in (collection, tag, after):
            if name is not None:
                self._name(name)
        state = self._read()
        eligible = state["citations"] if collection is None else (
            citation_id for citation_id, collection_id in state["memberships"]
            if collection_id == collection
        )
        tagged = set(state["tags"].get(tag, ())) if tag is not None else None
        page = heapq.nsmallest(limit + 1, (
            citation_id for citation_id in eligible
            if (after is None or citation_id > after)
            and (tagged is None or citation_id in tagged)
        ))
        return {"citation_ids": page[:limit], "next_after": page[limit - 1] if len(page) > limit else None}

    def browse_collections(self, *, after=None, limit=25):
        """List names and IDs in this private shelf, never citation contents."""
        if type(limit) is not int or not (1 <= limit <= 100):
            raise ValueError("limit must be between 1 and 100")
        if after is not None:
            self._name(after)
        collections = self._read()["collections"]
        page = heapq.nsmallest(limit + 1, (
            identifier for identifier in collections if after is None or identifier > after
        ))
        return {
            "collections": [{"id": identifier, "name": collections[identifier]["name"]}
                            for identifier in page[:limit]],
            "next_after": page[limit - 1] if len(page) > limit else None,
        }

    def citation(self, citation_id):
        try:
            return self._read()["citations"][citation_id]
        except KeyError as exc:
            raise ValueError("unknown citation") from exc


def main():
    parser = argparse.ArgumentParser(description="Browse an existing private Atlas shelf by local IDs.")
    parser.add_argument("file", type=Path)
    parser.add_argument("--collections", action="store_true",
                        help="list local collection names and IDs instead of citations")
    parser.add_argument("--collection")
    parser.add_argument("--tag")
    parser.add_argument("--after")
    parser.add_argument("--limit", type=int, default=25)
    parser.add_argument("--max-file-bytes", type=int, default=BROWSE_FILE_BYTES,
                        help="bound shelf input (default 4 MiB, maximum 16 MiB)")
    args = parser.parse_args()
    if not args.file.is_file():
        parser.error("expected an existing local shelf file")
    if args.collections and (args.collection is not None or args.tag is not None):
        parser.error("--collections cannot be combined with citation filters")
    try:
        shelf = Shelf(args.file, max_file_bytes=args.max_file_bytes)
        if args.collections:
            page = shelf.browse_collections(after=args.after, limit=args.limit)
        else:
            page = shelf.browse_ids(
                collection=args.collection, tag=args.tag, after=args.after, limit=args.limit,
            )
    except (OSError, ValueError) as exc:
        parser.error(str(exc))
    print(json.dumps(page, ensure_ascii=False, separators=(",", ":")))


if __name__ == "__main__":
    main()
