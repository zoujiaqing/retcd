use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use msgtrans::RequestOptions;
use rand::RngCore;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock, Weak},
    time::Instant,
};
use tokio::task::AbortHandle;

#[derive(Default)]
pub(super) struct Hub {
    pub server: OnceLock<Weak<TransportServer>>,
    pub watches: Mutex<HashMap<(SessionId, u64), AbortHandle>>,
    active: Mutex<HashMap<SessionId, (Lease, AbortHandle)>>,
    offline: Mutex<HashMap<String, (Lease, Instant)>>,
}
#[derive(Clone)]
struct Lease {
    id: String,
    proof: String,
    token: Option<String>,
    grace: u64,
    marker: Option<String>,
}

impl Lease {
    fn digest(&self) -> String {
        let bytes = serde_json::to_vec(&(
            "koris.portable.v1",
            &self.marker,
            &self.id,
            self.grace,
            &self.token,
            &self.proof,
        ))
        .unwrap();
        STANDARD.encode(Sha256::digest(bytes))
    }
    fn rotate(&mut self) {
        let mut secret = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut secret);
        self.proof = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(secret);
    }
}

impl Handler {
    async fn portable(
        &self,
        granting: bool,
        body: &Value,
        token: Option<String>,
    ) -> Result<Lease, Value> {
        let ns = body["namespace"].as_str().unwrap_or_default();
        if ns.is_empty()
            || ns.len() > 128
            || !ns
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
            || ns.starts_with('.')
        {
            return Err(error(3, "invalid namespace"));
        }
        let grace = body["grace_seconds"]
            .as_u64()
            .filter(|t| (3..=120).contains(t))
            .ok_or_else(|| error(3, "invalid grace"))?;
        let (id, proof) = if granting {
            let r = self
                .call(
                    "lease.grant",
                    json!({"TTL":grace.to_string()}),
                    token.clone(),
                )
                .await;
            (
                r["result"]["ID"]
                    .as_str()
                    .ok_or_else(|| r.clone())?
                    .to_owned(),
                String::new(),
            )
        } else {
            let id = body["ID"]
                .as_str()
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|v| *v != 0)
                .ok_or_else(|| error(3, "invalid ID"))?;
            let proof = body["resume"]
                .as_str()
                .filter(|v| v.len() == 43)
                .ok_or_else(|| error(9, "invalid proof"))?;
            (id.to_string(), proof.to_owned())
        };
        let key = STANDARD.encode(format!("/koris/v1/sessions/{ns}/{id}"));
        let mut lease = Lease {
            id,
            proof,
            token,
            grace,
            marker: Some(key.clone()),
        };
        let compare = if granting {
            json!([{"key":key,"target":"VERSION","result":"EQUAL","version":"0"}])
        } else {
            let ttl = self
                .call(
                    "lease.timetolive",
                    json!({"ID":lease.id}),
                    lease.token.clone(),
                )
                .await;
            if !ttl["result"]["TTL"]
                .as_str()
                .and_then(|v| v.parse::<i64>().ok())
                .is_some_and(|v| v > 0)
            {
                return Err(error(9, "lease unavailable"));
            }
            json!([{"key":key,"target":"VALUE","result":"EQUAL","value":lease.digest()},
                   {"key":key,"target":"LEASE","result":"EQUAL","lease":lease.id}])
        };
        lease.rotate();
        let r=self.call("kv.txn", json!({"compare":compare,"success":[{"request_put":{"key":key,"value":lease.digest(),"lease":lease.id}}]}),lease.token.clone()).await;
        if r.get("error").is_some() {
            return Err(r);
        }
        if r["result"]["succeeded"] != true || (!granting && !self.refresh(&lease).await) {
            return Err(error(9, "portable session unavailable"));
        }
        Ok(lease)
    }

    pub(super) fn transport(&self) -> Option<Arc<TransportServer>> {
        self.2.server.get()?.upgrade()
    }
    async fn refresh(&self, lease: &Lease) -> bool {
        if let Some(key) = &lease.marker {
            let result = self
                .call("kv.range", json!({"key":key}), lease.token.clone())
                .await;
            let kv = &result["result"]["kvs"][0];
            if kv["lease"] != lease.id || kv["value"] != lease.digest() {
                return false;
            }
        }
        let renewal = self.call(
            "lease.keepalive",
            json!({"ID":lease.id}),
            lease.token.clone(),
        );
        let Ok(reply) = tokio::time::timeout(Duration::from_secs(2), renewal).await else {
            return false;
        };
        reply["result"]["TTL"]
            .as_str()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or_default()
            > 0
    }
    pub(super) async fn attach(
        &self,
        sid: SessionId,
        op: &str,
        body: Value,
        token: Option<String>,
    ) -> Value {
        // msgtrans serializes request callbacks for a given session.
        if self.2.active.lock().unwrap().contains_key(&sid) {
            return error(6, "session already bound");
        }
        let mut lease = if op.starts_with("session.portable.") {
            match self.portable(op.ends_with(".grant"), &body, token).await {
                Ok(lease) => lease,
                Err(e) => return e,
            }
        } else if op == "session.grant" {
            let grace = body["grace_seconds"].as_u64().unwrap_or(0);
            if !(3..=120).contains(&grace) {
                return error(3, "grace_seconds must be 3..120");
            }
            let reply = self
                .call(
                    "lease.grant",
                    json!({"TTL":grace.to_string()}),
                    token.clone(),
                )
                .await;
            let Some(id) = reply["result"]["ID"].as_str() else {
                return reply;
            };
            Lease {
                id: id.to_owned(),
                proof: String::new(),
                marker: None,
                token,
                grace,
            }
        } else {
            let Some(id) = body["ID"].as_str() else {
                return error(3, "missing lease ID");
            };
            // Claim before awaiting. A stale generation must never revoke its successor.
            let claimed = {
                let mut offline = self.2.offline.lock().unwrap();
                if !offline.get(id).is_some_and(|(l, until)| {
                    *until > Instant::now()
                        && l.token == token
                        && body["resume"].as_str() == Some(&l.proof)
                }) {
                    return error(9, "session not resumable");
                }
                offline.remove(id).unwrap().0
            };
            if !self.refresh(&claimed).await {
                return error(9, "lease expired");
            }
            claimed
        };
        if lease.marker.is_none() {
            lease.rotate();
        }
        let reply =
            json!({"result":{"ID":lease.id,"TTL":lease.grace.to_string(),"resume":lease.proof}});
        let handler = self.clone();
        let live = lease.clone();
        let task = tokio::spawn(async move {
            let period = Duration::from_secs(live.grace) / 3;
            loop {
                tokio::time::sleep(period).await;
                let Some(server) = handler.transport() else {
                    break;
                };
                let options = RequestOptions::default().biz_type(3).timeout(period);
                let check = server.request_with_options(sid, b"ping".as_slice().into(), options);
                if !matches!(tokio::time::timeout(period,check).await,Ok(Ok(v)) if v.as_ref()==b"pong")
                    || !handler.refresh(&live).await
                {
                    let _ = server.close_session(sid).await;
                    break;
                }
            }
        });
        self.2
            .active
            .lock()
            .unwrap()
            .insert(sid, (lease, task.abort_handle()));
        reply
    }

    pub(super) async fn revoke_bound(
        &self,
        sid: SessionId,
        body: Value,
        token: Option<String>,
    ) -> Value {
        let id = body["ID"]
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| body["ID"].to_string());
        let reply = self.call("lease.revoke", body, token).await;
        if reply.get("result").is_some() {
            let mut active = self.2.active.lock().unwrap();
            if active.get(&sid).is_some_and(|(l, _)| l.id == id) {
                if let Some((_, job)) = active.remove(&sid) {
                    job.abort()
                }
            }
            self.2.offline.lock().unwrap().remove(&id);
        }
        reply
    }

    pub(super) async fn detach(&self, sid: SessionId) {
        self.2.watches.lock().unwrap().retain(|(s, _), h| {
            if *s == sid {
                h.abort();
                false
            } else {
                true
            }
        });
        let binding = self.2.active.lock().unwrap().remove(&sid);
        if let Some((lease, job)) = binding {
            job.abort();
            let until = Instant::now() + Duration::from_secs(lease.grace);
            // Renew once, never schedule a delayed revoke. Expiry belongs to Raft.
            if self.refresh(&lease).await && lease.marker.is_none() {
                let mut offline = self.2.offline.lock().unwrap();
                offline.retain(|_, (_, end)| *end > Instant::now());
                if offline.len() < 1024 {
                    let id = lease.id.clone();
                    offline.insert(id.clone(), (lease, until));
                    let state = Arc::downgrade(&self.2);
                    tokio::spawn(async move {
                        tokio::time::sleep_until(until.into()).await;
                        if let Some(state) = state.upgrade() {
                            let mut offline = state.offline.lock().unwrap();
                            if offline
                                .get(&id)
                                .is_some_and(|(_, deadline)| *deadline == until)
                            {
                                offline.remove(&id);
                            }
                        }
                    });
                }
            }
        }
    }
}
