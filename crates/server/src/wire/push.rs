use super::*;
use msgtrans::SendOptions;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Subscription {
    id: u64,
    key: String,
    start_revision: i64,
    #[serde(default)]
    coalesce_ms: u64,
}

// Gateway emits exactly one newline-terminated JSON object per Body frame.
async fn next(body: &mut Body) -> Value {
    if let Some(Ok(frame)) = body.frame().await {
        if let Some(bytes) = frame.data_ref().filter(|b| b.len() <= LIMIT) {
            if let Ok(v) = serde_json::from_slice(bytes) {
                return v;
            }
        }
    }
    error(14, "watch ended; resnapshot")
}
fn terminal(v: &Value) -> bool {
    v.get("error").is_some() || v["result"]["canceled"] == true
}
impl Handler {
    pub(super) fn cancel_watch(&self, sid: SessionId, body: &Value) -> Value {
        let Some(id) = body["id"].as_u64() else {
            return error(3, "invalid watch id");
        };
        if let Some(h) = self.2.watches.lock().unwrap().remove(&(sid, id)) {
            h.abort()
        }
        json!({"result":{"id":id}})
    }
    pub(super) async fn subscribe(
        &self,
        sid: SessionId,
        body: Value,
        token: Option<String>,
    ) -> Value {
        let Ok(sub) = serde_json::from_value::<Subscription>(body) else {
            return error(3, "invalid watch");
        };
        let id = sub.id;
        if id == 0
            || sub.start_revision < 1
            || sub.coalesce_ms > 1000
            || sub.key.is_empty()
            || sub.key.len() > 8192
        {
            return error(3, "invalid watch parameters");
        }
        {
            let mut jobs = self.2.watches.lock().unwrap();
            jobs.retain(|_, j| !j.is_finished());
            if jobs.contains_key(&(sid, id)) {
                return error(6, "duplicate watch");
            }
            if jobs.keys().filter(|(s, _)| *s == sid).count() >= 16 {
                return error(8, "watch limit");
            }
        }
        let request = json!({"create_request":{"key":sub.key,"start_revision":sub.start_revision.to_string()}});
        let response = match self.route("watch", request, token.clone()).await {
            Ok(r) if r.status().is_success() => r,
            Ok(_) => return error(7, "watch rejected"),
            Err(v) => return v,
        };
        let mut stream = response.into_body();
        let first = next(&mut stream).await;
        if first["result"]["created"] != true && !terminal(&first) {
            return error(13, "invalid watch acknowledgement");
        }
        let handler = self.clone();
        let task = tokio::spawn(async move {
            let mut pending = terminal(&first).then_some(first);
            loop {
                let mut event = match pending.take() {
                    Some(v) => v,
                    None => next(&mut stream).await,
                };
                if sub.coalesce_ms > 0 && !terminal(&event) {
                    let until =
                        tokio::time::Instant::now() + Duration::from_millis(sub.coalesce_ms);
                    let mut count = 1;
                    while tokio::time::Instant::now() < until {
                        let Ok(v) = tokio::time::timeout_at(until, next(&mut stream)).await else {
                            break;
                        };
                        event = v;
                        if terminal(&event) {
                            break;
                        }
                        count += 1;
                    }
                    if !terminal(&event) {
                        event = json!({"result":{"refresh":true,"batches":count}})
                    }
                }
                // Recheck current credentials and key permissions before releasing any data.
                let check = handler.call(
                    "kv.range",
                    json!({"key":sub.key,"count_only":true,"serializable":true}),
                    token.clone(),
                );
                if !matches!(tokio::time::timeout(Duration::from_secs(2),check).await,Ok(v) if v.get("result").is_some())
                {
                    event = error(7, "watch authorization lost")
                }
                event["id"] = json!(id);
                let mut bytes = event.to_string().into_bytes();
                if bytes.len() > LIMIT {
                    event = error(8, "batch too large; resnapshot");
                    event["id"] = json!(id);
                    bytes = event.to_string().into_bytes();
                }
                let Some(server) = handler.transport() else {
                    break;
                };
                let send =
                    server.send_with_options(sid, bytes.into(), SendOptions::new().biz_type(2));
                if !matches!(
                    tokio::time::timeout(Duration::from_secs(2), send).await,
                    Ok(Ok(_))
                ) {
                    let _ = server.close_session(sid).await;
                    break;
                }
                if terminal(&event) {
                    break;
                }
            }
        });
        self.2
            .watches
            .lock()
            .unwrap()
            .insert((sid, id), task.abort_handle());
        json!({"result":{"id":id}})
    }
}
