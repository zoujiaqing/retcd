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
cargo build --locked --bin koris --bin korisctl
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

## Sessions and watches

One msgtrans connection carries requests, lease probes, and watch notifications. Use `session.grant` for one registration lease per connection. The server renews the lease after a successful probe. On disconnect, reconnect to the same running node with the same credentials and call `session.resume` within the grace period (3–120 seconds). Replace the single-use resume handle on success. If the node was lost, check the registration and register again. Explicit TTL leases remain available.

Use `watch.subscribe` from snapshot revision R + 1. Choose a zero window for ordered batches, or a window up to one second to receive a single refresh hint for a burst. After a hint, read the current snapshot. On compaction, overflow or connection loss, resynchronize before consuming more changes. Cancel subscriptions with `watch.cancel`.

## Inspect a node

```sh
target/debug/korisctl status
target/debug/korisctl members
target/debug/korisctl leases
```

Set `KORIS_TOKEN` for authenticated requests. The `login USER` command reads `KORIS_PASSWORD` and prints a sensitive token. Keep it out of logs. For remote access, supply `--addr IP:PORT` and `--pin` with the base64 SHA-256 digest of the server's public key (SPKI).

On a node with authentication enabled, add `--admin-addr 127.0.0.1:2382` to enable a separate read-only HTTP listener. Send a root bearer token to GET `/v1/status`, `/v1/members` or `/v1/leases`. Keep this listener on loopback. Health and metrics remain separate. Internal Raft peer communication still uses tonic and Protobuf. See the [roadmap](TODO.md).

## Non-goals

Koris does not implement the etcd gRPC client API. It is designed for small, strongly consistent metadata. Store chat history elsewhere and use a dedicated messaging system for high-volume presence fanout.

## Upgrading development builds

The server binary is now `koris`. The offline import tool is `koris-migrate`. When no directory is specified and only `default.retcd` exists, Koris reuses it. For an existing deployment, pass the original directory explicitly. Storage filenames, member identities, key prefixes, and v1 frames are unchanged.

## License and provenance

Koris is derived from [fastetcd](https://github.com/glennswest/fastetcd). See [LICENSE](LICENSE), [NOTICE](NOTICE), and the [OpenRaft patch notes](vendor/openraft/FASTETCD.md).

## Moving a registration between nodes

For a planned handoff or recovery after leader loss, opt into `session.portable.grant`. The Kotlin adapter exposes this as `registerPortableSession`. Use `resumeSession` on the new leader with the same namespace and authentication token. The handle authorizes handoff even if the old connection is still open. Keep it in memory and replace it after every successful transfer.

Koris uses a lease-bound key under `/koris/v1/sessions/{namespace}/` and a compare-and-swap transaction to select one winner. Restrict writes to trusted registration clients. Each portable renewal also reads the key. Ordinary sessions avoid this cost. Recreate watches after moving and reconcile application state if a reply is lost. A registration lease does not fence business writes.
