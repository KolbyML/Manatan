# syntax=docker/dockerfile:1

FROM --platform=$BUILDPLATFORM busybox:1.36 AS unpack
WORKDIR /out/app
ARG TARGETARCH

COPY manatan-linux-amd64.tar.gz /tmp/amd64.tar.gz
COPY manatan-linux-arm64.tar.gz /tmp/arm64.tar.gz
COPY manatan-screenai-v1-linux-x64.zip /tmp/screenai-linux-x64.zip

RUN set -eux; \
    if [ "$TARGETARCH" = "amd64" ]; then \
      tar -xzf /tmp/amd64.tar.gz -C /out/app; \
      mkdir -p /out/app/resources/screenai; \
      unzip -q /tmp/screenai-linux-x64.zip -d /out/app/resources/screenai; \
      test -s /out/app/resources/screenai/v1/manifest.json; \
      test -s /out/app/resources/screenai/v1/runtime/runtime-manifest.json; \
      test -s /out/app/resources/screenai/v1/runtime/libscreenai_runtime.so; \
      test -s /out/app/resources/screenai/v1/resources/libchromescreenai.so; \
    elif [ "$TARGETARCH" = "arm64" ]; then \
      tar -xzf /tmp/arm64.tar.gz -C /out/app; \
    else \
      echo "Unsupported architecture: $TARGETARCH" >&2; exit 1; \
    fi

FROM --platform=$BUILDPLATFORM alpine:3.23 AS archive-ca

FROM ubuntu:24.04

# Use HTTPS even during bootstrap, before Ubuntu's CA package is installed.
RUN --mount=from=archive-ca,source=/etc/ssl/certs/ca-certificates.crt,target=/run/archive-ca.crt \
    sed -i 's|^URIs: http://|URIs: https://|' /etc/apt/sources.list.d/ubuntu.sources \
 && printf 'Acquire::https::CAInfo "/run/archive-ca.crt";\nAcquire::Retries "3";\n' > /etc/apt/apt.conf.d/99manatan-bootstrap \
 && apt-get update --error-on=any \
 && apt-get install -y --no-install-recommends \
    ca-certificates \
    tini \
    lsof \
    libglib2.0-0 \
    libgtk-3-0 \
    libappindicator3-1 \
    librsvg2-common \
    libxdo3 \
    libnss3 \
    libnspr4 \
    libxss1 \
    libxext6 \
    libxrender1 \
    libxcomposite1 \
    libxdamage1 \
    libxkbcommon0 \
    libxtst6 \
    libdbus-1-3 \
    libpango-1.0-0 \
    libcairo2 \
    libasound2t64 \
    libatk-bridge2.0-0t64 \
    libcups2t64 \
    libdrm2 \
    libgbm1 \
    fuse \
 && rm -rf /var/lib/apt/lists/* /etc/apt/apt.conf.d/99manatan-bootstrap

# Create the user + home
RUN userdel -r ubuntu || true && \
    useradd -m -u 1000 -s /bin/bash manatan

WORKDIR /app
COPY --from=unpack --chown=1000:1000 /out/app/ /app/

RUN chmod +x /app/manatan

USER 1000:1000

EXPOSE 4567 4568 4570
ENV MANATAN_HEADLESS=true
ENV MANATAN_DISABLE_RUNTIME_WEBVIEW_HELPER=true
ENV LANG=C.UTF-8
ENV LC_ALL=C.UTF-8

ENTRYPOINT ["tini", "--", "/app/manatan"]
