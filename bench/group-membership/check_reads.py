"""Combine the LAN meter with complete Xcode system battery intervals only."""
import csv
from datetime import datetime
import sys
import xml.etree.ElementTree as ET
from statistics import mean


def power_samples(toc, power):
    epoch = datetime.fromisoformat(ET.parse(toc).findtext(".//start-date"))
    start = round(epoch.timestamp() * 1000)
    tree = ET.parse(power)
    ids = {e.attrib["id"]: e.text for e in tree.iter() if "id" in e.attrib}

    def value(e):
        return float(ids[e.get("ref")] if "ref" in e.attrib else e.text)

    for row in tree.findall(".//row"):
        if row[2].tag == "percent-per-hour":
            yield start + value(row[0])/1e6, value(row[1])/1e6, value(row[2]), value(row[3])


def read(path):
    with open(path, newline="") as f:
        return list(csv.DictReader(f))


def require(ok, label):
    if not ok:
        raise ValueError(f"invalid data in {label}")


def combine(phone, server, toc, power, out):
    p, s = read(phone), read(server)
    require(len(p) == len(s) == 16, "phase counts")
    intervals = list(power_samples(toc, power))
    rows = []
    for i, (a, b) in enumerate(zip(p, s)):
        require(a["phase"] == b["phase"] == str(i) and a["requests"] == b["requests"], i)
        lo, hi = int(a["start_ms"]), int(a["end_ms"])
        samples = [(d, v, light) for t, d, v, light in intervals if t >= lo and t+d <= hi]
        require(samples and 7000 <= hi-lo <= 7500, i)
        ms = sum(d for d, _, _ in samples)
        strength = sum(d*v for d, v, _ in samples) / ms
        brightness = {light for _, _, light in samples}
        require(len(brightness) == 1, i)
        a.pop("start_ms")
        a.pop("end_ms")
        rows.append(dict(a, **{k:b[k] for k in ("handshakes", "tls_up", "tls_down")},
                         samples=len(samples), sample_ms=round(ms, 3),
                         system_pct_per_hour=round(strength, 5), brightness=brightness.pop()))
    summarize(rows)
    with open(out, "w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=rows[0], lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def summarize(rows):
    expected = dict(idle=0, put=1, one=1, four=4, five=28, sixteen=28, resume=28, grouped=16)
    require(len(rows) == 16, "phase count")
    for i, row in enumerate(rows):
        name = list(expected)[min(i, 15-i)]
        require(int(row["phase"]) == i and row["workload"] == name and
                int(row["handshakes"]) == expected[name] and
                int(row["requests"]) == (0 if name == "idle" else 28) and
                float(row["sample_ms"]) > 0, i)
    for i, name in enumerate(expected):
        phases = [rows[i], rows[-1-i]]
        ms = sum(float(r["sample_ms"]) for r in phases)
        power = sum(float(r["sample_ms"])*float(r["system_pct_per_hour"]) for r in phases) / ms
        print(name, mean(int(r["tls_up"])+int(r["tls_down"]) for r in phases),
              [int(r["median_us"])/1000 for r in phases], round(power, 2))


if __name__ == "__main__":
    if len(sys.argv) == 2:
        summarize(read(sys.argv[1]))
    else:
        combine(*sys.argv[1:])
