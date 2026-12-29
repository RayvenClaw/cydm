# Copyright (C) 2026 RayvenClaw
# SPDX-License-Identifier: GPL-3.0-only
FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
# Dependencies in their own layer: they rarely change and take most of the time.
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release --locked && rm -r src
COPY src src
# The version of a release, see .github/workflows/container.yaml. Without it, the one in Cargo.toml.
ARG VERSION=
RUN touch src/main.rs && CYDM_HUB_VERSION="$VERSION" cargo build --release --locked && mkdir -p /empty/plugins

RUN mkdir /doc && cp "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" /doc/rust.html
COPY LICENSE THIRD-PARTY.txt /doc/

FROM scratch
LABEL org.opencontainers.image.source="https://github.com/RayvenClaw/cydm" org.opencontainers.image.licenses="GPL-3.0-only"
COPY --from=build /src/target/release/cydm-hub /cydm-hub
COPY --from=build /doc /usr/share/doc/cydm-hub
# To download the newest firmware from GitHub.
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/
# "repo" is the folder above this one, see compose.yaml.
COPY --from=repo LICENSE-EXCEPTION /usr/share/doc/cydm-hub/
COPY --from=repo --chmod=755 plugins/*.lua /plugins/
COPY --from=build --chown=10001:10001 /empty /data
USER 10001:10001
VOLUME /data
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s CMD ["/cydm-hub", "healthcheck"]
ENTRYPOINT ["/cydm-hub"]
