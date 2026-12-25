# Koris v1 · Neton 1.2.0 控制面

Koris 是独立服务。继承 fastetcd 的 OpenRaft、MVCC、持久化、租约和内部节点通信。保留原存储格式与版权。客户端入口只用 msgtrans 2 的 TCP Request/Response，内部调用同一组已鉴权的服务方法，禁止回环代理、旁路写存储或双写。明文仅允许回环，远程要求 TLS 和已启用的鉴权，不得静默降级。

## 协议

bizType 1 表示 v1。关联与分帧由 msgtrans 负责。UTF-8 JSON 请求含 op、body 和可选 token。body 复用已有消息字段，bytes 用标准 Base64，64 位整数输出十进制字符串。响应互斥含 result 或 error（code 数值、message 文本）。未知版本或操作、非法输入显式失败。请求、响应和等待时间均有上限，超时写入结果未知，调用端不得自动重试。

- kv.range、kv.put、kv.deleterange、kv.txn、kv.compaction 共享 MVCC 修订号。默认线性读，事务比较失败返回 succeeded=false。
- lease.grant、lease.keepalive、lease.timetolive、lease.revoke、lease.leases 使用真实租约 ID。断连不撤销，心跳不续租，过期由集群裁定。
- watch 从 start_revision（含）等待一个完整变更批次，空闲超时可用同一游标继续。快照 R 后请求 R+1，仅处理完整批次后推进。压缩或溢出要求重新读取快照，禁止跳过事件。旧式阻塞等待需另开连接。

## Neton

独立 koris-kotlin 通过 msgtrans-kotlin 连接，不把协议依赖放进 core。按环境隔离键前缀，实例使用租约键。配置在同一事务中创建不可变版本并切换 current。Neton 应用侧复用 ExternalConfigSource、ConfigRef 和 ServiceAddressSource。控制面故障须与权威空集合区分，坏配置保留最后有效版本。业务不依赖 koris revision 或传输类型。

## v1 字段与上限

消息例子（bizType=1，request ID 由 msgtrans 生成）

    {"op":"kv.range","body":{"key":"YQ=="}}
    {"result":{"header":{"revision":"12"},"kvs":[{"key":"YQ==","value":"Yg==","mod_revision":"12"}]}}
    {"error":{"code":12,"message":"unsupported operation"}}

外层只接受 op、body、token。body 为对象，字段沿用 crates/proto 中的 protobuf JSON 映射，默认值可省略。token 只用于服务鉴权，不在失败消息中回显。业务请求及最终响应各限 1 MiB，按编码后字节数计算。连接最多 128，收发保留缓冲各限 2 MiB。请求处理时限 4 秒，Native 端请求上限 6 秒。忽略 OneWay，不派发写操作。

| code | 处理方式 |
| --- | --- |
| 3 | 请求无效。沿用现有身份检查，启用鉴权后缺少身份也属于此类 |
| 4 | 等待超时。Watch 用原游标继续，写操作需先核实结果 |
| 7 / 16 | 权限不足 / 令牌无效 |
| 8 | 超限。缩小查询范围，写操作不得推断未提交 |
| 12 | 未支持的版本或操作 |
| 13 / 14 | 响应异常 / 正在排空 |

管理命令来自显式白名单。支持 auth.authenticate、auth.enable、auth.disable、auth.status、auth.user.*、auth.role.*、cluster.member.*、maintenance 的一元操作，具体集合见 crates/server/src/wire.rs。权限检查复用现有服务。内部节点管理与快照流不向 v1 客户端开放。独立监控端口提供 /livez、/readyz 和 /metrics。监控线程对完整路由持弱引用，避免延长存储生命周期。

### Watch 与配置

    {"op":"watch","body":{"create_request":{"key":"YQ==","start_revision":"13"}}}

一次请求只接收一个 create_request。禁止 fragment 和 progress_notify。跳过 created 确认，返回首个事件批次或 canceled。压缩后读取权威快照，重新以快照版本加一订阅。Neton 的 changes 仅发送刷新提示，每轮重读 current 所在快照，并从 R+1 等待。提示允许合并，不能当作可靠事件消费。新客户端使用下文 K-02 的主动订阅。

配置键为 /neton/{namespace}/config/{service}/current 和 releases/{id}（同级）。一次 txn 校验 current 值和新 ID 不存在，同时写入完整 JSON 文件组和新指针。首次发布比较 current 的 version=0。回滚生成新 ID。服务键为 /neton/{namespace}/services/{service}/{instance}，值为 IP 字面量，服务端口由调用端统一配置。前缀只做命名隔离，权限隔离要求单独配置 RBAC。注册附带租约，withRegistration 每约 TTL/3 续期，续期失败取消工作，退出尝试撤销。网络故障时最终以租约过期为准。

### 就绪与停机

koris 启动先开放独立的监控端口，/readyz 保持未就绪。msgtrans 完成本地 TCP 会话接入后才安装完整健康路由，再由现有 Raft 就绪条件裁定。10 秒内无法确认接入则停止启动。SIGTERM 先排空 msgtrans 并释放分发入口，再停 Raft 并同步 MVCC。监控线程不得持有超出服务生命周期的数据库强引用。通过同目录重启和检查日志同时验证数据与关闭状态。

## RT-06～08 独立接入

删除旧客户端 gRPC 入口和健康服务，监控仅在独立端口。OpenRaft 内部 peer 暂保留 tonic。非回环监听要求 msgtrans tcp-tls 完整 PEM 证书链、私钥和已启用的鉴权。Native 客户端用指定信任根校验 DNS 或 IP，失败禁止回退明文。非回环禁止关闭鉴权。三节点使用独立进程、端口、持久化目录和同一初始成员表，验证提交、主节点终止、重选与恢复追平。Linux CI 构建服务端并运行相同 Kotlin/Native 契约，区分主机执行与交叉编译。

## 名称与兼容边界

Koris 由 koris-server、koris-raft、koris-storage、koris-proto 和 koris-migrate 组成。Rust 端维护本协议和行为，独立 koris-kotlin 在 CI 中固定完整服务端提交。包名调整不改变 bizType 1、持久化格式及已有节点的 peer RPC 名称。新旧客户端互通通过真实请求与重启验收。

## K-01～04 · v1 增量契约

- K-01 每连接最多一个可选会话租约。session.grant(grace_seconds=3..120) 返回 ID、TTL 和仅交给持有人的 resume 随机凭据。服务端每 TTL/3 使用 msgtrans 反向请求（bizType 3，收到 ping 回复 pong），成功后走原租约续期路径。断线停止探测，尽力最后续期一次，以集群 TTL 到期为准。session.resume(ID,resume) 只允许原接入进程、相同鉴权令牌和未过期的离线记录，成功轮换凭据。进程重启、失去凭据、无法续期均需按注册状态重新建立。普通 lease.grant 不变。
- K-02 watch.subscribe(id,key,start_revision,coalesce_ms) 订阅单个 Base64 键。id 为连接内唯一正整数，起点为正整数，最多 16 项。bizType 2 单向消息附带 id。窗口 0 逐批传递原始结果，1..1000 ms 合并为刷新提示，提示不代表完整历史。压缩、取消、溢出需按快照重同步。watch.cancel(id) 和断线释放资源。
- K-03 在一个连接上复用请求、推送和探测。订阅任务独立于请求处理，发送限时，慢消费者不能无限积压。配置读取采用快照 R 后从 R+1 订阅。旧 watch 保留一次等待语义。
- K-04 korisctl 复用 msgtrans 请求和现有 ACL。管理端口默认关闭，仅支持显式回环地址和已启用的鉴权，传入 root 的 Bearer 令牌，限定为只读诊断操作，不公开内部路由。

### 连接与恢复

客户端先建立接收通道再发送订阅，防止历史回放早于应答。以连接和 id 匹配推送，连接销毁时终止未完成的订阅。示例请求为 `{"op":"watch.subscribe","body":{"id":1,"key":"YQ==","start_revision":12,"coalesce_ms":25}}`。合并提示示例为 `{"id":1,"result":{"refresh":true,"batches":3}}`。完整批次使用 result.events。推送前重新检查键权限，超出 1 MiB 返回错误 8，发送超时 2 秒关闭连接。取消不撤回在途消息，客户端应使用新 id。

会话探测间隔为 TTL 的三分之一。认领凭据不得进入日志，离线表最多 1024 项。重复绑定返回 6，凭据失效返回 9。认领只恢复续期，订阅须重新建立。显式 revoke 可提前结束租约。控制面不可用时最后一次续期可能失败，宽限期不保证足额。绑定仅管理续期，普通租约 ACL 仍然适用，不能用作业务写入的排他锁。

korisctl 使用 status、members、leases、ttl ID、get KEY 和 login USER。远程连接必须配置 --pin。独立 --admin-addr 只开放 GET /v1/status、/v1/members、/v1/leases，禁止透传任意操作。详细用法见 README.md。

## K-06 可迁移会话与 K-07 稳定性

显式 session.portable.grant 和 session.portable.resume 由同一个 namespace、令牌和租约 ID 关联。持有有效凭据即允许主动移交，不要求旧节点在线确认断线。绑定键 /koris/v1/sessions/{namespace}/{ID} 由原租约托管，保存凭据摘要。认领在单次 kv.txn 中比较旧摘要与租约并轮换摘要。并发只允许一次成功，失败不撤销租约，旧连接下次探测发现代际变化后停止。普通 session.grant 不增加 KV 读写。迁移不恢复订阅，不保证业务互斥。仅可信注册者拥有该前缀读写权，业务消费者不应有写权限。

长稳验收覆盖连续写、订阅、取消、认领和回收，记录实际运行时长、RSS、成功次数及异常数。区分本机验证与生产容量。

### K-06 线协议与失效边界

- bizType 1 新操作不改变旧操作的语义。grant 的 body 提供 namespace 和 grace_seconds（3 至 120）。resume 另带字符串 ID 和上一代 resume。成功响应沿用 ID、TTL、resume。老服务端不认识新操作时直接失败，不回退为本机会话。
- 绑定键内容为带域分隔的 SHA-256 摘要，输入包含键名、ID、TTL、令牌和随机凭据。令牌与凭据明文不写入这个键。首次写入比较 VERSION=0，认领比较 VALUE 与 LEASE，原子替换后才续期。撤销或租约过期时由 KV 层连同服务键一起清理。凭据或代际不匹配返回 9。
- 接管只转移续期责任。旧会话下次探测读取权威绑定键，摘要不符则停止，旧连接未完成的续期可能再延长一次 TTL。不要从旧端撤销已移交的租约。普通 KV、显式续期与撤销仍按原 ACL 授权。该模型要求同一命名空间的注册者互信。声明失败或回复丢失时核对键与 TTL，禁止无条件重放。
- 新主必须在剩余 TTL 内可用且认可原令牌。令牌过期、跨集群恢复、失去内存句柄时按实例状态重新注册。能力只覆盖单个租约，不提供自动选主寻址或跨故障的业务锁。
