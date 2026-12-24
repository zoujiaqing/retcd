//! HTTP health belongs to the metrics port only.
use std::time::Duration;

mod spawned;

#[tokio::test]
async fn metrics_port_serves_http_health() {
    let dir = tempfile::tempdir().unwrap();
    // Ports it cannot lose, and its output kept for a failure (#63).
    let mut member = spawned::spawn_koris(&[std::ffi::OsStr::new("--data-dir"), dir.path().as_os_str()]).await;
    let base = format!("http://{}:{}", member.host, member.metrics_port);
    let client = reqwest::Client::new();

    // Poll for the listener to come up — under a loaded test runner
    // (many test binaries running in parallel) a fixed short sleep
    // flakes.
    // /health checks the member since #69: until it has a leader it
    // answers 503 `RAFT NO LEADER`, so wait for a healthy answer.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
    let health = loop {
        match client.get(format!("{base}/health")).send().await {
            Ok(resp) if resp.status().is_success() => break resp,
            other if tokio::time::Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(50)).await;
                let _ = other;
            }
            Ok(resp) => panic!("/health never healthy: {} {}\n{}", resp.status(), resp.text().await.unwrap_or_default(), member.log_tail()),
            Err(e) => panic!("GET /health did not come up in time: {e}\n{}", member.log_tail()),
        }
    };
    assert!(health.status().is_success(), "status: {}", health.status());
    let body = health.text().await.unwrap();
    // etcd's body, reason included (#69).
    assert_eq!(body, r#"{"health":"true","reason":""}"#);

    for path in ["/livez", "/readyz"] {
        let resp = client
            .get(format!("{base}{path}"))
            .send()
            .await
            .unwrap_or_else(|e| panic!("GET {path}: {e}"));
        assert!(resp.status().is_success(), "{path} status: {}", resp.status());
        assert_eq!(resp.text().await.unwrap(), "ok\n");
    }
    member.child.kill().await.unwrap();
}
