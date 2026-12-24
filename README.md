# Koris

**Session-native coordination and configuration engine.**

Koris is a distributed key-value store, service registry, and configuration engine built in Rust on top of `openraft` and `msgtrans`. Inspired by the etcd v3 data model, it pairs revisioned MVCC state with persistent, full-duplex connections. Applications speak `msgtrans` over TCP or TLS. They need no gRPC client or Protobuf toolchain.

## Why Koris

- **Publish configuration atomically.** Compare the current release, write an immutable set of files, and switch the active release in one transaction. Concurrent publishers can detect conflicts without overwriting each other.
- **Discover live services.** Attach each registration to a lease. Renew it while the instance is serving, revoke it during shutdown, or let the cluster expire it after a crash. A brief disconnect alone does not remove an instance.
- **Resume from a known revision.** Read a snapshot at revision R and watch from R + 1. Each request returns a complete change batch. If history has been compacted, refresh the snapshot before resuming.
- **Keep coordination data small.** Use Koris for service topology, routing tables, and configuration. Raft replication, snapshots, and MVCC compaction support recovery and bound the history clients need to retain.

## Quick start

Build with stable Rust and `protoc`. Start a local node in an empty working directory.

```sh
cargo build --locked --bin koris
target/debug/koris --data-dir ./default.koris --client-addr 127.0.0.1:2379
```

In another terminal, check readiness.

```sh
curl -fsS http://127.0.0.1:2381/readyz
```

The default loopback ports are 2379 for clients, 2380 for peers, and 2381 for health and metrics. Send SIGTERM for a clean shutdown. Restart with the same data directory and `--initial-cluster-state existing`.

For remote clients, provision users and permissions locally, enable authentication, then configure `--cert-file` and `--key-file`. Clients must trust the certificate chain and verify the server name or IP. Configure peer TLS separately. Keep the monitoring port private.

## Ecosystem

Koris is designed for Rust services such as PrivChat gateways and for Kotlin/Native applications. Neton connects through its optional `neton-koris` module using `msgtrans-kotlin`. The adapter exposes service addresses and validated configuration updates through Neton's existing interfaces.

The server owns the [wire contract](SPEC.md). Native integration tests exercise certificate rejection, authenticated access, restart recovery, and leader loss in a three-node cluster. Run the Rust suite with `cargo test --locked --workspace --no-fail-fast`.

## Development status

Today, leases require explicit renewal. Watch requests wait for a batch on a separate connection so a waiting reader cannot block renewals. The HTTP listener exposes health and metrics. Internal Raft peer communication still uses tonic and Protobuf.

Planned work includes opt-in session-bound leases with reconnect grace periods, coalesced notifications for clients that only need the latest state, multiplexed watches and keepalives, a `korisctl` CLI, and an authenticated HTTP/JSON administration API. See the [roadmap](TODO.md).

## Non-goals

Koris does not implement the etcd gRPC client API. It is designed for small, strongly consistent metadata. Store chat history elsewhere and use a dedicated messaging system for high-volume presence fanout.

## Upgrading development builds

The server binary is now `koris`. The offline import tool is `koris-migrate`. When no directory is specified and only `default.retcd` exists, Koris reuses it. For an existing deployment, pass the original directory explicitly. Storage filenames, member identities, key prefixes, and v1 frames are unchanged.

## License and provenance

Koris is derived from [fastetcd](https://github.com/glennswest/fastetcd). See [LICENSE](LICENSE), [NOTICE](NOTICE), and the [OpenRaft patch notes](vendor/openraft/FASTETCD.md).
