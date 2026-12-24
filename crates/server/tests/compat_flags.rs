//! etcd's `--max-request-bytes` and `--log-level` work (fastetcd#54), on
//! the real binary, since both are wired in `main`.

use std::time::Duration;

use koris_proto::etcdserverpb as pb;
mod native_client;
use native_client::KvClient;

async fn port() -> u16 {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    l.local_addr().unwrap().port()
}

/// Start the binary with `extra` flags and `env`; its log (stdout, where
/// tracing's fmt writes) goes to a file.
async fn start(
    dir: &std::path::Path,
    extra: &[&str],
    env: &[(&str, &str)],
) -> (tokio::process::Child, String, std::path::PathBuf) {
    let (cp, pp) = (port().await, port().await);
    let log = dir.join("fastetcd.log");
    let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_koris"));
    cmd.arg("--data-dir")
        .arg(dir.join("data"))
        .args(["--client-addr", &format!("127.0.0.1:{cp}")])
        .args(["--listen-peer-urls", &format!("http://127.0.0.1:{pp}")])
        .args(["--listen-metrics-url", ""])
        .args(extra)
        .env_remove("RUST_LOG")
        .stdout(std::fs::File::create(&log).unwrap())
        .stderr(std::process::Stdio::null());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let child = cmd.spawn().unwrap();
    let ep = format!("http://127.0.0.1:{cp}");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    loop {
        if let Ok(mut kv) = KvClient::connect(ep.clone()).await {
            if kv.range(pb::RangeRequest { key: b"x".to_vec(), ..Default::default() }).await.is_ok() {
                break;
            }
        }
        assert!(tokio::time::Instant::now() < deadline, "fastetcd did not come up");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    (child, ep, log)
}

fn put(n: usize) -> pb::PutRequest {
    pb::PutRequest { key: b"big".to_vec(), value: vec![b'x'; n], ..Default::default() }
}

#[tokio::test]
async fn max_request_bytes_refuses_a_larger_write_as_etcd_does() {
    let dir = tempfile::tempdir().unwrap();
    let (mut child, ep, _) = start(dir.path(), &["--max-request-bytes", "2048"], &[]).await;
    let mut kv = KvClient::connect(ep).await.unwrap();
    kv.put(put(1024)).await.expect("a write under the limit");
    let err = kv.put(put(4096)).await.expect_err("a write over the limit");
    assert_eq!(
        (err.code(), err.message()),
        (tonic::Code::InvalidArgument, "etcdserver: request is too large"),
        "{err:?}"
    );
    // A message past the limit + 512 KiB is refused by gRPC itself.
    let err = kv.put(put(1 << 20)).await.expect_err("a message over the receive limit");
    assert_eq!(err.code(), tonic::Code::ResourceExhausted, "{err:?}");
    child.kill().await.ok();
}

#[tokio::test]
async fn without_max_request_bytes_a_large_write_still_works() {
    let dir = tempfile::tempdir().unwrap();
    let (mut child, ep, _) = start(dir.path(), &[], &[]).await;
    let mut kv = KvClient::connect(ep).await.unwrap();
    kv.put(put(512 << 10)).await.expect("512 KiB under the JSON wire cap");
    child.kill().await.ok();
}

#[tokio::test]
async fn log_level_sets_the_level_and_rust_log_wins() {
    let dir = tempfile::tempdir().unwrap();
    let (mut child, _, log) = start(dir.path(), &["--log-level", "debug"], &[]).await;
    child.kill().await.ok();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("DEBUG"), "--log-level debug logs debug lines:\n{}", &text[..text.len().min(2000)]);

    let dir = tempfile::tempdir().unwrap();
    let (mut child, _, log) = start(dir.path(), &["--log-level", "debug"], &[("RUST_LOG", "warn")]).await;
    child.kill().await.ok();
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(!text.contains(" INFO ") && !text.contains("DEBUG"), "RUST_LOG=warn wins:\n{text}");

    let out = std::process::Command::new(env!("CARGO_BIN_EXE_koris"))
        .args(["--log-level", "loud"])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown log level"));
}

#[test]
fn implicit_directory_respects_pre_rename_store_and_explicit_path_wins() {
    let temp = tempfile::tempdir().unwrap();
    let legacy = temp.path().join("default.retcd");
    std::fs::create_dir(&legacy).unwrap();
    for (args, uses_legacy) in [
        (vec![], true),
        (vec!["--data-dir", "default.koris"], false),
        (vec!["--data-dir=custom"], false),
    ] {
        // Offline backup fails on an empty store without ever binding a socket.
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_koris"))
            .current_dir(temp.path())
            .args(args)
            .args(["backup", "--out", "unused"])
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success());
        assert_eq!(err.contains("using existing default.retcd"), uses_legacy, "{err}");
    }
}
