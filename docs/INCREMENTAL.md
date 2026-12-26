# 增量开发验证记录

## P0 · 工具平台审查

从 66d7a8a 接续。没有更新正式版或收款信息。仅使用临时合成文件。

| 范围 | 已验证 | 限制 |
|---|---|---|
| Windows x64 | 本地 cargo test、真实 samtools 转换、SeqKit 2.14.0 统计 | 未验安装器、bcftools 和 fastp |
| Linux x64 (WSL) | samtools + bcftools、SeqKit 2.14.0、fastp 1.0.1 合成 FASTQ 质控、读取 HTML、重复输出拒绝与清理 | 系统 fastp 与源码构建目标 1.4.0 不同 |
| Web | 类型、构建、Vitest，恶意 HTML 仅保留静态表格和文本 | 脚本图表不可见。原始 HTML 可能含本地路径，勿外发 |
| fnOS x86/ARM64、Docker、macOS | 未实机验证 | 不根据清单判断兼容性 |

工具商店只接受固定版 HTTPS 和 SHA-256。SeqKit、mosdepth、uv、Temurin 的哈希来自对应上游发布资产，实下载复核 SeqKit Windows / Linux x64。PLINK2、SnpEff 和 fastp 仅允许由管理员提供，未验证的包不自动安装。mosdepth 仅接受 BAM。系统 PATH、配置的程序目录和环境变量仍须由可信管理员控制，不等同于安装包校验。外部程序并未运行在系统沙箱中。

示例：在授权目录登记合成 FASTQ，打开工具箱，选 SeqKit stats 后提交。fastp 输出需支持硬链接的文件系统，遇到同名文件更换目录。工作流中断后标为失败，可检查已完成步骤再恢复。启动与取消的并发边界、断电时多文件事务、跨平台安装/卸载尚待实机验证。

验证命令：cargo fmt --all --check、cargo clippy --all-targets -- -D warnings、cargo test，apps/web 下 pnpm typecheck、pnpm test、pnpm build。设置 REQUIRE_SEQKIT=1 和 REQUIRE_FASTP=1 可强制执行真实工具检查。

## P1 · 从文件到下一步

已验证 Windows 合成 CRAM → 两份参考排错和匹配 → BAM + 索引 → 覆盖度和 FASTQ → 原文件 SHA-256 一致。cargo test 通过，新增部分匹配和第二个输出冲突回滚测试。Web 类型、11 项测试、构建通过。受限目录硬链接失败后改用 tempfile 的 persist_noclobber，覆盖 P0 输出发布逻辑。

在首页选择最近文件，可查看所在卷空间、样本、实测深度和 M5 证据，进入转换预检。参考库仅由用户触发，无法取得上游校验值则拒绝自动入库。仅对已入库参考自动匹配，名称和长度只提供线索。旧绑定不自动清除。空间预估不含全部临时文件。

未支持 VCF lift-over、跨参考重新比对、转换中途暂停和断点续算。取消后重跑，批次冲突回滚不提供断电事务保证。
