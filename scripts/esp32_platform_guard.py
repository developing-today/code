#!/usr/bin/env python3
"""ESP32 hardware platform guard (developing-today/code#5783).

Policy core for the device line: board posture measured against the
64 KiB bridge frame budget, device-owned identity provisioning,
signed firmware with rollback, OTA never bricking on power/Wi-Fi/time
failure, power behaviour declared. Hardware/design stays open.
"""

from __future__ import annotations

FRAME_BUDGET = 64 * 1024


def audit_board(board: dict) -> list[str]:
    findings = []
    if not board.get("reference_board") and not board.get("supported_family"):
        findings.append("declare one reference board or a supported family")
    if (board.get("frame_budget_bytes") or FRAME_BUDGET) > FRAME_BUDGET:
        findings.append("frame budget exceeds the bridge's 64 KiB budget")
    if (
        board.get("free_ram_bytes") is not None
        and board["free_ram_bytes"] < FRAME_BUDGET
    ):
        findings.append("free RAM below one bridge frame: cannot buffer a frame")
    if not board.get("capability_subset"):
        findings.append("declare the firmware's closed capability subset")
    return findings


def audit_provisioning(prov: dict) -> list[str]:
    findings = []
    if not prov.get("device_generated_key"):
        findings.append("device key is generated on-device, never injected/shared")
    if prov.get("shared_secret_across_devices"):
        findings.append("no shared secret across devices")
    if not prov.get("enrolment_revocation"):
        findings.append("enrolment must be revocable per device")
    return findings


def audit_ota(ota: dict) -> list[str]:
    findings = []
    if not ota.get("signed_firmware"):
        findings.append("firmware updates must be signed and verified before boot")
    if not ota.get("rollback_slot"):
        findings.append("OTA needs a rollback slot: a bad update never bricks")
    if not ota.get("power_loss_safe"):
        findings.append("OTA must survive power loss mid-write")
    if ota.get("requires_wall_clock") and not ota.get("time_failure_mode"):
        findings.append("declare behaviour when time itself misbehaves")
    if not ota.get("wifi_failure_mode"):
        findings.append(
            "declare Wi-Fi failure behaviour (retry/backoff, local function)"
        )
    return findings


def _self_check() -> None:
    assert (
        audit_board({"reference_board": "esp32-s3", "capability_subset": ["mqtt"]})
        == []
    )
    assert audit_ota({"signed_firmware": True})
    assert (
        audit_provisioning({"device_generated_key": True, "enrolment_revocation": True})
        == []
    )
    print("esp32_platform_guard self-check OK")


if __name__ == "__main__":
    _self_check()
