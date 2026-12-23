#!/usr/bin/env bash
# Read the public backup issuance key only from the local dev-tls backend.
set -euo pipefail
tls=$(cd "${1:?dev-tls directory required}" && pwd)
# Read the private address from the same development endpoint the phones use.
# Do not follow redirects, query public servers or accept an unverified CA.
api=$(python3 - "$tls/endpoint.json" <<'PY'
import ipaddress, json, sys, urllib.parse
from pathlib import Path
with open(sys.argv[1]) as source:
    endpoint = json.load(source)
url = urllib.parse.urlsplit(endpoint['api'])
address = ipaddress.IPv4Address(url.hostname)
if not (url.scheme == 'https' and url.port and url.username is None and url.password is None
        and url.path in ("", "/") and not url.query and not url.fragment
        and endpoint.get("dev_ca") and endpoint["dev_ca"] == Path(sys.argv[1]).with_name("dev-ca.crt").read_bytes().hex()
        and endpoint.get('api_name') == 'api.localhost' and
        (address.is_loopback or any(address in ipaddress.ip_network(net)
         for net in ['10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16']))):
    sys.exit('Expected a private IPv4 development endpoint')
print(f'https://{address}:{url.port}')
PY
)
public=$(curl -q --fail --silent --show-error --noproxy '*' --cacert "$tls/dev-ca.crt" \
    --write-out '\n%{http_code}' --max-time 10 --max-filesize 4096 "$api/v1/tokens/keys" |
    python3 -c 'import json, re, sys
def unique(items):
    if len(dict(items)) != len(items):
        sys.exit("Duplicate field in development token key response")
    return dict(items)
body, _, status = sys.stdin.read().rpartition("\n")
if status != "200":
    sys.exit("Unexpected development token key response")
data = json.loads(body, object_pairs_hook=unique)
if type(data.get("current")) is not int or any(type(k.get("id")) is not int for k in data["keys"]):
    sys.exit("Invalid development token key IDs")
keys = [k["public"] for k in data["keys"] if k["id"] == 1]
if data["current"] != 1 or len(keys) != 1 or not re.fullmatch("[0-9a-f]{64}", keys[0]):
    sys.exit("Unexpected development token key")
print(keys[0])')
printf '%s\n' "$public"
