# Build a static musl binary. The final image has no shell.
# Pass a config file path at run time. Do not copy a secret into this image.

# rust:1.98.0-alpine
FROM rust@sha256:a10e64dd139b7387337c7fbe8aca31b959b57b2fd4c8ae20a02cf1d6ea424dce AS build

RUN apk add --no-cache musl-dev=1.2.6-r2 ca-certificates=20260611-r0

WORKDIR /src
COPY crates/peekbox-auth crates/peekbox-auth
COPY crates/peekbox-imap crates/peekbox-imap
COPY crates/peekbox-metrics crates/peekbox-metrics
COPY crates/peekbox-store crates/peekbox-store
COPY crates/peekbox crates/peekbox

WORKDIR /src/crates/peekbox
# This musl host links the binary statically. A crt-static flag blocks proc-macro crates.
RUN cargo build --locked --release

FROM scratch
COPY --from=build /src/crates/peekbox/target/release/peekbox /peekbox
COPY --from=build /etc/ssl/certs/ca-certificates.crt /etc/ssl/certs/ca-certificates.crt
ENV SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt
EXPOSE 993
EXPOSE 9090
ENTRYPOINT ["/peekbox"]
