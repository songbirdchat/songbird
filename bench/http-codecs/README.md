# HTTP response codec benchmark

Run `python3 run.py` from this directory. It uses Cargo release builds, the
standalone lockfile and short-lived loopback listeners. No running Songbird
stack, credentials, external providers or production endpoints are involved.
As with the directory benchmark, candidates stay outside the service graph.

- `target/summary.csv` contains response bytes, allocations and latency.
- `target/rounds.csv` contains all per-round estimates. The first four rounds
  include Criterion. All twelve include HTTP. To regenerate just the tables,
  run `python3 run.py --summarize`.
- `target/codec-*/` holds Criterion samples. `target/http-*.csv` holds
  nearest-rank p50 and p99 for each loopback trial.

The program sends the same synthetic HTTP requests in each comparison.
Only the response format varies. The fixtures mirror the JSON fields in
`services/api/src/{requests,kt,devices,gifs}.rs`. Update the fixtures if the
handlers change. The benchmark assumes locally generated, valid payloads.
Its decoders are for measurement only.

Compare each encoding on the same host, with identical fixtures and concurrency.
