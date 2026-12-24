"""Loopback-only relevance and Photon agreement on relevance_fixture.py data."""
import argparse
from collections import Counter
from dataclasses import dataclass
from http.client import HTTPConnection
import json
from pathlib import Path
from urllib.parse import urlencode

from relevance_fixture import rows


@dataclass(frozen=True)
class Case:
    group: str
    label: str
    target: int | None
    path: str


def case(group, label, target, route="api", **params):
    return Case(group, label, target, "/" + route + "?" + urlencode(dict(limit=5, **params), doseq=True))


def cases():
    # The target is a hand-chosen, best answer in the known synthetic map.
    # These judgments are independent of either search implementation.
    for label, query, target, language in [
        ("romanian-unaccented", "Bucuresti", 102, "ro"),
        ("romanian-exonym", "Bucharest", 102, "en"),
        ("historic-name", "Kronstadt", 101, "de"),
        ("city-fr", "Bucarest", 102, "fr"),
        ("umlaut", "Munchen", 104, "de"),
        ("italian-exonym", "Monaco di Baviera", 104, "it"),
        ("austrian-exonym", "Vienne", 105, "fr"),
        ("greek-tonos", "Αθηνα", 109, "el"),
        ("greek-exonym", "Athens", 109, "en"),
        ("japanese", "東京都", 110, "ja"),
        ("japanese-poi", "星空図書館", 410, "ja"),
        ("japanese-exonym", "Starlight Library", 410, "en"),
        ("polish", "Lodz", 111, "pl"),
        ("polish-poi", "Biblioteka Ksiezycowa", 411, "pl"),
        ("czech-poi", "Modra Knihovna", 409, "cs"),
        ("spanish", "Plaza del Sueno", 412, "es"),
        ("apostrophe", "Musee de l'Etoile", 408, "fr"),
        ("decomposed-unicode", "Mu\u0308nchen", 104, "de"),
        ("sharp-s", "Rosenstrasse Wien", 205, "de"),
    ]:
        yield case("language", label, target, q=query, lang=language)

    for label, query, target in [
        ("hyphen", "clujna", 103), ("interior", "napoc", 103),
        ("leading", "bucur", 102), ("multi", "parcul izvo", 406),
        ("exact-over-prefix", "Brasov", 101), ("cafe-neighbors", "Cafe Solaris", 404),
        ("suffix-competition", "Piata Veche", 413), ("finish-word", "Piata Veche ", 413),
        ("near-identical", "Atelier Meridian", 417), ("one-vowel", "Atelier Meridien", 418),
        ("ambiguous-city", "Paris", 106), ("ambiguous-prefix", "Munch", 104),
    ]:
        yield case("completion", label, target, q=query)

    for label, query, target in [
        ("transposition", "Brasvo", 101), ("missing-letter", "Bucureti", 102),
        ("extra-letter", "Muunchen", 104), ("letter-change", "Pragye", 108),
        ("two-errors", "Bucresit", 102), ("multi-word", "Atelire Meridian", 417),
        ("multi-last", "Parcul Izvoarellor", 406), ("missing-space", "GreenRiver Park London", 415),
        ("greek-substitution", "Αθήνσ", 109), ("number-and-typo", "Strada Luminilor 17 Brasvo", 301),
    ]:
        yield case("typo", label, target, q=query)

    for label, query, target in [
        ("street-city", "Strada Luminilor Brasov", 201),
        ("city-street", "Bucuresti, Strada Luminilor", 203),
        ("leading-number", "17 Strada Luminilor Brasov", 301),
        ("middle-number", "Strada Luminilor 17 Brasov", 301),
        ("trailing-number", "Brasov Strada Luminilor 17", 301),
        ("number-suffix", "Strada Luminilor 17A Brasov", 302),
        ("longer-number", "Strada Luminilor 170 Brasov", 303),
        ("similar-street", "Strada Luminii 17 Brasov", 304),
        ("other-city", "Strada Luminilor 17 Bucharest", 305),
        ("czech-slash", "Nabrezi Modre 100/9 Praha", 309),
        ("german-house", "Rosenstraße 8 München", 306),
        ("hyphenated-city", "Calea Gradinilor 23 Cluj-Napoca", 312),
        ("greek-house", "Οδός Αστεριών 45 Αθήνα", 313),
        ("postcode", "4 Meadow Lane SW1A 1AA", 310),
    ]:
        yield case("address", label, target, q=query)

    for label, target, params in [
        ("city", 101, dict(city="Brasov")),
        ("city-typo", 101, dict(city="Brasvo")),
        ("country", 107, dict(city="Paris", countrycode="US")),
        ("street", 201, dict(city="Brașov", street="Strada Luminilor")),
        ("district", 181, dict(city="Brasov", district="Cartierul Stelelor")),
        ("house", 301, dict(city="Brasov", street="Strada Luminilor", housenumber="17")),
        ("suffix", 302, dict(city="Brasov", street="Strada Luminilor", housenumber="17A")),
        ("prefix-collision", 303, dict(city="Brasov", street="Strada Luminilor", housenumber="170")),
        ("house-postcode", 304, dict(street="Strada Luminii", housenumber="17", postcode="500112")),
        ("house-exonym", 305, dict(city="Bucharest", street="Strada Luminilor", housenumber="17")),
        ("country-house", 307, dict(countrycode="AT", street="Rosenstraße", housenumber="8")),
        ("street-postcode", 206, dict(street="Rue de la Comete", postcode="75007")),
        ("czech", 309, dict(city="Praha", street="Nábřeží Modré", housenumber="100/9")),
        ("british", 310, dict(city="London", countrycode="GB", street="Meadow Lane", housenumber="4")),
        ("canadian", 311, dict(city="London", countrycode="CA", street="Meadow Lane", housenumber="4")),
    ]:
        yield case("structured", label, target, "structured", **params)

    for label, target, params in [
        ("country", 113, dict(q="London", countrycode="ca")),
        ("bbox", 107, dict(q="Paris", bbox="-96,33,-95,34")),
        ("tag", 403, dict(q="Cafe Solis", osm_tag="shop:supermarket")),
        ("category", 406, dict(q="Izvoarelor", include="osm.leisure.park")),
        ("negative-tag", 407, dict(q="Izvoarelor", osm_tag="!leisure")),
        ("layer", 204, dict(q="Rosenstraße", layer="street", countrycode="de")),
        ("poi-country", 405, dict(q="Cafe Solis", countrycode="DE", osm_tag="amenity:cafe")),
        ("category-only", 415, dict(include="osm.leisure.park", countrycode="GB")),
    ]:
        yield case("filters", label, target, **params)

    for label, query, target, x, y in [
        ("paris-us", "Paris", 107, -95.551, 33.661),
        ("paris-fr", "Paris", 106, 2.351, 48.861),
        ("london-ca", "London", 113, -81.249, 42.979),
        ("london-gb", "London", 112, -0.129, 51.511),
        ("park-ca", "Green River Park", 416, -81.24, 42.98),
        ("cafe-ro", "Cafe Solis", 401, 25.5904, 45.6470),
        ("cafe-de", "Cafe Solis", 405, 11.582, 48.137),
    ]:
        yield case("bias", label, target, q=query, lat=y, lon=x, zoom=14, location_bias_scale=0.1)

    for label, query, target, params in [
        ("locale", "Central Garden Cafe 428 Brasov", 10428, {}),
        ("country", "Central Garden Cafe 637", 13637, dict(countrycode="de")),
        ("postal-region", "Central Garden Cafe 321 London", 17321, dict(countrycode="ca")),
        ("ordinal", "Central Garden Cafe 009", 15009, dict(countrycode="fr")),
        ("interior", "Garden Cafe 575 Wien", 14575, {}),
        ("bias", "Central Garden Cafe 512", 11512, dict(lat=44.463, lon=26.125, zoom=16)),
        ("typo", "Centarl Garden Cafe 345", 13345, dict(countrycode="de")),
        ("bbox", "Central Garden Cafe 312", 10312, dict(bbox="25.61,45.67,25.64,45.69")),
    ]:
        yield case("frequency", label, target, q=query, **params)

    for label, target, x, y, params in [
        ("house", 301, 25.591, 45.6522, {}),
        ("suffix", 302, 25.591, 45.6524, {}),
        ("street", 201, 25.591, 45.6523, dict(osm_tag="highway:residential")),
        ("cafe", 401, 25.5904, 45.647, dict(osm_tag="amenity:cafe")),
        ("park", 415, -0.124, 51.507, {}),
        ("dense", 10428, 25.621, 45.6815, {}),
    ]:
        yield case("reverse", label, target, "reverse", lat=y, lon=x, radius=0.5, **params)

    for label, route, params in [
        ("country-conflict", "api", dict(q="Cluj-Napoca", countrycode="JP")),
        ("tag-conflict", "api", dict(q="Cafe Solis", osm_tag="railway:station")),
        ("empty-box", "api", dict(q="London", bbox="12,11,13,12")),
        ("nonsense", "api", dict(q="qxzyrrrv")),
        ("structured-conflict", "structured", dict(city="Brașov", countrycode="FR")),
        ("open-sea", "reverse", dict(lat=0, lon=0, radius=0.5)),
    ]:
        yield case("empty", label, None, route, **params)


def challenges():
    # Exploratory stress set added after inspecting the first 105 results.
    # Run and report separately. Unrecognized stop words and address
    # abbreviations intentionally test how much evidence a query can lose.
    for label, query, target in [
        ("joined-street", "StradaLuminilor 17 Brasov", 301),
        ("joined-house", "Strada Luminilor17 Brasov", 301),
        ("split-suffix", "Strada Luminilor 17 A Brasov", 302),
        ("reordered-number", "17A, Brașov, Strada Luminilor", 302),
        ("localized-ordinal", "Strada Luminilor nr. 17 Brașov", 301),
        ("abbreviated-street", "Str. Luminii 17 Brașov", 304),
        ("german-short", "Rosenstr. 8 München", 306),
        ("british-short", "4 Meadow Ln London GB", 310),
        ("canadian-joined", "MeadowLane 4 London Canada", 311),
        ("compressed-postal", "Meadow Lane 4 SW1A1AA", 310),
        ("mixed-address", "Bucharest 010222 Luminilor 17", 305),
        ("letter-typo", "Strada Lumniilor 17A Brasov", 302),
        ("missing-preposition", "Rue Comete 12 Paris", 308),
        ("district-context", "Strada Luminilor 17 Cartierul Stelelor", 301),
        ("numbers-only-context", "17A 500111", 302),
    ]:
        yield case("shorthand", label, target, q=query)

    for label, query, target in [
        ("partial-city", "Strada Lumini 17 Bras", 304),
        ("partial-street", "Strada Lumi 170 Brasov", 303),
        ("partial-cafe", "Cafe Sola Brasov", 404),
        ("space-vs-compound", "ClujNapoca Piata Veche Nord", 414),
        ("typo-joined", "GreenRiver Park London GB", 415),
        ("stopword", "Musee Etoile Paris", 408),
        ("accent-preserved", "Plaza Sueño Sevilla", 412),
        ("interior-hyphen", "Calea Gradinilor 23 Napoca", 312),
        ("translated-parent", "Central Garden Café 315 Munich", 13315),
        ("accent-and-country", "Café Solis München DE", 405),
        ("mixed-language", "星空図書館 Tokyo", 410),
        ("mixed-greek", "Οδός Αστεριών 45 Athens", 313),
        ("partial-greek", "Οδός Αστερ Αθήνα", 212),
        ("german-compound", "Rosen Strasse 8 Wien", 307),
        ("encoded-street", "4 Meadow Lane, London, CA", 311),
    ]:
        yield case("composition", label, target, q=query)

    for label, target, params in [
        ("street-typo", 201, dict(street="Strada Lumnilor", city="Brașov")),
        ("street-partial", 204, dict(street="Rosenstr", city="München")),
        ("house-neighbor", 302, dict(street="Strada Luminilor", city="Brașov", housenumber="17a")),
        ("district-typo", 181, dict(city="Brasov", district="Cartierul Steleor")),
        ("district-house", 301, dict(city="Brasov", district="Cartierul Stelelor", street="Strada Luminilor", housenumber=17)),
        ("postal-compact", 310, dict(street="Meadow Lane", postcode="SW1A1AA", housenumber=4)),
        ("parent-german", 301, dict(city="Kronstadt", street="Strada Luminilor", housenumber=17)),
        ("interior-city", 312, dict(street="Calea Grădinilor", city="Napoca", housenumber=23)),
        ("country-constraint", 113, dict(city="Londn", countrycode="CA")),
        ("greek-latin", 313, dict(city="Athens", street="Οδός Αστεριών", housenumber=45)),
    ]:
        yield case("structured", label, target, "structured", **params)

    # In the repeated-name grid each location is an exact branch centroid.
    # Label the nearest branch and distinguish distance bias from hard bounds.
    for block, branch in [(0, 0), (1, 142), (2, 356), (4, 498), (6, 639)]:
        oid = 10000 + block * 1000 + branch
        point = next(p["centroid"] for p in rows() if p["object_id"] == oid)
        yield case("nearby", f"branch-{oid}", oid, q="Central Garden Cafe",
                   lon=point[0], lat=point[1], zoom=18, location_bias_scale=0)

    for label, target, params in [
        ("tag-and-bounds", 401, dict(q="Solis", osm_tag="amenity:cafe", bbox="25.58,45.64,25.61,45.66")),
        ("exclude", 407, dict(q="Izvoarelor", exclude="osm.leisure.park")),
        ("repeated-country", 106, dict(q="Paris", countrycode=["DE", "FR"])),
        ("include-branches", 406, dict(q="Izvoarelor", include="osm.leisure.park,osm.tourism.museum")),
        ("multiple-layer", 212, dict(q="Οδός Αστεριών", layer=["city", "street"])),
        ("negative-pair", 403, dict(q="Cafe Solis", osm_tag="!amenity:cafe")),
        ("only-park", 416, dict(q="Green River Park", countrycode="ca", osm_tag="leisure:park")),
        ("value-only", 405, dict(q="Cafe Solis", countrycode="de", osm_tag=":cafe")),
    ]:
        yield case("filter-mix", label, target, **params)


def fetch(conn, sample):
    conn.request("GET", sample.path, headers={"Accept": "application/json"})
    response = conn.getresponse()
    data = json.loads(response.read())
    if response.status != 200 or data.get("type") != "FeatureCollection":
        return {"status": response.status, "ids": None, "rank": 0, "correct": False}, data
    features = data["features"]
    if len(features) > 5:
        raise ValueError(f"{sample.label}: ignored limit")
    ids = [feature["properties"]["osm_id"] for feature in features]
    rank = ids.index(sample.target) + 1 if sample.target in ids else 0
    return {"status": response.status, "ids": ids, "rank": rank, "correct": rank == 1 if sample.target else not ids}, data


def summarize(results):
    groups = sorted({row["group"] for row in results}) + ["total"]
    print("group         n   Java@1  Rust@1  Java@5  Rust@5   IDs=  JSON=")
    summary = {}
    for group in groups:
        subset = [row for row in results if group == "total" or row["group"] == group]
        scores = {"count": len(subset)}
        for name in ("java", "rust"):
            scores[name + "_errors"] = sum(row[name]["ids"] is None for row in subset)
            scores[name + "_top1"] = sum(row[name]["correct"] for row in subset)
            scores[name + "_top5"] = sum(row[name]["rank"] > 0 if row["target"] else row[name]["correct"]
                                        for row in subset)
        scores["ordered_ids"] = sum(row["java"]["ids"] is not None and row["java"]["ids"] == row["rust"]["ids"] for row in subset)
        scores["equal_json"] = sum(row["equal_json"] for row in subset)
        print(f"{group:12} {len(subset):3} {scores['java_top1']:7} {scores['rust_top1']:7}"
              f" {scores['java_top5']:7} {scores['rust_top5']:7} {scores['ordered_ids']:6} {scores['equal_json']:6}")
        summary[group] = scores
    positive = [row for row in results if row["target"] is not None]
    for name in ("java", "rust"):
        ranks = Counter(row[name]["rank"] for row in positive)
        mrr = sum(count / rank for rank, count in ranks.items() if rank) / len(positive)
        summary[name + "_mrr5"] = mrr
        print(f"{name} MRR@5={mrr:.4f} over {len(positive)} positives, errors={summary['total'][name + '_errors']}")
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--suite", choices=["main", "challenges"], default="main")
    parser.add_argument("--java-port", type=int, default=24332)
    parser.add_argument("--rust-port", type=int, default=24333)
    parser.add_argument("--report", type=Path, help="write JSON with per-case IDs and ranks to a new file")
    parser.add_argument("--misses", action="store_true", help="print Rust misses against the labels")
    parser.add_argument("--strict", action="store_true", help="fail on any Java mismatch or invalid response")
    args = parser.parse_args()
    tests = list(cases() if args.suite == "main" else challenges())
    ids = {p["object_id"] for p in rows()}
    if len({(c.group, c.label) for c in tests}) != len(tests):
        raise ValueError("case labels must be unique within each group")
    if not {c.target for c in tests if c.target} <= ids:
        raise ValueError("label names a target missing from the fixture")
    java = HTTPConnection("127.0.0.1", args.java_port, timeout=15)
    rust = HTTPConnection("127.0.0.1", args.rust_port, timeout=15)
    results = []
    try:
        for sample in tests:
            left, expected = fetch(java, sample)
            right, actual = fetch(rust, sample)
            for result in (left, right):
                if result["ids"] and not set(result["ids"]) <= ids:
                    raise ValueError(f"{sample.label}: server returned IDs outside the relevance fixture")
            same = left["status"] == right["status"] and expected == actual
            results.append({**vars(sample), "java": left, "rust": right, "equal_json": same})
            if args.misses and not right["correct"]:
                print(f"{sample.group}/{sample.label} expected={sample.target} java={left['ids']} rust={right['ids']}")
    finally:
        java.close()
        rust.close()
    if any(not any(row[name]["ids"] for row in results) for name in ("java", "rust")):
        raise ValueError("no successful hits, check the selected server and index")
    summary = summarize(results)
    if args.report:
        with args.report.open("x", encoding="utf-8") as file:
            json.dump(dict(suite=args.suite, summary=summary, cases=results), file, ensure_ascii=False, indent=2)
            file.write("\n")
    totals = summary["total"]
    if args.strict and (totals["equal_json"] != len(tests) or totals["java_errors"] or totals["rust_errors"]):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
