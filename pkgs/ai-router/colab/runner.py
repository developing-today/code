"""Colab batch runner: claim -> compute -> complete loop.

Paste into a Colab notebook (GPU runtime). Token via Colab secrets
(AI_ROUTER_TOKEN, ai:batch cap) — never hardcode. Embed items must
use the Atlas pinned model for space "atlas"
(Snowflake/snowflake-arctic-embed-m-v2.0, 768d) or results will not
compare with stored vectors. Poll >=15s; lease default 900s.
"""

import os, time, requests

BASE = os.environ.get(
    "AI_ROUTER_BASE", "https://ai-router.developing-today.workers.dev"
)
H = {"Authorization": f"Bearer {os.environ['AI_ROUTER_TOKEN']}"}


def compute(item):
    # TODO per kind: embed (sentence-transformers, pinned model),
    # rerank (cross-encoder), decision (small LLM). Return JSON-able.
    raise NotImplementedError(item["kind"])


while True:
    r = requests.post(
        f"{BASE}/batch/claim", json={"runner_id": "colab"}, headers=H, timeout=30
    )
    r.raise_for_status()
    body = r.json()
    if not body.get("job"):
        time.sleep(body.get("poll_after_seconds", 15))
        continue
    job, token = body["job"], body["claim_token"]
    results = {}
    for item in job["items"]:
        try:
            results[item["id"]] = compute(item)
        except Exception as e:
            results[item["id"]] = {"error": str(e)}
    r = requests.post(
        f"{BASE}/batch/{job['job_id']}/complete",
        json={"claim_token": token, "results": results},
        headers=H,
        timeout=60,
    )
    print(job["job_id"], r.status_code, r.text[:200])
