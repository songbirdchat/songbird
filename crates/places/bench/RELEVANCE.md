# Geocoder relevance baseline

This comparison uses synthetic public-place names, invented test POIs and deterministic coordinates. No personal data, live queries or external geocoding endpoints are involved. It measures the order of returned places and checks the response against the pinned Java binary.

## Run locally

From the places crate, supply the pinned Photon 1.3.0 JAR and JDK 21. Build the candidate with `cargo build --release --locked`. The two servers share one source file and use separate database directories. The scripts use only Python's standard library. The fixture and optional JSON reports are created exclusively, so use fresh paths for new runs.

```sh
mkdir -p target/relevance/java
python3 -B bench/relevance_fixture.py target/relevance/fixture.jsonl
export LANGS=en,de,fr,ro,cs,el,ja,it,es,pl
java -XX:ActiveProcessorCount=2 -Xms256m -Xmx1g -jar "$PHOTON_JAR" import \
  -data-dir target/relevance/java -j 2 -languages "$LANGS" -import-file target/relevance/fixture.jsonl
target/release/songbird-places import -data-dir target/relevance/candidate -j 1 \
  -languages "$LANGS" -import-file target/relevance/fixture.jsonl
```

Start each foreground service in its own terminal. Both bind to loopback. Stop them with Ctrl-C when finished.

```sh
java -XX:ActiveProcessorCount=2 -Xms256m -Xmx1g -jar "$PHOTON_JAR" serve \
  -data-dir target/relevance/java -j 2 -listen-ip 127.0.0.1 -listen-port 24332
```

```sh
target/release/songbird-places serve -data-dir target/relevance/candidate -j 2 \
  -listen-ip 127.0.0.1 -listen-port 24334
```

```sh
python3 -B bench/relevance.py --rust-port 24334 --report target/relevance/main.json --misses
python3 -B bench/relevance.py --rust-port 24334 --suite challenges --report target/relevance/stress.json --misses
```

The driver defaults to the frozen Rust baseline on port 24333. Use `--strict` to fail on response discrepancies or errors. For development, inspect the named cases and returned IDs in each report. An improved ranking can change Java agreement in either direction.

## Corpus and labels

[Fixture generator](relevance_fixture.py) emits 5,181 places in 1,930,587 bytes. The first 61 include 17 cities with localized names, a district, 12 streets, 13 buildings and 18 POIs. Eight cities each contain 640 synthetic numbered cafe branches. The dense grid tests competition for the same terms and location bias. Generated IDs are unique across all object types. Address lines reference earlier rows, including a district and adjacent house numbers 17, 17A and 170. Labels refer to the ID of the intended synthetic place. The dataset includes no source extracts from OSM.

[Judgments](relevance.py) use a single preferred ID per positive lookup. A miss, invalid response or absent preferred ID receives zero. Top-1 measures whether the preferred ID is first. Top-5 measures whether it appears anywhere in the first five. Six deliberately empty queries require a successful empty FeatureCollection and count in both columns. Mean reciprocal rank at five averages 1/rank over positive lookups, including zeros for misses. Agreement compares successful ordered ID lists and, separately, HTTP status and parsed JSON bodies. It ignores JSON object key order, retains array ordering, and does not check response headers or latency.

- The main suite has 99 positive and 6 empty cases. Labels were fixed before scoring this run. Some cases reflect prior exploration, including typo and prefix behavior.
- The separate challenge suite was added after examining the first results. It has 53 positive cases targeting shorthand, joined or split tokens, omitted words, repeated names and partial addresses. Labels encode intended queries, including the nearest branch at an exact coordinate. Some ambiguous searches admit other reasonable answers.
- Both suites are development diagnostics. A rollout decision also needs a held-out sample, broader language and region coverage, production-sized imports and load measurements. Do not mix the two suites into a single claimed production accuracy figure.

## Pre-change results

Local runs on 23 December 2026 used the pinned Java JAR and the archived `target/livebench` release binary, before the next relevance changes. Each suite ran twice against the same processes with identical IDs, ranks and JSON agreement. Rebuilding the index can change ordering among ties.

| Suite | Engine | Top-1 | Top-5 | Positive MRR@5 | HTTP/shape errors |
|---|---|---:|---:|---:|---:|
| Main | Photon | 100/105 | 104/105 | 0.9697 | 1 |
| Main | Rust | 101/105 | 104/105 | 0.9747 | 0 |
| Challenges | Photon | 44/53 | 46/53 | 0.8459 | 0 |
| Challenges | Rust | 38/53 | 41/53 | 0.7453 | 0 |

Ordered IDs and parsed responses matched in 82 of 105 main cases and 31 of 53 challenges. Java returned HTTP 400 for the structured Czech house number `100/9`. Rust returned the intended building. A parity score alone would penalize that outcome. Several reverse differences were ties after the nearest hit.

Main differences included extra address-only matches, house-number suffixes, and partially matching structured names. On challenges, Java alone put the preferred result first in nine cases, including `17 A`, `nr. 17`, compact UK postal codes and joined or split street names. Rust alone did so in three. The two implementations both missed some incomplete structured addresses. Review false positives alongside newly recovered hits.

SHA-256 fingerprints of the baseline inputs and executable

- JSONL `847d6df9b02aacb18daa04d9ffc3f8a807942d717a3cdd7b9c6afbf4187ca71e`
- Photon JAR `a89707c0045e4807b2a1180e132e68e108d998709f48b6c94b98a6e281f571a5`
- Rust livebench `f325c29261f67960d065c6cc9d191745906b0c536fb57918de64dcaf72e64977`

## Candidate with places_v4

Rebuilt both fixture indexes after tokenization changes. The Java service and the label files were unchanged. The labels informed development, so these are regression results. A separate blind evaluation on representative European addresses is still needed.

| Suite | Count | Java first / top five | Rust first / top five | Java MRR@5 | Rust MRR@5 | Equal ordered IDs and JSON |
|---|---:|---:|---:|---:|---:|---:|
| Main | 105 | 100 / 104 | 104 / 105 | .9697 | .9949 | 80 |
| Challenges | 53 | 44 / 46 | 51 / 52 | .8459 | .9717 | 34 |

Across both suites, Rust met 155 of 158 first-result or empty-result judgments, up from 139, and Java met 144. Exact name preference helped disambiguate a square and its extension. Continuous location weighting prevented dense neighborhoods from losing the closest branch during shortlisting. These improvements sometimes reduce agreement with Java.

Three judgments still miss at rank one. Both engines choose London, Canada for a joined park name where the test expects London, UK. Both miss a spelled-out country in an address with no country names in the fixture. The abbreviated street and city retrieve the expected address second in Rust and third in Java. Do not remove these cases to make the gate pass.
