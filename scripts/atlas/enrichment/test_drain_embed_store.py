#!/usr/bin/env python3
"""Oracle tests for the KV embed-store drain: record validation and
idempotent upsert shape. Oracle = the router's own storeEmbeds record
contract (content_hash, space, model, dims, vector)."""

import sqlite3
import unittest

import drain_embed_store as d


class TestRecordValidation(unittest.TestCase):
    def test_accepts_router_record(self):
        d.valid_record(
            {
                "content_hash": "h",
                "space": "bge-m3",
                "model": "@cf/baai/bge-m3",
                "dims": 3,
                "vector": [0.1, 0.2, 0.3],
            }
        )

    def test_rejects_vector_dims_mismatch(self):
        with self.assertRaises(ValueError):
            d.valid_record(
                {
                    "content_hash": "h",
                    "space": "bge-m3",
                    "model": "m",
                    "dims": 3,
                    "vector": [0.1],
                }
            )

    def test_rejects_missing_key(self):
        with self.assertRaises(ValueError):
            d.valid_record(
                {"space": "bge-m3", "model": "m", "dims": 1, "vector": [0.1]}
            )


class TestUpsertIdempotent(unittest.TestCase):
    def test_replace_keeps_one_row_per_key(self):
        conn = sqlite3.connect(":memory:")
        conn.execute(d.CREATE_TABLE)
        cols = (
            "content_hash,space,model,dims,vector_json,category,kind,"
            "confidence,sensitivity,text,created_at"
        )
        args = (
            "h",
            "bge-m3",
            "m",
            1,
            "[0.1]",
            "c",
            "prose",
            1.0,
            "personal",
            "t",
            "now",
        )
        conn.execute(
            f"INSERT OR REPLACE INTO router_embeds ({cols}) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
            args,
        )
        conn.execute(
            f"INSERT OR REPLACE INTO router_embeds ({cols}) VALUES (?,?,?,?,?,?,?,?,?,?,?)",
            args,
        )
        self.assertEqual(
            conn.execute("SELECT COUNT(*) FROM router_embeds").fetchone()[0], 1
        )


if __name__ == "__main__":
    unittest.main()
