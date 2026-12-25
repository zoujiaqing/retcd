use super::*;
use axum::{
    http::{HeaderMap, StatusCode},
    routing::get,
    Json,
};

impl Handler {
    pub(super) async fn inspect(
        &self,
        addr: SocketAddr,
        auth: crate::auth::AuthState,
    ) -> anyhow::Result<tokio::task::JoinHandle<()>> {
        anyhow::ensure!(
            addr.ip().is_loopback() && auth.is_enabled(),
            "admin requires loopback and enabled authentication"
        );
        let mut app = Router::new();
        for (path, op) in [
            ("/v1/status", "maintenance.status"),
            ("/v1/members", "cluster.member.list"),
            ("/v1/leases", "lease.leases"),
        ] {
            let handler = self.clone();
            let auth = auth.clone();
            app = app.route(
                path,
                get(move |headers: HeaderMap| {
                    let handler = handler.clone();
                    let auth = auth.clone();
                    async move {
                        let token = headers
                            .get("authorization")
                            .and_then(|h| h.to_str().ok())
                            .and_then(|s| s.strip_prefix("Bearer "))
                            .ok_or(StatusCode::UNAUTHORIZED)?;
                        if !auth.is_enabled()
                            || auth.user_for_token(token).as_deref() != Some("root")
                        {
                            return Err(StatusCode::FORBIDDEN);
                        }
                        let request = handler.call(op, json!({}), Some(token.to_owned()));
                        let reply = tokio::time::timeout(Duration::from_secs(3), request)
                            .await
                            .map_err(|_| StatusCode::GATEWAY_TIMEOUT)?;
                        if reply.get("error").is_some() {
                            return Err(StatusCode::BAD_GATEWAY);
                        }
                        Ok(([("cache-control", "no-store")], Json(reply)))
                    }
                }),
            );
        }
        let listener = tokio::net::TcpListener::bind(addr).await?;
        Ok(tokio::spawn(async move {
            if let Err(e) = axum::serve(listener, app).await {
                tracing::error!(%e,"admin listener stopped")
            }
        }))
    }
}
