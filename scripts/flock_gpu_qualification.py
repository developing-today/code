#!/usr/bin/env python3
"""WebGPU flock kernel qualification core (#22772).

Pure core: two-storage-buffer planning against explicit device limits with
a bounded grid, an integer CPU oracle for one fixed-step flock update,
per-stable-ID divergence comparison (any divergence keeps the GPU path
presentation-only and resumes from the CPU checkpoint), adapter-loss /
acknowledged-tick resume with no missing or duplicate actions, and the
physical-adapter gate for recommending default GPU activation.

Host wiring (wgpu device, shader, physical adapter runs) stays on the
umbrella; this module is the host-independent decision core.
"""

from __future__ import annotations

from dataclasses import dataclass

ENTITY_BYTES = 32  # integer position/velocity/state per entity, padded
MAX_GRID_CELLS = 1 << 20


@dataclass(frozen=True)
class DeviceLimits:
    max_storage_buffer_binding_size: int
    max_compute_workgroup_size_x: int
    max_compute_invocations_per_workgroup: int


def plan_buffers(entity_count: int, limits: DeviceLimits, workgroup_size: int) -> dict:
    """Two storage buffers (read state, write state) or a named fallback."""
    if entity_count <= 0:
        return {"result": "refused", "reason": "entity count must be positive"}
    if workgroup_size <= 0 or workgroup_size > limits.max_compute_workgroup_size_x:
        return {"result": "refused", "reason": "workgroup size exceeds device limit"}
    if workgroup_size > limits.max_compute_invocations_per_workgroup:
        return {
            "result": "refused",
            "reason": "workgroup invocations exceed device limit",
        }
    buffer_bytes = entity_count * ENTITY_BYTES
    if buffer_bytes > limits.max_storage_buffer_binding_size:
        # Reduced buffer limit: chunk if a chunk still covers whole workgroups,
        # otherwise the CPU path owns the workload.
        chunk_entities = limits.max_storage_buffer_binding_size // ENTITY_BYTES
        chunk_entities -= chunk_entities % workgroup_size
        if chunk_entities <= 0:
            return {
                "result": "cpu-fallback",
                "reason": "reduced buffer limit below one workgroup",
            }
        chunks = -(-entity_count // chunk_entities)
        return {
            "result": "chunked",
            "buffers": 2,
            "buffer_bytes": chunk_entities * ENTITY_BYTES,
            "chunks": chunks,
            "workgroup_size": workgroup_size,
        }
    return {
        "result": "single",
        "buffers": 2,
        "buffer_bytes": buffer_bytes,
        "chunks": 1,
        "workgroup_size": workgroup_size,
    }


def grid_cells(world_extent: int, cell_size: int) -> dict:
    if world_extent <= 0 or cell_size <= 0:
        return {"result": "refused", "reason": "extent and cell size must be positive"}
    per_axis = -(-world_extent // cell_size)
    cells = per_axis * per_axis
    if cells > MAX_GRID_CELLS:
        return {
            "result": "refused",
            "reason": "grid exceeds bounded cell budget",
            "cells": cells,
        }
    return {"result": "ok", "cells": cells, "per_axis": per_axis}


def cpu_oracle_step(
    entities: dict[int, tuple[int, int, int, int]], max_speed: int
) -> dict[int, tuple[int, int, int, int]]:
    """One fixed-step integer update: (x, y, vx, vy) per stable ID.

    Integer-only and order-independent, so a GPU kernel can be compared
    exactly. Velocity is clamped per axis; positions advance by velocity.
    """
    out = {}
    for entity_id, (x, y, vx, vy) in entities.items():
        cvx = max(-max_speed, min(max_speed, vx))
        cvy = max(-max_speed, min(max_speed, vy))
        out[entity_id] = (x + cvx, y + cvy, cvx, cvy)
    return out


def compare_with_oracle(oracle: dict, gpu: dict) -> dict:
    """Exact integer comparison per stable ID; divergence is fail-closed."""
    missing = sorted(set(oracle) - set(gpu))
    extra = sorted(set(gpu) - set(oracle))
    diverged = sorted(e for e in oracle if e in gpu and oracle[e] != gpu[e])
    if missing or extra or diverged:
        return {
            "result": "diverged",
            "missing": missing,
            "extra": extra,
            "diverged": diverged,
            "gpu_role": "presentation-only",
            "resume_from": "cpu-checkpoint",
        }
    return {
        "result": "identical",
        "entities": len(oracle),
        "gpu_role": "candidate",
        "resume_from": "acknowledged-tick",
    }


@dataclass
class ResumeLedger:
    """Acknowledged-tick resume: no missing or duplicate actions."""

    acknowledged_tick: int = 0
    applied_action_ids: set[str] = None  # type: ignore[assignment]

    def __post_init__(self):
        if self.applied_action_ids is None:
            self.applied_action_ids = set()

    def acknowledge(self, tick: int, action_ids: list[str]) -> str:
        if tick < self.acknowledged_tick:
            return "stale-ack-refused"
        dupes = [a for a in action_ids if a in self.applied_action_ids]
        if dupes:
            return "duplicate-action-refused"
        self.applied_action_ids.update(action_ids)
        self.acknowledged_tick = tick
        return "acknowledged"

    def resume_plan(self, adapter_lost: bool) -> dict:
        return {
            "resume_tick": self.acknowledged_tick,
            "path": "cpu" if adapter_lost else "gpu",
            "replay_actions": [],  # acknowledged actions are never replayed
        }


def activation_gate(adapter_kind: str, comparison: dict, timing: dict) -> dict:
    """Default GPU activation needs a physical adapter + identical results.

    Timing phases (host prep, upload, GPU exec, sync, readback) are recorded
    separately; a missing phase blocks the recommendation.
    """
    phases = ("host_prep", "upload", "gpu_exec", "sync", "readback")
    missing = [p for p in phases if p not in timing]
    if missing:
        return {
            "result": "not-recommended",
            "reason": f"missing timing phases: {missing}",
        }
    if adapter_kind != "physical":
        return {
            "result": "not-recommended",
            "reason": "software adapter result cannot recommend default GPU",
        }
    if comparison["result"] != "identical":
        return {
            "result": "not-recommended",
            "reason": "numeric divergence from CPU oracle",
        }
    return {"result": "recommended", "total_ms": sum(timing[p] for p in phases)}


def _self_check() -> None:
    limits = DeviceLimits(1 << 20, 256, 256)
    plan = plan_buffers(10_000, limits, 64)
    assert plan["result"] == "single" and plan["buffers"] == 2
    small = DeviceLimits(4096, 256, 256)
    assert plan_buffers(10_000, small, 64)["result"] == "chunked"
    oracle = cpu_oracle_step({1: (0, 0, 3, -9), 2: (10, 10, 1, 1)}, max_speed=4)
    assert oracle[1] == (3, -4, 3, -4)
    assert compare_with_oracle(oracle, dict(oracle))["result"] == "identical"
    diverged = dict(oracle)
    diverged[2] = (0, 0, 0, 0)
    assert compare_with_oracle(oracle, diverged)["gpu_role"] == "presentation-only"
    gate = activation_gate(
        "software",
        {"result": "identical"},
        {"host_prep": 1, "upload": 1, "gpu_exec": 1, "sync": 1, "readback": 1},
    )
    assert gate["result"] == "not-recommended"
    print("flock_gpu_qualification self-check ok")


if __name__ == "__main__":
    _self_check()
