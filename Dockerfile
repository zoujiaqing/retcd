FROM rust:1.100-slim-bookworm AS builder
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends protobuf-compiler pkg-config ca-certificates && rm -rf /var/lib/apt/lists/*
COPY . .
RUN cargo build --release --locked --bin retcd && mkdir /data

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=builder /src/target/release/retcd /usr/local/bin/retcd
COPY --from=builder --chown=65532:65532 /data /data
COPY NOTICE LICENSE /usr/share/doc/retcd/
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/retcd"]
CMD ["--data-dir=/data"]
