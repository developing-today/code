"""Oracle tests for atlas_tag_enrich tagging rules (#37138).

Oracle: hand-labelled example records; the taxonomy must tag the
domain the example is about, stay silent on unrelated text, and be
deterministic (same input -> same output, idempotent reruns).
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import atlas_tag_enrich as m


def test_rust_nix_record():
    tags, scores = m.tag_record(
        "Fix cargo build in flake.nix",
        "The Rust crate fails clippy; nix build of the derivation errors.",
    )
    assert "rust" in tags and "nix" in tags
    assert scores["rust"] >= 2


def test_unrelated_record_untagged():
    tags, _ = m.tag_record("hello", "just a short note about lunch plans today")
    assert tags == []


def test_title_weight_qualifies_single_strong_hit():
    tags, _ = m.tag_record("Cloudflare Workers AI neurons", "")
    assert "cloudflare" in tags


def test_deterministic_and_capped():
    title, head = "deploy", " ".join(
        ["rust cargo python pytest cloudflare turso libsql android apk"] * 3)
    a = m.tag_record(title, head)
    assert a == m.tag_record(title, head)
    assert len(a[0]) <= 8


def test_coarse_topics_map_and_dedupe():
    assert m.coarse_topics(["rust", "python", "nix"]) == ["fleet-repos", "infra-nix"]


def test_project_hits():
    assert "opencode" in m.project_hits("opencode session", "")
    assert m.project_hits("nothing here", "") == []


def test_empty_json():
    for v in (None, "", "[]", "null", " [] "):
        assert m.empty_json(v)
    assert not m.empty_json('["code"]')
