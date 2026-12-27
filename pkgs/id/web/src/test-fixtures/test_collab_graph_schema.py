# /// script
# requires-python = ">=3.10"
# dependencies = ["jsonschema==4.25.1"]
# ///
"""Run with uv run test_collab_graph_schema.py on Fleet or repository CI."""
import json
from pathlib import Path
import unittest

from jsonschema import Draft202012Validator


def read_fixture(name):
    return json.loads(Path(__file__).with_name(name).read_text(encoding="utf-8"))


class GraphRecordTest(unittest.TestCase):
    """Oracle for decoded metadata only. IDs are structural placeholders."""

    @classmethod
    def setUpClass(cls):
        schema = read_fixture("collab-graph-v1.schema.json")
        Draft202012Validator.check_schema(schema)
        cls.validator = Draft202012Validator(schema)

    def test_four_record_shapes_and_invalid_neighbors(self):
        key, origin, op = "a" * 64, "b" * 64, "c" * 64
        graph = "content/raw-blake3-256."
        shared = dict(doc=graph + key, classification="private")
        session = dict(**shared, session="s", host=key)
        vector = read_fixture("collab-graph-v1.json")["cases"][0]
        through = dict(session="s", sequence=0, operation=op, version=vector["expected"]["version"])
        descriptor = dict(
            schema="id.collab.descriptor/v1", origin=origin, classification="private",
            owner=dict(kind="namespace", id=graph + origin), mode="rich",
            editor=dict(schema="richSchema", build=graph + op),
        )
        snapshot = dict(
            **shared, schema="id.collab.snapshot/v1", head=op, parents=[origin],
            through=through, snapshot=graph + op, bytes=vector["expected"]["size"], manifest=None,
        )
        batch = dict(
            **session, schema="id.collab.steps/v1", sequence=0, previousBatch=None,
            author=key, authorSequence=0, backlink=None, operation=op, authority=graph + origin,
            baseVersion=0, steps=len(vector["stepIndices"]), stepBytes=vector["stepBytes"],
            frameBytes=vector["frameBytes"], bodyHash=origin, encoding="msgpack",
        )
        close = dict(
            **session, schema="id.collab.session/v1", participants=[key], openedAt=1, closedAt=2,
            initialHead=origin, initialVersion=0, opLog=dict(first=op, last=op, count=1),
        )
        for record in (descriptor, snapshot, batch, close):
            self.validator.validate(record)
            with self.subTest(kind=record["schema"]):
                self.assertFalse(self.validator.is_valid(dict(record, cursor=1)))
                for field in record:
                    incomplete = record.copy()
                    del incomplete[field]
                    self.assertFalse(self.validator.is_valid(incomplete), field)

        self.validator.validate(dict(descriptor, mode="raw", editor=dict(schema="rawSchema", build=graph + op)))
        self.validator.validate(dict(batch, sequence=1, previousBatch=origin, encoding="dcgka-msgpack"))
        self.validator.validate(dict(close, participants=[], opLog=None))
        for invalid in (
            dict(descriptor, mode="raw"), dict(descriptor, classification="unknown"),
            dict(snapshot, parents=[origin, origin]), dict(snapshot, snapshot=op), dict(snapshot, bytes=0),
            dict(batch, sequence=1), dict(batch, previousBatch=origin), dict(batch, authorSequence=1),
            dict(batch, backlink=origin), dict(batch, steps=0), dict(batch, steps=1001),
            dict(batch, stepBytes=1_044_481), dict(batch, frameBytes=1_048_577),
            dict(batch, baseVersion=2**53), dict(close, participants=[key, key]),
            dict(close, opLog=dict(first=op, last=op, count=0)),
        ):
            self.assertFalse(self.validator.is_valid(invalid), invalid)


if __name__ == "__main__":
    unittest.main()
