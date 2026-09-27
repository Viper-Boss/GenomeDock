# SPDX-License-Identifier: AGPL-3.0-only
# GenomeDock server image (linux/amd64 and linux/arm64).
# Build from the repository root:
#   docker build -f packaging/docker/Dockerfile -t genomedock .

FROM node:22-alpine AS web
WORKDIR /src/apps/web
RUN corepack enable
COPY apps/web/package.json apps/web/pnpm-lock.yaml ./
RUN pnpm install --frozen-lockfile
COPY apps/web/ ./
RUN pnpm build

FROM rust:1-alpine AS server
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY . .
COPY --from=web /src/apps/web/dist apps/web/dist
RUN cargo build --release --locked -p genomedock-server

FROM alpine:3.22 AS engines
RUN apk add --no-cache bash curl unzip build-base perl zlib-dev zlib-static bzip2-dev bzip2-static \
      xz-dev xz-static libdeflate-dev libdeflate-static
COPY packaging/engines /engines-src
RUN bash /engines-src/build-samtools.sh /engines /tmp/w \
 && bash /engines-src/fetch-aria2.sh "linux-$(uname -m)" /engines

FROM alpine:3.22
RUN apk add --no-cache ca-certificates tini \
 && adduser -D -u 10001 genomedock \
 && mkdir -p /data /genomes \
 && chown genomedock:genomedock /data
COPY --from=server /src/target/release/genomedock-server /usr/local/bin/genomedock-server
COPY --from=engines /engines /opt/genomedock/engines
COPY LICENSE THIRD_PARTY_NOTICES.md /opt/genomedock/
USER genomedock
ENV GENOMEDOCK_DATA_DIR=/data \
    GENOMEDOCK_ROOTS=/genomes \
    GENOMEDOCK_ENGINE_DIR=/opt/genomedock/engines \
    GENOMEDOCK_PORT=17878 \
    GENOMEDOCK_PLATFORM=Docker
EXPOSE 17878 6881-6889/tcp 6881-6889/udp
VOLUME ["/data"]
HEALTHCHECK --interval=30s --timeout=5s CMD wget -qO- http://127.0.0.1:17878/health >/dev/null || exit 1
ENTRYPOINT ["/sbin/tini", "--", "genomedock-server", "serve"]
