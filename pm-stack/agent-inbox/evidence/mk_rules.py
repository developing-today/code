import json, urllib.request, urllib.error

UA = {
    "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"
}
ZONE = "d9632853730f95d9c252c7c637051fe7"
token = open("/home/hatch/workspace/.secrets-tmp/cf-day-token.txt").read().strip()


def call(method, url, body=None):
    req = urllib.request.Request(url, method=method)
    for k, v in UA.items():
        req.add_header(k, v)
    req.add_header("Authorization", "Bearer " + token)
    data = None
    if body is not None:
        data = json.dumps(body).encode()
        req.add_header("Content-Type", "application/json")
    try:
        with urllib.request.urlopen(req, data=data, timeout=30) as r:
            return r.status, json.loads(r.read().decode())
    except urllib.error.HTTPError as e:
        try:
            return e.code, json.loads(e.read().decode())
        except Exception:
            return e.code, {}


addrs = ["inbox", "codes", "alerts", "builds", "signups", "vendor", "test"]
for i, a in enumerate(addrs, start=11):
    body = {
        "name": f"agent-inbox: {a}@agents.security.cab",
        "matchers": [
            {"type": "literal", "field": "to", "value": f"{a}@agents.security.cab"}
        ],
        "actions": [{"type": "worker", "value": ["agent-inbox"]}],
        "enabled": True,
        "priority": i,
    }
    status, res = call(
        "POST",
        f"https://api.cloudflare.com/client/v4/zones/{ZONE}/email/routing/rules",
        body,
    )
    r = res.get("result") or {}
    print(
        status,
        "ok" if res.get("success") else "FAIL",
        r.get("name"),
        r.get("id"),
        res.get("errors"),
    )
