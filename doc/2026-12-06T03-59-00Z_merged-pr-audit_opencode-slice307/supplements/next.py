import json, datetime

p = json.load(open("task27725.json"))["task"]["payload"]
nums = json.load(open("task21608.json"))["task"]["payload"]["slice"]["pr_numbers"]
nextnums = nums[nums.index(1918) + 1 :]
assert len(nextnums) == 11
p["problem"] = (
    "Recover the final 11 missing source-backed OpenCode batch-3 receipts from task21608 original 250-PR snapshot, after slice307. Preserve previous receipts; do not repeat census."
)
p["evidence"] = [
    "Task21608 original frozen snapshot ends with this exact 11-item set after PR1918.",
    "Slice307 task27725 owns the preceding exact20 and is not duplicated.",
]
p["acceptance"] = [
    "Ledger contains exactly these final 11 PRs once each with spawning issue or no-issue, verdict, public source evidence, exact-one outcome-label readback, and live queue coverage for any new gap.",
    "Reconcile original 250-item snapshot against tracker receipts; route any remaining absent receipts without broad repeat census. Keep trackers 13879 and 13871 OPEN.",
]
p["slice"].update(
    number=308,
    pr_numbers=nextnums,
    parent_task=27725,
    criterion="Final 11 snapshot entries have source-backed PR-versus-issue ledger on code#13879.",
    done_check="Readback ledger PR-number set equals these 11 without duplicates; verify exact-one audit outcome each.",
    owned_paths=["audit-7/lane-4/opencode-batch3-receipts-1921-1944"],
)
p["dedupe"] = {
    "checked_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
    "basis": "Read all 216 tracker comments and current queued/claimed/parked code-pilot listing: no receipt or competing range for final11.",
}
p["dedupe_key"] = "repo-health:v1:slice:developing-today/code:issue:13879:slice-308"
p["title"] = "AUDIT-7 OpenCode batch3: recover final11 missing receipts (PR1921-1944)"
p["context_refs"].append(
    "https://github.com/developing-today/code/issues/13879#issuecomment-7451024064"
)
json.dump(p, open("next-packet.json", "w"), indent=2)
print(nextnums)
