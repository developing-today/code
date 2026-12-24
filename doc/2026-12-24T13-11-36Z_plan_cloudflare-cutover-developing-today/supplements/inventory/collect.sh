#!/bin/bash
# Read-only inventory collection. Secrets come from creds.env into env only; never printed.
set -u
set -a; . ~/workspace/pki-implementation/tf/creds.env; set +a
OUT=~/workspace/cloudflare-cutover-plan/inventory
ACCT=234b866b99ce2b142d7963d8d139cbfa
ZT=8c2b73848a55fdda0291aabb9fd5d4f5
ZC=6b678e8383852b0c872e87539eea2f2c

# --- Cloudflare API (uses CF_API_TOKEN from creds.env) ---
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/zones/$ZT" > "$OUT/cf-zone-developing.today.json"
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/zones/$ZC" > "$OUT/cf-zone-developing-today.com.json"
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/zones/$ZT/dns_records?per_page=100" > "$OUT/cf-records-developing.today.json"
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/zones/$ZC/dns_records?per_page=100" > "$OUT/cf-records-developing-today.com.json"
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/accounts/$ACCT/workers/scripts" > "$OUT/cf-workers-scripts.json"
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/accounts/$ACCT/workers/domains" > "$OUT/cf-workers-domains.json"
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/zones/$ZT/rulesets" > "$OUT/cf-rulesets-developing.today.json"
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/zones/$ZC/rulesets" > "$OUT/cf-rulesets-developing-today.com.json"

# --- Porkbun API (read-only retrieve) ---
for d in developing.today developing-today.com; do
  python3 - "$d" <<'PYEOF' > "$OUT/porkbun-records-$d.json"
import json, os, sys, urllib.request
d = sys.argv[1]
body = json.dumps({"apikey": os.environ["PORKBUN_API_KEY"], "secretapikey": os.environ["PORKBUN_SECRET_KEY"]}).encode()
req = urllib.request.Request(f"https://api.porkbun.com/api/json/v3/dns/retrieve/{d}", data=body, headers={"Content-Type": "application/json"})
try:
    with urllib.request.urlopen(req, timeout=60) as r:
        print(r.read().decode())
except urllib.error.HTTPError as e:
    print(json.dumps({"http_error": e.code, "body": e.read().decode(errors="replace")}))
PYEOF
done
# Porkbun domain info (nameservers as held at registrar)
for d in developing.today developing-today.com; do
  python3 - "$d" <<'PYEOF' > "$OUT/porkbun-domain-$d.json"
import json, os, sys, urllib.request
d = sys.argv[1]
body = json.dumps({"apikey": os.environ["PORKBUN_API_KEY"], "secretapikey": os.environ["PORKBUN_SECRET_KEY"]}).encode()
req = urllib.request.Request(f"https://api.porkbun.com/api/json/v3/domain/getDomain/{d}", data=body, headers={"Content-Type": "application/json"})
try:
    with urllib.request.urlopen(req, timeout=60) as r:
        print(r.read().decode())
except urllib.error.HTTPError as e:
    print(json.dumps({"http_error": e.code, "body": e.read().decode(errors="replace")}))
PYEOF
done
echo COLLECTED
