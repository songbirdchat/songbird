# The website

The website is static files, `apps/site/dist`. It needs no account, API or database, and it sends
nothing about a visitor's simulation anywhere.

## Build and check

```sh
cargo xtask sim site             # builds the engine for the browser, then dist/
cd apps/site && python3 tests/site.py      # Chromium
python3 tests/engines.py                   # Firefox and WebKitGTK, each when named
```

The build fails when a colour differs from `design/theme.json`, when a claim has lost its source
(`claims.json`) or when a published run isn't in order.

## On Coolify

[`deploy/site/Dockerfile`](../../deploy/site/Dockerfile) builds the site from the repository and serves
it on port 8080 with the headers of `_headers`. It keeps no access log. In Coolify, the resource is a
public Git repository with these settings:

| Setting | Value |
| --- | --- |
| Build pack | Dockerfile, at `/deploy/site/Dockerfile`, base directory `/` |
| Port | 8080 |
| Domain | `https://songbird.chat` |
| Advanced: container naming | One consistent name, so no rolling update |
| Advanced: build arguments | Managed manually in Dockerfile |
| Advanced: source commit availability | Available during build. The build stops without it: every page names its revision |

The domain has one A record, the server's address, DNS only. `/pack` and the two files under
`/.well-known/` still go to `api`: their route in `deploy/dev-vps/setup.sh` is the more exact one.

With two versions side by side, a page of one asks the other for its scripts and stays empty. So the
old container stops before the new one starts, and the site is away for a few seconds. A tab that was
open may have to be reloaded.

## Publish elsewhere

1. Serve `dist/` as it is, with the headers in `dist/_headers`. A host that doesn't read that file
   needs the same headers set by hand. `.wasm` must be `application/wasm`.
2. Leave these to the services they belong to. Links the apps already open depend on them:
   `/.well-known/*` and `/pack` go to `api`. `/i`, `/u`, `/g`, `/call`, `/proxy`, `/family`, `/join`
   and `/thanks` keep what they have now; their secrets are in the fragment, which no server sees.
3. Send `404.html` with status 404.
4. Open `/`, `/sim/` and `/reliability/`. Take Lia offline, send, bring her back. The console stays
   empty.

`/assets/*` has the content's hash in its name and may be kept for a year. Pages are
asked about each time (`no-cache`): one from before a deployment names scripts that are gone. Keep the assets of the previous version for a day, for tabs that are still open.

## Roll back

Publish the previous `dist/`. A link to a run names the version of the engine. A page with another
version says so and offers the written scenario.

## When something is wrong

| Symptom | Check |
| --- | --- |
| "The simulator didn't load" | The type and the size of the `.wasm`, and `wasm-unsafe-eval` in the policy |
| Pages without styles or a blocked worker | The `Content-Security-Policy` a proxy may have added to |
| An invitation opens the website | The routes in step 2 |
| "No published run" under Reliability | `node scripts/evidence.mjs` names the file it refused |
