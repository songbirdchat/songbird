# Songbird Places

Experimental native geocoder in the Songbird monorepo. The CLI, HTTP service and index run without a JVM. This is a partial port of [Photon 1.3.0](https://github.com/komoot/photon/tree/4c28c7c132694d72673a2475ddab854bd32dac71). The Rust implementation adapts the document, address, request, search and output logic under [Apache 2.0](LICENSE.photon). The original Java engine remains the reference. Never mount its OpenSearch files here.

## Local use

Run from `crates/places` on a disposable directory. This nested workspace has its own lockfile. The fixture contains synthetic coordinates and names. No network service is needed to import.

```sh
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
mkdir -p target
python3 bench/fixture.py target/test.jsonl 100000
bin=target/release/songbird-places
"$bin" import -import-file target/test.jsonl -data-dir target/lab -languages en,de,fr -j 2 --memory-mib 128
"$bin" serve -data-dir target/lab -listen-ip 127.0.0.1 -listen-port 24325 -j 2 -metrics-enable
```

Try `curl 'http://127.0.0.1:24325/api?q=Bucur&lang=en'`. Other GET paths include `/structured`, `/reverse`, `/status` and optional `/metrics`. Keep them private. Only the existing Songbird API proxy may handle public typed queries. Never log queries, forward precise live positions or cache user searches. Administrative operations are offline. Use the existing proxy and leave the deployed Java dependency unchanged until the comparison gates pass.

## Import and updates

The current token schema is `places_v4`. Rebuild older directories from the source export before starting the new binary. The compact postcode postings are required for consistent queries. Keep previous generations available for rollback.

Both single-dash Photon spellings and double-dash long flags are accepted. Use `-import-file -` for standard input. Supply a trusted Nominatim 0.1.0 JSON Lines export. Full imports build a separate generation, verify the reader count, and publish through an atomic CURRENT file. Keep prior generations for rollback. Restart readers after an update. Use one writer per directory on local storage. For multiple nodes, distribute the same completed, immutable generation to every reader and verify it before shifting traffic.

`update -data-dir target/lab -import-file changes.jsonl` takes a dump header, complete Place replacement groups and optional `{"type":"songbird:Delete","content":31}` records. The extension takes the source place ID. Include referenced address rows in order. Failed parsing leaves the previous commit readable. The status timestamp is the full import date. Rebuild when changing import settings or index versions. No database trigger or continuous change feed is installed.

## Known gaps

- No PostgreSQL/PostGIS adapter, update-init, dump-nominatim-db, external OpenSearch, full synonym engine, arbitrary Lucene syntax or CORS administration yet. The importer accepts single-line records up to 16 MiB and 4,096 generated house numbers per place. Address cache size depends on the source, particularly when countries are unsorted.
- Search limits, prefix expansion, ranking, address fallback, error text and tie handling differ. There is a bounded candidate budget. Dropping or timing out the HTTP request signals the worker at cooperative checkpoints. A running dictionary lookup, storage read or serializer may still finish. The concurrency permit stays held until the worker exits.
- The service avoids a global query lock. Tantivy and the runtime have their own synchronization. There is no system-wide lock-free guarantee. Sonic handles the dump envelope and response bytes. The local index uses compact MessagePack records with versioned positional fields. Bump the schema on every conflicting format change.
- See [measurements](bench/RESULTS.md), [ranking comparisons](bench/RELEVANCE.md) and [upstream behavior](rust/research/semantics.md). No production-size or real-device performance claim.
