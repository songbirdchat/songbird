# Native index assessment

Baseline is [Photon 1.3.0 at 4c28c7c](https://github.com/komoot/photon/tree/4c28c7c132694d72673a2475ddab854bd32dac71). See [search semantics](semantics.md) for wire and ranking comparisons.

## Data boundary

[Server.java, lines 40–106][server] opens an OpenSearch node directory and records database version `1.0.0-4`. Its files are tied to the OpenSearch mapping, analyzers and Lucene codecs. [IndexMapping.java, lines 30–33][mapping] excludes collectors and categories from stored source. Reconstructing the index from API hits would lose information.

Use identical Nominatim inputs for both builds. [GraphHopper's Europe listing][europe] distinguishes the compressed OpenSearch archive from `photon-dump-europe-1.0-latest.jsonl.zst`. The latter is the source candidate. Record its hash, timestamp, languages, geometries and import options before running comparisons, since the latest URL changes. Verify address hierarchy, interpolations, alternate names, optional tags and deletion keys before using the full extract. [Photon usage][usage] describes separate JSON import and PostgreSQL update paths. A local writer commit alone cannot replicate Nominatim triggers, parent changes or the source watermark.

## Engine choice

* [OpenSearch match][match] provides guarded fuzzy matching. [Search type][search] affects the term statistics used for ranking. Photon adds function scores, oversampling, reranking and deduplication in [OpenSearchSearchHandler][handler]. Retaining that backend is the reference path when exact ranking matters.
* [Meilisearch ranking][meili] uses ordered rules and buckets. Its [geo filters and sorts][geo] suit nearby results. Its [LMDB storage][lmdb] and ranking rules would still require a rebuild and custom scoring to reproduce Photon. There is no measured latency advantage here.
* [Tantivy 0.27][tantivy] provides a native disk dictionary, compressed postings, fast fields and a stored document reader. The prototype [opens one committed snapshot](../../src/index.rs) per process. It caches the segment handles ahead of search, avoiding [inverted-index cache lookups][segment], and disables the [shared decompressed block LRU][store]. This can increase decompression cost. It does not establish lock freedom throughout Tantivy, the allocator, runtime or OS.

## Limits and verification

[Planning](../../src/index/plan.rs) intersects sorted posting unions, starting with the smallest estimate. Coarse-to-fine cell sizes are available for reverse search. [Geo coverage](../../src/index/geo.rs) chooses the finest bounded envelope and checks spherical distance before acceptance. [Ranking](../../src/index/rank.rs) keeps a bounded heap then decodes only candidates. Expansion caps can miss matches, work limits can reject broad searches, and the budget covers candidate bytes before deserialization. Measure concurrent peak RSS including decompression, deserialized objects, filesystem pages, merge threads and temporary overlap during replacement.

The native text weights, Unicode folding, prefix logic and structured fallback approximate Photon. General OpenSearch query syntax, synonyms, Java scores and tie order remain comparison risks. [Regression tests](../../src/index/tests.rs) include synthetic Cluj-Napoca cases checked against the pinned Java process, snapshot isolation and dateline coverage. They do not establish continental parity. Compare ordered IDs, response bodies, malformed requests, update replay and recovery on the same fixtures, then cold and warm p50/p95/p99, CPU per request, resident bytes, disk size and build throughput under fixed concurrency. Keep the existing backend until these checks pass. Distribute verified immutable builds to replicas and retain the prior generation for rollback. Keep queries and coordinates out of logs.

[server]: https://github.com/komoot/photon/blob/4c28c7c132694d72673a2475ddab854bd32dac71/src/main/java/de/komoot/photon/Server.java#L40-L106
[mapping]: https://github.com/komoot/photon/blob/4c28c7c132694d72673a2475ddab854bd32dac71/src/main/java/de/komoot/photon/opensearch/IndexMapping.java#L30-L33
[europe]: https://download1.graphhopper.com/public/europe/index.html
[usage]: https://github.com/komoot/photon/blob/4c28c7c132694d72673a2475ddab854bd32dac71/docs/usage.md
[match]: https://docs.opensearch.org/latest/query-dsl/full-text/match/
[search]: https://docs.opensearch.org/latest/api-reference/search-apis/search/
[handler]: https://github.com/komoot/photon/blob/4c28c7c132694d72673a2475ddab854bd32dac71/src/main/java/de/komoot/photon/opensearch/OpenSearchSearchHandler.java#L30-L106
[meili]: https://www.meilisearch.com/docs/capabilities/full_text_search/relevancy/ranking_rules
[geo]: https://www.meilisearch.com/docs/capabilities/geo_search/overview
[lmdb]: https://www.meilisearch.com/docs/resources/internals/storage
[tantivy]: https://docs.rs/tantivy/0.27.0/tantivy/
[segment]: https://docs.rs/tantivy/0.27.0/src/tantivy/index/segment_reader.rs.html#229
[store]: https://docs.rs/tantivy/0.27.0/src/tantivy/store/reader.rs.html#72-98

## Local allocation sample

Run `cargo run --release --locked --offline --example allocations` in this crate. The [example](../../examples/allocations.rs) uses a developer-only [stats_alloc](https://docs.rs/stats_alloc/0.1.10/stats_alloc/) system allocator. Each serial case warms 10 times, then measures 200 calls over 5,000 synthetic cafes. Counts are allocation requests and requested bytes including positive reallocation growth. These are cumulative, distinct from peak usage and RSS. The index path receives a parsed query. The stream path includes parsing, index search and GeoJSON serialization. Neither includes HTTP, file opening or import.

| Case | Original index calls / bytes | Revised index calls / bytes | Revised stream calls / bytes |
|---|---:|---:|---:|
| Autocomplete | 339 / 302237 | 294 / 120394 | 299 / 123178 |
| Exact | 43 / 36108 | 41 / 24018 | 46 / 24510 |
| Typo | 415 / 411629 | 311 / 122585 | 316 / 125371 |
| Reverse | 204 / 208334 | 204 / 87472 | 208 / 90254 |
| Miss | 50 / 109890 | 38 / 3561 | 43 / 3789 |

The original in-development configuration used Tantivy's default 16 KiB compressed blocks, a separate normalization buffer per candidate and Tantivy's generated fuzzy automaton. With 4 KiB blocks the same fixture grew from 419,290 to 498,116 bytes on disk. Testing 2 KiB yielded 588,530 bytes and more allocation calls. Adding group terms for replacement in schema `places_v2` increased the 4 KiB fixture to 514,985 bytes without changing measured query allocations. Rebuild previous indexes before using group deletes. The revised path reuses query-local scratch space, avoids heaps on single posting lists and traverses the FST using [bounded spelling states](../../src/index/spelling.rs). A differential test compares 54,610 candidate and edit-budget combinations against Tantivy, including transpositions and Unicode scalars.

Run `cargo test --release --locked --offline --lib index:: -- --include-ignored --nocapture` for correctness and a separate warm latency sample without the counting allocator. On the simpler 5,000-row timing fixture, replacing just the spelling automaton moved typo p50 from 56.4 to 55.5 µs and p95 from 61.5 to 65.6 µs in single local runs. The measured benefit was allocation volume. Large dictionaries, cold caches, concurrency and real place mixes need separate profiling.
