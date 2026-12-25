#!/usr/bin/env python3
"""Backend-agnostic retained 2D scene graph: Vello/WebGPU + CPU fallback.

Bounded guard slice for developing-today/code#22948 (lane PJ,
2026-12-24). The lowering contract from the UI/canvas scene tree to
GPU compute-shader 2D pipelines and a deterministic CPU raster
fallback for headless CI, with separate text paths for hinted 1x-DPI
chrome text vs MSDF/analytic zoomed canvas labels.
validate(record) returns named findings; empty means satisfied.
"""

import sys

GPU_BACKENDS = {"vello", "webgpu"}


def validate(record):
    f = []
    backends = set(record.get("backends") or [])
    if not (backends & GPU_BACKENDS):
        f.append("a GPU compute-shader backend (Vello/WebGPU) is supported")
    if "cpu-raster" not in backends:
        f.append("deterministic CPU raster fallback exists")
    if record.get("scene_model") != "retained":
        f.append("scene graph is retained, not immediate-mode redraw")
    if not record.get("lowering_contract_version"):
        f.append("scene-tree lowering contract is versioned")
    if record.get("cpu_fallback_deterministic") is not True:
        f.append("CPU fallback output is deterministic for headless CI")
    if record.get("headless_ci_backend") != "cpu-raster":
        f.append("headless CI renders through the CPU raster fallback")
    if record.get("gpu_unavailable_falls_back") is not True:
        f.append("GPU unavailability falls back instead of failing to render")
    text = record.get("text_paths") or {}
    if text.get("chrome_1x") != "hinted":
        f.append("hinted text path for 1x-DPI chrome")
    if text.get("canvas_zoomed") not in ("msdf", "analytic"):
        f.append("MSDF/analytic text path for zoomed canvas labels")
    if text.get("chrome_1x") == text.get("canvas_zoomed"):
        f.append("chrome and canvas text paths are separate")
    if record.get("incremental_diff") is not True:
        f.append("retained tree supports incremental diff, not full re-lowering")
    return f


GOOD = {
    "backends": ["vello", "webgpu", "cpu-raster"],
    "scene_model": "retained",
    "lowering_contract_version": "scene-lowering/v1",
    "cpu_fallback_deterministic": True,
    "headless_ci_backend": "cpu-raster",
    "gpu_unavailable_falls_back": True,
    "text_paths": {"chrome_1x": "hinted", "canvas_zoomed": "msdf"},
    "incremental_diff": True,
}


def _self_check():
    assert validate(GOOD) == [], validate(GOOD)
    for key in GOOD:
        broken = dict(GOOD)
        broken[key] = None
        assert validate(broken), key
    print("retained_scene_graph_guard: self-check OK")


if __name__ == "__main__":
    _self_check()
    sys.exit(0)
