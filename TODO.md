# Neton 1.2.0 联调验收

- [x] RT-01 确定客户端与节点边界、版本、错误和读写语义，见 SPEC.md。
- [x] RT-02 msgtrans 独占客户端入口，鉴权、错误、限额、退出验证。
- [x] RT-03 KV、CAS、Watch 续读与压缩、租约续期及到期、重启持久性。
- [x] RT-04 Kotlin/Native 实连，Neton 服务发现与配置切换、错误回退。
- [x] RT-05 清理旧发行入口，保留来源说明，运行 Rust 工作区和 Neton 全量回归。

## 运行验证

- macOS ARM64。Neton 16 个 Native 模块与 KSP 共 1,144 项用例，0 失败，0 跳过。PostgreSQL 和 Redis 使用临时实例并通过报告检查。
- 连续三轮本地独立进程冷启动、正常退出、原目录重启。每轮均核对 KORIS_LIVE_OK 和 KORIS_RESTART_OK，检查监控路由的就绪顺序、存储关闭状态、授权读取与未授权拒绝。
- Neton 可选模块的 macOS ARM64、Linux x64/ARM64 ABI 已校验。Linux ARM64 执行、Windows 产物、跨机器加密访问与镜像构建未验，不能据此发布生产支持声明。
- Rust 全工作区使用 cargo test --workspace --locked --no-run 生成测试清单，分批执行 79 个测试程序，修复后按目标复测。最终 585 通过，0 失败，2 个默认忽略项为 quick_repair_child（由父用例拉起）和独立磁盘计时 two_phase_commit_cost。工作区文档测试通过。Watch 积压双轮 6,000 条写入验证耗时 756.54 秒，不能用作性能基线。
- 移除旧 gRPC 客户端入口、ctl、旧部署及其外部脚本。存储文件名保留，独立入口与镜像使用 koris。历史记录见 docs/upstream，原始许可与来源见 NOTICE。

- [x] RT-06 删除客户端 gRPC 和旧发行工具，验证 TLS、错误证书拒绝和鉴权。
- [x] RT-07 Linux x64 原生执行、非回环 TLS 和禁止远程关闭鉴权。[Neton 194c126d](https://github.com/netonframework/neton/actions/runs/51643671489) 与 [改名前的 68ba724](https://github.com/zoujiaqing/retcd/actions/runs/51643359160) 均通过。
- [x] RT-08 三节点选举、故障切换与恢复。

RT-06、08 已在 macOS ARM64 验证回环 TLS、错误 CA 拒绝、鉴权写入和同机三进程强杀主节点后重新选主、CAS 更新与原节点恢复。非回环由 Linux x64 CI 验收通过。上述 RT-05 数字为首次接入基线。

移除旧发行工具后，macOS ARM64 Rust 工作区 75 个测试程序共 570 项通过、0 失败、2 项默认忽略，文档测试通过。Neton 16 个 Native 模块和 KSP 共 1,144 项通过。

- [x] 统一产品、Rust crate、Native 适配器和互通用例命名为 Koris。
- [ ] 完成代码精简和联调后再提交到 privchat/Koris。当前继续使用开发仓库。

## Koris 发布前计划

- [ ] K-01 可选会话租约。验证重连认领、代际隔离、宽限期和主节点切换。显式 TTL 租约继续独立工作。
- [ ] K-02 增量推送与背压。完整历史模式保序且不合并，最新状态模式可合并通知。慢消费者超过容量后显式重同步。
- [ ] K-03 单连接复用。大快照或慢 Watch 不得阻塞续租。完成断线和取消验收后再调整连接默认值。
- [ ] K-04 实现 korisctl 和独立的鉴权 HTTP/JSON 管理接口。保留健康监控与管理操作之间的权限边界。
- [ ] K-05 调试、精简及许可审查完成后，从审核过的文件快照在空仓库 git@github.com:privchat/Koris.git 创建唯一无父提交。保留 LICENSE、NOTICE、第三方许可与变更归属。无需转移 fork、推送历史分支或旧标签。如果目标已有提交，停止并核实，不覆盖。发布时更新 Cargo 元数据、Neton 固定提交和文档链接。
