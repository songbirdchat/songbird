# Maps and place search

Check the failing route first. Songbird hosts both services and reads vector
tiles from a PMTiles archive.

| Symptom | Route | Check |
| --- | --- | --- |
| Background and attribution appear without streets | `GET /v1/maps/v1/<z>/<x>/<y>` | Archive availability and object storage access |
| Text search is unavailable | `GET /v1/places/search` | Photon readiness and index status |

Nearby features and point labels can still work from cached or available
tiles during a search outage.

## Tiles: build and load (once, then about yearly)

1. Build the archive with [Planetiler](https://github.com/onthegomap/planetiler) 0.11.2. Europe
   fits a 15 GB, 8-core machine with ~200 GB free (about half a day); the planet wants 64 GB of
   RAM and ~500 GB free:

   ```bash
   docker run --rm -v /opt/songbird/maps-build:/data ghcr.io/onthegomap/planetiler:0.11.2 \
     --area=europe --download --output=/data/europe.pmtiles --maxzoom=14 \
     --storage=mmap --nodemap-type=sparsearray -Xmx5g
   ```

   `--nodemap-type=sparsearray`: the default `array` node map writes a ~100 GB file for Europe.
   On the test server, `/opt/songbird/maps-build/build.sh` does this with an md5-checked
   Geofabrik download; it logs to `build.log` and ends with `BUILD-DONE`.
2. Load it into the api's media bucket (the stack's RustFS credentials):

   ```bash
   deploy/dev-vps/deploy.sh "$SSH_TARGET" "$DOMAIN" "$IP" maps /opt/songbird/maps-build/europe.pmtiles
   ```

   Elsewhere: `songbird-maps-import --pmtiles <file> --s3 <host:port> --bucket <api media
   bucket>` with `SONGBIRD_S3_ACCESS_KEY`/`SONGBIRD_S3_SECRET_KEY`. It checks the header (v3,
   vector tiles, z ≤ 14) and uploads `maps/v2/tiles.pmtiles` in 256 MiB parts. The api picks the
   new archive up within 10 minutes; no restart.
3. Verify regional coverage. An HTTP 200 on the world tile also passes on a
   country-only extract. For the Europe archive compare the deployed object's
   length and PMTiles bounds with the local file and check populated tiles in
   multiple countries. Keep the prior archive available for rollback. During a
   replacement, API processes can keep cached offsets for up to ten minutes.
   Drain and restart readers in turn or wait for the refresh before verifying.

   ```bash
   set -eu
   for tile in 4/7/5 4/8/5 12/2074/1409 12/2200/1343 14/9357/5920; do
     code=$(curl -fsS --compressed -o /dev/null -w '%{http_code}' "https://api.$DOMAIN/v1/maps/v1/$tile")
     test "$code" = 200 || { echo "Missing Europe tile $tile"; exit 1; }
   done
   ```

   On phones, test opening Attach → Location with GPS unavailable and after a
   delayed fix. The neutral overview must never enable sending a pin or biasing
   a typed search by itself. A manual selection must survive GPS recovery.
   A device may retain empty areas in memory until relaunch. On disk, empty
   results older than an hour are retried on access. Populated tiles retain
   their normal 30-day lifetime.

## Search: Photon

`deploy/dev-vps/deploy.sh photon` streams GraphHopper's Europe index (~32 GB compressed; the md5 is
checked while it streams) to `/opt/songbird/photon` and starts the `photon`
service (profile `places`, private network only, 6 GB memory limit). The api reaches it at
`[api.media.places] base_url` (`http://photon:2322`). To update, run the command again: it
unpacks beside the old index and swaps. Use a host with Python 3.12 or later and
space for both indexes plus 35 GB of free space. The importer supports concatenated
bzip2 streams. It checks the publisher's MD5 for transfer errors and rejects unexpected
paths, links and missing node data. Run only one update at a time.

The new container must answer a private Bucharest query. On startup or query failure
the installer attempts to restore the prior directory and restart it. After success
the previous directory stays at `/opt/songbird/photon.previous`. Verify search from
the app, then archive that directory before running another update. For a first
install there is no previous directory. Check `docker compose --profile places ps`
from `/opt/songbird/deploy` if a deployment was interrupted.

## Licence

The data is © OpenStreetMap contributors under the ODbL. The app shows the attribution on every
map and under search results. Keep it if the style changes.

## Privacy

Tile and search requests are unsigned and name no account. The server sees which areas an IP
address looks at and what it searches for, the search's bias point rounded to ~10 km (
threat-model rows proposed). Neither api nor Photon logs queries; keep access logs off for
`/v1/maps/` and `/v1/places/` (invariant 6).
