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

## Koris 会话与管理验收

- [x] K-01 会话租约与断线宽限。验证原进程认领、凭据轮换、过期拒绝、主动撤销及强杀主节点后旧实例过期和新主重新注册。跨节点认领不在本期范围内。
- [x] K-02 Watch 主动推送。完整回放保序，三次发布合并为一次刷新提示。容量为一的历史队列溢出明确返回错误 8，消费方须重读快照。
- [x] K-03 单连接复用。订阅积压时同一连接发布 192 KiB 配置，跨越租约 TTL 后注册仍可见。覆盖订阅取消和断线清理。该场景不代表极限带宽下的时延保证。
- [x] K-04 korisctl 与只读管理接口。实测 SPKI 错误拒绝、登录、状态、成员、键、租约及 TTL 查询、管理端口回环限制及未授权拒绝。

本轮 macOS ARM64 实连六项标记全部通过。Rust 76 个测试程序共 571 项通过、0 失败、2 项默认忽略，文档测试通过。Neton 16 个 Native 模块与 KSP 共 1,144 项通过，PostgreSQL 和 Redis 执行标记已核对。Linux 工作流须在开发仓库发布对应提交并更新固定版本后复验。

## 发布前计划

- [ ] K-05 调试、精简及许可审查完成后，从审核过的文件快照在空仓库 git@github.com:privchat/Koris.git 创建唯一无父提交。保留 LICENSE、NOTICE、第三方许可与变更归属。无需转移 fork、推送历史分支或旧标签。如果目标已有提交，停止并核实，不覆盖。发布时更新 Cargo 元数据、Neton 固定提交和文档链接。
