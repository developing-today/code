#!/bin/bash
set -u
set -a; . ~/workspace/pki-implementation/tf/creds.env; set +a
OUT=~/workspace/cloudflare-cutover-plan/inventory
ACCT=234b866b99ce2b142d7963d8d139cbfa
ZT=8c2b73848a55fdda0291aabb9fd5d4f5
ZC=6b678e8383852b0c872e87539eea2f2c
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/accounts/$ACCT/r2/buckets?per_page=100" > "$OUT/cf-r2-buckets.json"
curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/accounts/$ACCT/r2/buckets/pki-artifacts/domains" > "$OUT/cf-r2-pki-domains.json"
for pair in "$ZT developing.today" "$ZC developing-today.com"; do
  set -- $pair
  for s in ssl always_use_https automatic_https_rewrites min_tls_version tls_1_3 http3 ipv6 websockets; do
    curl -s -H "Authorization: Bearer $CF_API_TOKEN" "https://api.cloudflare.com/client/v4/zones/$1/settings/$s" >> "$OUT/cf-settings-$2.jsonl"
    echo >> "$OUT/cf-settings-$2.jsonl"
  done
done
# Porkbun retrieve for developing.today via curl (proxy-aware)
python3 -c "
import json,os
print(json.dumps({'apikey': os.environ['PORKBUN_API_KEY'], 'secretapikey': os.environ['PORKBUN_SECRET_KEY']}))" > /tmp/pb-body.json
curl -s -X POST -H "Content-Type: application/json" --data @/tmp/pb-body.json "https://api.porkbun.com/api/json/v3/dns/retrieve/developing.today" > "$OUT/porkbun-records-developing.today.json"
rm -f /tmp/pb-body.json
echo DONE2
