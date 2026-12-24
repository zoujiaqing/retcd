# Neton 1.2.0 联调验收

- [x] RT-01 确定客户端与节点边界、版本、错误和读写语义，见 SPEC.md。
- [x] RT-02 msgtrans 独占客户端入口，鉴权、错误、限额、退出验证。
- [x] RT-03 KV、CAS、Watch 续读与压缩、租约续期及到期、重启持久性。
- [x] RT-04 Kotlin/Native 实连，Neton 服务发现与配置切换、错误回退。
- [x] RT-05 清理旧发行入口，保留来源说明，运行 Rust 工作区和 Neton 全量回归。

## 运行验证

- macOS ARM64。Neton 16 个 Native 模块与 KSP 共 1,144 项用例，0 失败，0 跳过。PostgreSQL 和 Redis 使用临时实例并通过报告检查。
- 连续三轮本地独立进程冷启动、正常退出、原目录重启。每轮均核对 RETCD_LIVE_OK 和 RETCD_RESTART_OK，检查监控路由的就绪顺序、存储关闭状态、授权读取与未授权拒绝。
- Neton 可选模块的 macOS ARM64、Linux x64/ARM64 ABI 已校验。Linux 执行、Windows 产物、跨机器加密访问与镜像构建未验，不能据此发布生产支持声明。
- Rust 全工作区使用 cargo test --workspace --locked --no-run 生成测试清单，分批执行 79 个测试程序，修复后按目标复测。最终 585 通过，0 失败，2 个默认忽略项为 quick_repair_child（由父用例拉起）和独立磁盘计时 two_phase_commit_cost。工作区文档测试通过。Watch 积压双轮 6,000 条写入验证耗时 756.54 秒，不能用作性能基线。
- 旧 gRPC 对照入口、内部包名、存储文件名及历史部署资料仍保留，独立入口与镜像使用 retcd。历史记录见 docs/upstream，原始许可与来源见 NOTICE。
