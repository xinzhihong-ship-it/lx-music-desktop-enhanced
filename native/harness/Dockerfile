# LX Music 原生版：Web 界面、Open API 与 MCP（NAS / 服务器）
#   docker compose up -d        然后打开 http://主机:19520
FROM rust:1.99-slim-bookworm AS builder
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev make perl pkg-config libasound2-dev && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p lx-harness

FROM debian:12-slim
# FFMPEG=1 also converts songs to other formats, and plays files a browser cannot read.
ARG FFMPEG=0
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates libasound2 $([ "$FFMPEG" = 1 ] && echo ffmpeg) \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 1000 --create-home lx && install -d -o lx -g lx /data
COPY --from=builder /src/target/release/lx-harness /usr/local/bin/lx-harness
COPY docker-entrypoint.sh /usr/local/bin/
RUN sed -i 's/\r$//' /usr/local/bin/docker-entrypoint.sh && chmod 755 /usr/local/bin/docker-entrypoint.sh
ENV LX_DOCKER=1 LX_NATIVE_DATA_DIR=/data LX_HARNESS_PLUGINS_DIR=/data/plugins
EXPOSE 19520
VOLUME ["/data"]
HEALTHCHECK --interval=60s --timeout=5s CMD ["bash", "-c", "exec 3<>/dev/tcp/127.0.0.1/19520 && printf 'GET /health HTTP/1.0\\r\\n\\r\\n' >&3 && grep -q 200 <&3"]
# Starts as root only to make /data writable, then runs as its owner (docker-entrypoint.sh).
ENTRYPOINT ["/usr/local/bin/docker-entrypoint.sh"]
