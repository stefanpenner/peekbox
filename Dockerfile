# Build a static musl binary. The final image has no shell.
# Pass a config file path at run time. Do not copy a secret into this image.

FROM rust:1.98.0-alpine AS build

RUN apk add --no-cache musl-dev

WORKDIR /src
COPY crates/peekbox-auth crates/peekbox-auth
COPY crates/peekbox-imap crates/peekbox-imap
COPY crates/peekbox-metrics crates/peekbox-metrics
COPY crates/peekbox-store crates/peekbox-store
COPY crates/peekbox crates/peekbox

WORKDIR /src/crates/peekbox
ENV RUSTFLAGS="-C target-feature=+crt-static"
RUN cargo build --locked --release

FROM scratch
COPY --from=build /src/crates/peekbox/target/release/peekbox /peekbox
EXPOSE 993
EXPOSE 9090
ENTRYPOINT ["/peekbox"]
