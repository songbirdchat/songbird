# Run a Songbird proxy

Where Songbird is blocked, anyone can run a proxy to help people connect, in the style of Signal's
and WhatsApp's proxy support. You need a small Linux server outside the blocking country, a domain
name pointing at it, and Docker.

## What the proxy can and cannot see

- It **cannot read messages, calls or anything else**: the app's connection to Songbird is
  end-to-end TLS *inside* the connection to your proxy. The proxy only forwards encrypted bytes.
- It sees the IP addresses of people connecting to it and when they connect, like any server.
  **It writes no logs and stores nothing**: there is no logging code in it, and the compose file
  below disables Docker's own logs too.
- It can only reach Songbird's servers. It refuses every other destination, so it cannot be abused
  as an open relay.
- To a network observer, your proxy looks like an ordinary HTTPS server on your domain.

## Set it up

1. Point a DNS name (for example `proxy.example.org`) at your server.
2. Get a TLS certificate for that name with any ACME client, for example:
   ```bash
   sudo certbot certonly --standalone -d proxy.example.org
   sudo install -d -m 0750 /etc/songbird-proxy
   sudo cp /etc/letsencrypt/live/proxy.example.org/fullchain.pem /etc/songbird-proxy/
   sudo install -m 0600 -o 65532 /etc/letsencrypt/live/proxy.example.org/privkey.pem /etc/songbird-proxy/
   ```
   The image runs as uid 65532; the key must be readable by it and not by anyone else.
3. Copy [`proxy.example.toml`](proxy.example.toml) to `/etc/songbird-proxy/proxy.toml`.
   The upstream list is published by the Songbird project; do not add other destinations.
4. Start it:
   ```bash
   export SONGBIRD_PROXY_VERSION=0.1.0
   docker compose -f compose.yaml up -d
   ```
5. Make your proxy link and share it:
   ```bash
   docker run --rm ghcr.io/songbirdchat/songbird-proxy:$SONGBIRD_PROXY_VERSION --print-link proxy.example.org
   # songbird://proxy#proxy.example.org
   ```
   People open the link, or enter the host name under Settings > Storage and data > Proxy.

Renew the certificate before it expires and restart the container afterwards
(`docker compose restart`). Only TCP 443 needs to be open.

## Verify the image

Release images are signed. Check before running:

```bash
cosign verify ghcr.io/songbirdchat/songbird-proxy:$SONGBIRD_PROXY_VERSION \
  --certificate-identity-regexp '^https://github.com/songbirdchat/songbird/\.github/workflows/release\.yml@refs/tags/v' \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com
```

## Operating notes

- Limits (connections, timeouts, maximum ClientHello size) are in `[limits]`; defaults suit a
  small VPS. Over the connection limit, new connections are closed at once.
- `SIGTERM` stops accepting and lets open connections finish for up to 30 seconds.
- The proxy has no metrics or admin port by design. Check it is up with
  `openssl s_client -connect proxy.example.org:443 -servername proxy.example.org </dev/null`.

## More than one replica

Each proxy node keeps its own connection limits and upstream rotation.
Place multiple proxy instances behind a TCP load balancer that passes the
outer TLS connection through unchanged. Drain a node before replacing it.
An established tunnel cannot move between nodes. Clients must reconnect.

If Songbird publishes multiple addresses for one service, repeat the existing
`[[upstream]]` block with that service's exact `sni` and each distinct approved
`address`. The relay accepts up to 64 entries in total. Single entries continue
to work. All replicas must serve the certificate for the original service name.

New connections rotate through matching addresses. A failed TCP connection
can try another address for that name within one shared `connect_timeout_secs`
budget. Once a connection succeeds the relay never resends its bytes to another
node. A node accepting connections but failing TLS or application checks must
be removed from the published pool. If all matches fail the tunnel closes.
The separate content relay still rejects any upstream list.

## Songbird's content relay (link previews)

The same binary in `content` mode is the relay the apps fetch link previews through (
[`docs/PROTOCOL.md`](../../docs/PROTOCOL.md) §1.4). Songbird runs it at `content.<domain>`. It
isn't meant for volunteers.

```toml
mode = "content"
listen = "0.0.0.0:443"
[tls]
cert = "/etc/songbird-proxy/fullchain.pem"
key = { file = "/etc/songbird-proxy/privkey.pem" }
# [content]
# max_tunnel_secs = 30          # 5..=120
# max_tunnel_bytes = 4194304    # 64 KiB..=64 MiB
```

- It takes one `CONNECT <host>:443` per connection, and only to a DNS name whose addresses are all
  public. It never reaches its own network, loopback, private, link-local or reserved ranges,
  or cloud metadata addresses. It has no `upstream` list.
- The app's TLS session runs end to end with the site: the relay sees the site's host name, and
  the site sees the relay's address, never the app's. Like the proxy, it logs nothing.
- Run it on its own host or network segment, with outbound 443 allowed and nothing internal
  reachable from it, as defence in depth behind its own address checks.

How it works, for reviewers: [`services/proxy`](../../services/proxy/src/lib.rs),
the link format in [`docs/PROTOCOL.md`](../../docs/PROTOCOL.md) §1.1, threats in
[`docs/THREAT_MODEL.md`](../../docs/THREAT_MODEL.md) §3.4.
