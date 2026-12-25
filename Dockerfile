FROM rust:1.100-slim-bookworm AS builder
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends protobuf-compiler pkg-config ca-certificates && rm -rf /var/lib/apt/lists/*
COPY . .
RUN cargo build --release --locked --bin koris --bin korisctl && mkdir /data

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=builder /src/target/release/koris /usr/local/bin/koris
COPY --from=builder --chown=65532:65532 /data /data
COPY --from=builder /src/target/release/korisctl /usr/local/bin/korisctl
COPY NOTICE LICENSE /usr/share/doc/koris/
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/koris"]
CMD ["--data-dir=/data"]
