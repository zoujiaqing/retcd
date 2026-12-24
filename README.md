# retcd

面向 Neton 的独立配置与服务发现进程。客户端使用 msgtrans 2 over TCP。单节点与多节点沿用 OpenRaft、MVCC、WAL、redb 和租约状态机。节点间通信仍用原来的内部协议。客户端不兼容 etcdctl。

## 本地运行

需要 Rust stable 和 protoc。先在空目录启动单节点，默认客户端、内部节点与监控分别使用回环端口 2379、2380、2381。

    cargo build --locked --bin retcd
    target/debug/retcd --data-dir ./default.retcd --client-addr 127.0.0.1:2379
    curl -f http://127.0.0.1:2381/readyz

用 SIGTERM 停机。原目录重启加 --initial-cluster-state existing。服务端明文仅限回环，适用于同一受信任主机的开发验证。禁止经端口转发公开部署。不要用真实凭据做测试。

## 验证

    cargo test --locked --workspace --no-fail-fast

在相邻的 neton 仓库运行以下命令。脚本分配本地端口和临时数据目录，检查配置切换、Watch、过期摘除、SIGTERM 与持久性。

    ./gradlew -Pnetonstream.local=false :neton-retcd:linkDebugTestMacosArm64
    python3 tools/ci/retcd-interop.py ../retcd/target/debug/retcd neton-retcd/build/bin/macosArm64/debugTest/test.kexe

参见 [协议](SPEC.md)、[验收](TODO.md) 和 [来源](NOTICE)。客户端仅开放 msgtrans。上游对照请使用独立的 glennswest/fastetcd 仓库。

## 远程访问

先在可信回环环境中初始化用户、权限并启用鉴权，再以原数据目录和 existing 模式重启。指定 --client-addr、--cert-file 和 --key-file。证书 SAN 必须包含客户端访问的 IP 或 DNS 名，私钥仅供服务进程读取。缺少证书或鉴权时拒绝非回环监听。客户端用 withRetcdTls 指定信任根和已签发的短期令牌。服务端证书验证与用户授权独立，客户端链路不提供双向证书验证。监控保持回环，跨主机节点链路另配 peer TLS。

互通脚本需要支持 req -addext 的 OpenSSL，默认在回环上验证 TLS。Linux CI 通过 NETON_RETCD_TLS_HOST 选择临时运行器的非回环 IPv4。三节点测试在同一主机启动三个独立进程，故障注入仅终止测试进程。
