//! Real msgtrans client for binary-level storage and lifecycle regression.
#![allow(dead_code)]
use fastetcd_proto::etcdserverpb::*;
use msgtrans::{RequestOptions, TcpClientConfig, TransportClient, TransportClientBuilder};
use tonic::{Response, Status};
pub struct KvClient(TransportClient);
macro_rules! method {
 ($name:ident,$op:literal,$req:ty,$resp:ty) => {
 pub async fn $name(&mut self, req:$req)->Result<Response<$resp>,Status> {
 let payload=serde_json::to_vec(&serde_json::json!({"op":$op,"body":req})).unwrap();
 let reply=self.0.request_with_options(payload.into(),RequestOptions::default().biz_type(1)).await.map_err(|e|Status::unavailable(e.to_string()))?;
 let mut body:serde_json::Value=serde_json::from_slice(&reply).unwrap();
 if let Some(e)=body.get("error") {
 return Err(Status::new(tonic::Code::from_i32(e["code"].as_i64().unwrap() as i32),e["message"].as_str().unwrap()))
 }
 Ok(Response::new(serde_json::from_value(body["result"].take()).unwrap()))
 }
 };
}
impl KvClient {
    pub async fn connect(url: String) -> anyhow::Result<Self> {
        let addr = url.strip_prefix("http://").unwrap_or(&url);
        let mut client = TransportClientBuilder::new()
            .protocol(TcpClientConfig::new(addr)?)
            .build()
            .await?;
        client.connect().await?;
        Ok(Self(client))
    }
    method!(put, "kv.put", PutRequest, PutResponse);
    method!(range, "kv.range", RangeRequest, RangeResponse);
    method!(
        compact,
        "kv.compaction",
        CompactionRequest,
        CompactionResponse
    );
    method!(txn, "kv.txn", TxnRequest, TxnResponse);
    method!(
        delete_range,
        "kv.deleterange",
        DeleteRangeRequest,
        DeleteRangeResponse
    );
    method!(
        lease_grant,
        "lease.grant",
        LeaseGrantRequest,
        LeaseGrantResponse
    );
    method!(
        lease_time_to_live,
        "lease.timetolive",
        LeaseTimeToLiveRequest,
        LeaseTimeToLiveResponse
    );
    method!(
        user_add,
        "auth.user.add",
        AuthUserAddRequest,
        AuthUserAddResponse
    );
    method!(
        user_list,
        "auth.user.list",
        AuthUserListRequest,
        AuthUserListResponse
    );
    method!(watch, "watch", WatchRequest, WatchResponse);
}
