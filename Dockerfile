# Tetrad Linux container image, installed from the published GitHub Release asset.
# The published Linux binary is x86_64; on Apple Silicon build/run with --platform linux/amd64.
FROM --platform=linux/amd64 debian:bookworm-slim
ARG VERSION=0.2.6
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates curl \
 && rm -rf /var/lib/apt/lists/*
RUN curl -fsSL -o "/tmp/Tetrad-linux-x86_64-${VERSION}.tar.gz" \
      "https://github.com/bongiben/tetrad/releases/download/v${VERSION}/Tetrad-linux-x86_64-${VERSION}.tar.gz" \
 && curl -fsSL -o /tmp/SHA256SUMS \
      "https://github.com/bongiben/tetrad/releases/download/v${VERSION}/SHA256SUMS" \
 && (cd /tmp && grep " Tetrad-linux-x86_64-${VERSION}.tar.gz$" SHA256SUMS > tetrad.sha256 && sha256sum -c tetrad.sha256) \
 && tar -xzf "/tmp/Tetrad-linux-x86_64-${VERSION}.tar.gz" -C /usr/local/bin tetrad \
 && chmod 0755 /usr/local/bin/tetrad \
 && rm -f "/tmp/Tetrad-linux-x86_64-${VERSION}.tar.gz" /tmp/SHA256SUMS /tmp/tetrad.sha256 \
 && useradd --system --uid 10001 --home-dir /data --shell /usr/sbin/nologin tetrad \
 && mkdir -p /data \
 && chown -R tetrad:tetrad /data \
 && chmod 0700 /data
USER tetrad
VOLUME ["/data"]
EXPOSE 3000
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
  CMD curl -fsS http://127.0.0.1:3000/login >/dev/null || exit 1
ENTRYPOINT ["tetrad", "--db", "/data/tetrad.db", "--bind", "0.0.0.0:3000", "--no-open"]
