# syntax=docker/dockerfile:1.7
# The website: builds the simulator for the browser and the pages, then serves apps/site/dist.
#   docker build -f deploy/site/Dockerfile --build-arg SOURCE_COMMIT=$(git rev-parse HEAD) -t songbird-site .
# Base images are pinned by digest.

FROM rust:1.99.1-trixie@sha256:8a4e90c7946b74626488b1446f712c0fe0ed1a596cbd3d871684bc9c5433ae07 AS engine
WORKDIR /songbird
# The server builds next to running services: leave it some cores.
ENV CARGO_BUILD_JOBS=4
COPY Cargo.lock ./
# The version Cargo.lock has.
RUN cargo install --locked --root /tools wasm-bindgen-cli \
      --version "$(grep -A1 '^name = "wasm-bindgen"$' Cargo.lock | sed -n 's/^version = "\(.*\)"/\1/p')"
COPY . .
RUN rustup target add wasm32-unknown-unknown \
 && cargo build --locked --profile web --target wasm32-unknown-unknown -p songbird-sim-web \
 && /tools/bin/wasm-bindgen target/wasm32-unknown-unknown/web/songbird_sim_web.wasm \
      --target web --out-dir /wasm --out-name sim

FROM node:24-alpine@sha256:deb5d6677935319519001805859a80efb24b45a7e9e291f574809f3b938eba6f AS pages
WORKDIR /songbird
COPY . .
COPY --from=engine /wasm apps/site/src/wasm
# The revision the pages name. Coolify gives it once its settings say so (docs/RUNBOOKS/website.md).
ARG SOURCE_COMMIT
RUN test -n "$SOURCE_COMMIT" \
 && cd apps/site && npm ci && SONGBIRD_REVISION="$SOURCE_COMMIT" npm run build \
 && sh ../../deploy/site/headers.sh dist/_headers > /headers.conf && rm dist/_headers

FROM nginx:1.30.3-alpine@sha256:0d3b80406a13a767339fbe2f41406d6c7da727ab89cf8fae399e81f780f814d1
COPY deploy/site/nginx.conf /etc/nginx/nginx.conf
COPY --from=pages /headers.conf /etc/nginx/headers.conf
COPY --from=pages /songbird/apps/site/dist /site
USER nginx
RUN nginx -t
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s CMD wget -q -O /dev/null http://127.0.0.1:8080/
ENTRYPOINT ["nginx", "-g", "daemon off;"]
