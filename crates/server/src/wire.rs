//! koris v1. The router is an in-process dispatcher. Only a separate, opt-in inspection listener exposes HTTP.
use axum::{body::Body, http::Request, Router};
use http_body_util::BodyExt;
use msgtrans::{
    Packet, Responder, SessionHandler, SessionId, SessionSender, TcpServerConfig, TransportServer,
    TransportServerBuilder,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{net::SocketAddr, sync::Arc, time::Duration};
use tower::ServiceExt;

const LIMIT: usize = 1024 * 1024;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Command {
    op: String,
    body: Value,
    token: Option<String>,
}
mod inspection;
mod push;
mod sessions;

#[derive(Clone)]
struct Handler(
    std::sync::Weak<Router>,
    Option<crate::auth::AuthState>,
    Arc<sessions::Hub>,
);

fn error(code: i32, message: &str) -> Value {
    json!({"error":{"code":code,"message":message}})
}

impl Handler {
    async fn dispatch(&self, sid: SessionId, packet: Packet) -> Value {
        if packet.biz_type() != 1 {
            return error(12, "unsupported version");
        }
        if packet.payload().len() > LIMIT {
            return error(8, "request too large");
        }
        let Ok(Command { op, body, token }) = serde_json::from_slice(packet.payload()) else {
            return error(3, "invalid request");
        };
        if !body.is_object() {
            return error(3, "invalid body");
        }
        if let Some(auth) = &self.1 {
            if !auth.is_enabled() || op == "auth.disable" {
                return error(7, "remote access requires authentication");
            }
        }
        match op.as_str() {
            "session.grant"
            | "session.resume"
            | "session.portable.grant"
            | "session.portable.resume" => self.attach(sid, &op, body, token).await,
            "lease.revoke" => self.revoke_bound(sid, body, token).await,
            "watch.subscribe" => self.subscribe(sid, body, token).await,
            "watch.cancel" => self.cancel_watch(sid, &body),
            _ => self.call(&op, body, token).await,
        }
    }

    async fn route(
        &self,
        op: &str,
        body: Value,
        token: Option<String>,
    ) -> Result<axum::response::Response, Value> {
        let mut req = Request::post(format!("/v3/{}", op.replace('.', "/")));
        if let Some(token) = token {
            req = req.header("authorization", token)
        }
        let req = req
            .body(Body::from(body.to_string()))
            .map_err(|_| error(3, "invalid metadata"))?;
        let router = self.0.upgrade().ok_or_else(|| error(14, "draining"))?;
        Ok(router.as_ref().clone().oneshot(req).await.unwrap())
    }

    async fn call(&self, op: &str, body: Value, token: Option<String>) -> Value {
        if self.1.as_ref().is_some_and(|auth| !auth.is_enabled()) {
            return error(7, "authentication required");
        }
        let stream = matches!(op, "watch" | "lease.keepalive");
        match op {
            "kv.range"
            | "kv.put"
            | "kv.deleterange"
            | "kv.txn"
            | "kv.compaction"
            | "lease.grant"
            | "lease.revoke"
            | "lease.timetolive"
            | "lease.leases"
            | "cluster.member.add"
            | "cluster.member.remove"
            | "cluster.member.update"
            | "cluster.member.list"
            | "cluster.member.promote"
            | "maintenance.alarm"
            | "maintenance.status"
            | "maintenance.defragment"
            | "maintenance.hash"
            | "maintenance.hashkv"
            | "maintenance.transfer-leadership"
            | "maintenance.downgrade"
            | "auth.enable"
            | "auth.disable"
            | "auth.status"
            | "auth.authenticate"
            | "auth.user.add"
            | "auth.user.get"
            | "auth.user.list"
            | "auth.user.delete"
            | "auth.user.changepw"
            | "auth.user.grant"
            | "auth.user.revoke"
            | "auth.role.add"
            | "auth.role.get"
            | "auth.role.list"
            | "auth.role.delete"
            | "auth.role.grant"
            | "auth.role.revoke"
            | "watch"
            | "lease.keepalive" => {}
            _ => return error(12, "unsupported operation"),
        }
        if op == "watch"
            && (body.as_object().unwrap().len() != 1
                || !body["create_request"].is_object()
                || body["create_request"]["fragment"] == true
                || body["create_request"]["progress_notify"] == true)
        {
            return error(3, "expected create_request");
        }
        let response = match self.route(op, body, token).await {
            Ok(r) => r,
            Err(e) => return e,
        };
        let success = response.status().is_success();
        let mut body = response.into_body();
        let mut bytes = Vec::new();
        while let Some(frame) = body.frame().await {
            let Ok(frame) = frame else {
                return error(13, "response failed");
            };
            let Ok(data) = frame.into_data() else {
                continue;
            };
            if bytes.len() + data.len() > LIMIT {
                return error(8, "response too large");
            }
            bytes.extend_from_slice(&data);
            if stream && success {
                while let Some(end) = bytes.iter().position(|b| *b == b'\n') {
                    let Ok(line) = serde_json::from_slice::<Value>(&bytes[..end]) else {
                        return error(13, "invalid stream");
                    };
                    bytes.drain(..=end);
                    if line["result"]["created"] != true || line["result"]["canceled"] == true {
                        return line;
                    }
                }
            }
        }
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(v) if success => json!({"result":v}),
            Ok(v) => json!({"error":v}),
            Err(_) => error(13, "incomplete response"),
        }
    }
}
#[async_trait::async_trait]
impl SessionHandler for Handler {
    async fn on_message(&self, _: SessionId, _: Packet, _: SessionSender) {}
    async fn on_disconnected(&self, sid: SessionId, _: msgtrans::CloseReason) {
        self.detach(sid).await;
    }
    async fn on_request(&self, sid: SessionId, packet: Packet, r: Responder) {
        let result = tokio::time::timeout(Duration::from_secs(4), self.dispatch(sid, packet))
            .await
            .unwrap_or_else(|_| error(4, "deadline exceeded"));
        let bytes = result.to_string().into_bytes();
        let bytes = if bytes.len() > LIMIT {
            error(8, "response too large").to_string().into_bytes()
        } else {
            bytes
        };
        let _ = r.respond(bytes).await;
    }
}
pub async fn server(
    addr: SocketAddr,
    gw: crate::gateway::Gateway,
    tls: Option<(String, String)>,
    auth: crate::auth::AuthState,
    admin: Option<SocketAddr>,
) -> anyhow::Result<(
    Arc<TransportServer>,
    Arc<Router>,
    Option<tokio::task::JoinHandle<()>>,
)> {
    // Only the owner keeps the dispatcher alive. Transport tasks must never
    // pin the database beyond shutdown.
    let router = Arc::new(crate::gateway::router(gw));
    let remote = !addr.ip().is_loopback();
    anyhow::ensure!(!remote || tls.is_some(), "remote TLS required");
    let mut config = TcpServerConfig::new(&addr.to_string())?;
    if let Some((cert, key)) = tls {
        config = config.cert_pem(cert).key_pem(key);
    }
    let handler = Handler(
        Arc::downgrade(&router),
        remote.then_some(auth.clone()),
        Arc::default(),
    );
    let server = TransportServerBuilder::new()
        .limits(msgtrans::ServerLimits::new().buffer_bytes(2 * LIMIT))
        .max_connections(128)
        .protocol(config)
        .build(Arc::new(handler.clone()))
        .await?;
    let server = Arc::new(server);
    handler.2.server.set(Arc::downgrade(&server)).unwrap();
    let task = match admin {
        Some(addr) => Some(handler.inspect(addr, auth).await?),
        None => None,
    };
    Ok((server, router, task))
}
