"""Loopback-only HTTP contract probe. Run against the two bench/fixture.py indexes.

python3 -B tests/photon_http_probe.py --java-port 24324 --rust-port 24325 --strict

Compares every status, Content-Type and decoded body. Never sends a request to
a non-local host or follows a redirect. Reports only case IDs, never payloads.
"""
import argparse
from collections import Counter
from contextlib import closing
from http.client import HTTPConnection
import json


PARAMETERS = [
    "x=1", "", "limit=bad", "limit=", "lang=zz", "lang=", "lang=default", "lang=de", "lang=en",
    "lang=DE", "lang=en-US", "lang=&lang=de", "layer=poi", "layer=locality&layer=town",
    "osm_tag=:", "osm_tag=place:", "osm_tag=place:!", "osm_tag=place:city:", "osm_tag=%20",
    "osm_tag=place&osm_tag=test:test:2", "osm_tag=", "include=a", "include=a.b,c.d", "include=",
    "exclude=a..b", "geometry=1", "geometry=", "dedupe=no", "debug=true", "limit=0", "limit=-1",
    "limit=+1", "limit=%2B1", "limit=10.0", "limit=2147483648", "limit=%D9%A1",
    "limit=10&limit=oops", "limit=001", "limit=1&", "&", "&&", "lang=undeclared&language=de",
    "layer=CITY", "%71=B", "%20q=Berlin", "=2", "%26=", "lang=fr&geometry=1", "lat=-1&lon=1",
]
COORDINATES = [
    "", "x=1", "lat=1", "lon=2", "lat=91", "lon=181", "lat=-91&lon=200", "lat=NaN", "lat=0&lon=",
    "lat=&lon=0", "lat=3&lon=NaN", "lat=+0+&lon=-5", "lat=Infinity&lon=0", "lat=-inf&lon=0",
    "lat=5f&lon=1.0d", "lat=0x1.0p2&lon=1", "lat=.0&lon=0", "lat=+&lon=0", "lat=bad&lang=x",
    "lon=bad&lang=x", "lat=91&limit=%20", "lat=1&lon=2&radius=-1", "lat=1&lon=2&radius=-10",
    "lat=44.4268&lon=26.1025&radius=0", "lat=1&lon=2&radius=NaN", "lat=1&lon=2&radius=Infinity",
    "lat=44.4268&lon=26.1025&distance_sort=0", "lat=1&lon=2&radius=12d",
    "lat=1&lon=2&radius=1%20",
]
LANGUAGES = [
    "de", "en", "de-AT,en;q=0.1", "de;q=0,en;q=0.4", "en;q=0,en;q=1",
    "en;q=0.1,fr;q=0.2,en;q=0.9", "en,", "en,,de", "*;q=1,en;q=0.5", "en;q=1.3", "en;q=0.0001",
    "en; q = 1", "en-US;q=0,en", "en;q=0,en-US", "*-US,en", "en-*,fr", "en--,fr", "en;q=NaN",
    "de;other=1,en", "accept-language: en", "EN_us,fr", "en;Q=1", "e n", "English,fr",
    "de,de-DE;q=0.9", "en-x-uk,fr",
]
FORWARD = [
    "q", "q=", "q=+", "q=%C2%A0", "q=%E2%80%87", "q=%EF%BB%BF", "q=%1C", "q=Bucur&lat=33",
    "q=Bucur&lon=-181", "q=Bucur&lon=Infinity", "q=Bucur&lat=Inf&lon=0",
    "q=Bucur&location_bias_scale=0.4f", "q=Bucur&location_bias_scale=inf", "q=Bucur&zoom=3.0",
    "q=Bucur&bbox=0,0,9,10,", "q=Bucur&bbox=1d,2d,3d,4d", "q=Bucur&bbox=0x0p0,0,90,90",
    "q=Bucur&bbox=90,0,-1,90", "q=Bucur&countrycode=ro,fr",
    "q=Bucur&countrycode=RO&countrycode=DE", "q=Bucur&countrycode=", "q=Bucur&layer=city&layer=",
    "q=Bucur&layer=city&layer=street", "q=Bucur&include=osm.place.city",
    "q=Bucur&osm_tag=place:!hamlet", "q=Bucur&osm_tag=place:city", "q=Bucur&bad=1&bad2=3",
    "include=osm.place.city&limit=1",
]
STRUCTURED = [
    "city=", "street=", "postcode=", "state=", "countrycode=", "countrycode=RO&city=Bucuresti",
    "countrycode=DE&countrycode=RO&city=Bucuresti", "housenumber=1", "city=Paris&city=Bucuresti",
]

ROUTES = {"api": "q=Bucur", "reverse": "lat=44.4268&lon=26.1025", "structured": "city=Bucuresti"}


def requests():
    for route, prefix in ROUTES.items():
        for raw in PARAMETERS:
            yield route, prefix + "&" + raw, "", "GET"
        for raw in COORDINATES:
            yield route, raw, "", "GET"
        for language in LANGUAGES:
            yield route, prefix, language, "GET"
        for method in ["HEAD", "OPTIONS", "POST", "DELETE"]:
            yield route, prefix, "", method
        for suffix in ["/", "//", "///", "/missing"]:
            yield route + suffix, prefix, "", "GET"
    for raw in FORWARD:
        yield "api", raw, "", "GET"
    for raw in STRUCTURED:
        yield "structured", raw, "", "GET"
    for route in ["", "unknown", "metrics", "status", "Status", "api.csv", "API"]:
        yield route, "", "", "GET"


def fetch(conn, route, raw, language, method):
    path = "/" + route + ("?" + raw if raw else "")
    conn.request(method, path, headers={"Accept": "application/json", "Accept-Language": language})
    response = conn.getresponse()
    body = response.read(1_048_577)
    if len(body) > 1_048_576:
        raise ValueError("Body exceeds probe limit")
    if body:
        try:
            body = json.loads(body)
        except ValueError:
            pass  # Compare an unexpected non-JSON response byte-for-byte.
    return response.status, response.getheader("Content-Type"), body, response.getheader("Cache-Control")


def only_parameter_order_differs(left, right):
    # Java's Set iteration order varies between JVM starts. Report the
    # diagnostic separately, but retain the raw mismatch in strict mode.
    if not all(isinstance(v, dict) and v.keys() == {"message"} and
               isinstance(v["message"], str) and v["message"].endswith("]")
               for v in (left, right)):
        return False
    marker = "  Allowed parameters are: ["
    prefix, sep, fields = left["message"][:-1].partition(marker)
    other, sep2, fields2 = right["message"][:-1].partition(marker)
    return bool(sep and sep2 and prefix == other and fields != fields2 and
                sorted(fields.split(", ")) == sorted(fields2.split(", ")))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--java-port", type=int, default=24324)
    parser.add_argument("--rust-port", type=int, default=24325)
    parser.add_argument("--strict", action="store_true")
    args = parser.parse_args()
    if any(not 1024 <= p <= 65535 for p in (args.java_port, args.rust_port)):
        parser.error("Use loopback ports in 1024..65535")
    counts = Counter(parameter_order_only=0)
    mismatches = []
    with closing(HTTPConnection("127.0.0.1", args.java_port, timeout=5)) as java, closing(
        HTTPConnection("127.0.0.1", args.rust_port, timeout=5)
    ) as rust:
        for i, sample in enumerate(requests(), 1):
            ref = fetch(java, *sample)
            got = fetch(rust, *sample)
            counts["requests"] += 1
            counts["status_matches"] += ref[0] == got[0]
            counts["content_type_matches"] += ref[1] == got[1]
            counts["body_matches"] += ref[2] == got[2]
            counts["rust_no_store"] += got[3] == "no-store"
            if ref[:3] != got[:3]:
                if ref[:2] == got[:2] and only_parameter_order_differs(ref[2], got[2]):
                    counts["parameter_order_only"] += 1
                mismatches.append(i)
    print(json.dumps({**counts, "different_cases": mismatches}))
    if counts["rust_no_store"] != counts["requests"] or (args.strict and mismatches):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
