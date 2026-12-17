#!/usr/bin/env bash
# Sealed sends through the api (D-0330, D-0332): CPU per request in each connection mode, from
# the processes' own CPU time (ps), with the stack from bench/sealed/stack.sh already running.
#
#   bench/sealed/suite.sh <work dir> <seeds> <name> [songbird-loadgen sealed args...]
#
# Takes the api's and delivery's CPU time before and after one `songbird-loadgen sealed` run
# (an idle stretch first gives each process's background cost, which is subtracted), and writes
# <work dir>/results/<name>.json: the load generator's figures plus `server`, the CPU seconds
# each process spent and the api's microseconds per request and per handshake.
set -euo pipefail
cd "$(dirname "$0")/../.."
W=$(cd "$1" && pwd); SEEDS=$2; NAME=$3; shift 3
B=target/release
mkdir -p "$W/results"
API_PID=$(cat "$W/api.pid"); DEL_PID=$(cat "$W/delivery.pid")
# CPU seconds of a process (user + system), from ps's [[dd-]hh:]mm:ss.ss.
cpu() { ps -o time= -p "$1" | awk '{n=split($1,a,/[-:]/); s=0; for(i=1;i<=n;i++) s=s*60+a[i]; print s}'; }
IDLE=${IDLE_SECS:-10}
a0=$(cpu "$API_PID"); d0=$(cpu "$DEL_PID"); sleep "$IDLE"
a1=$(cpu "$API_PID"); d1=$(cpu "$DEL_PID")
"$B/songbird-loadgen" sealed --api 127.0.0.1:9443 --tls-ca "$W/pki/leaf/ca.crt" --seeds "$SEEDS" \
  --json-out "$W/results/$NAME.lg.json" "$@" | grep -E '^(sealed|  t=|  storm)' || true
a2=$(cpu "$API_PID"); d2=$(cpu "$DEL_PID")
python3 - "$W/results/$NAME.lg.json" "$W/results/$NAME.json" "$IDLE" "$a0" "$a1" "$a2" "$d0" "$d1" "$d2" <<'PY'
import json, sys
src, dst, idle, a0, a1, a2, d0, d1, d2 = sys.argv[1], sys.argv[2], *map(float, sys.argv[3:])
r = json.load(open(src))
secs = r["secs"]
api_bg = (a1 - a0) / idle * secs
del_bg = (d1 - d0) / idle * secs
api = (a2 - a1) - api_bg
dlv = (d2 - d1) - del_bg
req = max(r["requests"], 1)
r["server"] = {
    "api_cpu_secs": round(a2 - a1, 3),
    "api_cpu_background_secs": round(api_bg, 3),
    "api_cores": round((a2 - a1) / secs, 3),
    "api_us_per_request": round(api / req * 1e6, 1),
    "delivery_cpu_secs": round(d2 - d1, 3),
    "delivery_cores": round((d2 - d1) / secs, 3),
    "delivery_us_per_request": round(dlv / req * 1e6, 1),
}
json.dump(r, open(dst, "w"), indent=2)
s = r["server"]; l = r["latency_us"]
print(f"{r['mode']:>5}: {r['requests_per_sec']:7.0f} req/s, {r['handshakes_per_request']:.3f} handshakes/req, "
      f"api {s['api_cores']:.2f} cores = {s['api_us_per_request']} us/req, delivery {s['delivery_cores']:.2f} cores; "
      f"message p50/p99 {l['message']['p50']}/{l['message']['p99']} us, typing p50 {l['typing']['p50']} us; "
      f"refused {r['http_401']+r['http_429']+r['http_other']+r['rejected']}, errors {r['errors']}")
PY
