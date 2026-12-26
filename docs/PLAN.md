# 迭代计划与验收状态 / Plan & status

最后更新：2026-12-26（开发分支）

## 增量开发（未发布）

P0 工具平台安全修复已合入。P1 本地工作台、P2 质量摘要与独立研究预览、P3 应用离线模式已通过 #24 合入。离线字典、双向转换断点和 ClinVar 版本索引已通过 #26 合入。全文件逐 ALT 注释与 ClinVar 更新已通过 #27 合入。VCF 归一化与 Picard 坐标转换已通过 #28 合入。短读段重新比对与 Ensembl 双向映射下载已通过 #29 合入。分段恢复、自动资源预算和重新比对质量对比已通过 #30 合入。综合质控、IGV.js 区间浏览和一键工作流已通过 #31 合入。本地 GTF 检索与轨道、PDF / HTML 导出和 ClinVar 证据浏览已通过 #32 合入。GENCODE、基因详情、单样本汇总与染色体概览已通过 #33 合入。本轮预览加入独立档案、变异筛选、收藏笔记、环形图、遗传特征科普和授权双人或三人汇总及 PDF。下一步用获授权的成套参考、映射和验证数据复核双向迁移、复杂等位基因及大样本性能。[验证矩阵和限制](INCREMENTAL.md)列出了合成数据与平台覆盖范围。下一步验证 fnOS、Docker、安装器、长时间中断恢复和系统级断网。真实全量 BAM / CRAM 重新比对的资源开销、读组保真、数据库许可与版本化证据、亲缘分析均须单独验收。

## 已完成

| 里程碑 | 内容 | 验证方式 |
|---|---|---|
| M0 骨架 | Rust workspace、Vue 布局、Tauri/Axum 双入口、SQLite 迁移、导航/主题/语言/响应式 | `cargo test`、`pnpm test/build`、Chromium 截图（浅/深色、中/英、手机宽度）、Xvfb 下运行桌面版 |
| M1 文件与参考 | 安全登记、格式识别、Header 读取、quickcheck、FASTA 导入 + faidx + 逐序列 MD5、M5 匹配、文件详情四 Tab | `genome-service/tests/e2e.rs`：正确参考自动关联；同名同长但内容不同的参考被拒绝 |
| M2 转换与任务 | CRAM↔BAM、FASTQ（collate）、BAM↔SAM、VCF→BGZF、各类索引、flagstat/stats/coverage、SHA-256；状态机、`.part` 原子输出、取消、重试、重启恢复、SSE | e2e 测试用真实 samtools 1.24；自研 MD5 与 `samtools dict` 交叉校验 |
| M3 下载中心 | aria2 管理、HTTP/FTP/磁力/种子、官方资源目录、发布方 MD5 校验后自动导入、BT 每日上传配额（跨重启增量计数）、确定性 Web Seed 种子工具、SSRF 防护 | `genome-download/tests/aria2_it.rs` 真实 aria2 RPC 下载；配额/增量/种子单元测试 |
| 统计 | NKN 匿名使用人数（24h/30d/90d）、首次启动生成地址、默认开启、可关闭，完成向导后每 24 h 签到 | 交易字节与官方 Go 实现一致（测试向量）；链上提交需真实网络，在沙箱中无法验证 |
| M4 打包（部分） | Windows NSIS、fnOS x86/ARM64 fpk、Docker、CI；安装时隐私说明与统计开关 | 本地模拟 fnOS 安装向导 + start/status/stop；CI 构建全部产物并检查 PE 版本信息 |

## 待办 / 风险

1. **fnOS 真机验收（高优先级）**：manifest 字段、`platform` 取值、安装/卸载向导 JSON、`TRIM_*` 环境变量名
   按公开资料实现，开发环境无法访问 developer.fnnas.com。若官方 `fnpack` 可用，`build-fpk.sh` 会优先调用它。
   需在 x86 与 ARM 设备上各安装一次并确认：图标、端口、共享目录授权、卸载保留数据。
2. **30× 实测性能**：用真实 30× CRAM 测 CRAM→BAM / FASTQ 的时长、内存、磁盘峰值，校准空间估算系数。
3. **发布 BT 种子**：维护者下载并校验官方参考后，用 `genomedock-server make-torrent` 生成种子，
   写入 `manifest.json` 的 `bt` 字段（见 `docs/BT_DISTRIBUTION.md`）。
4. 下载限额的 OS 级硬限速（当前为 2 s 采样，可能有少量超额）。
5. V1.1：HTML 报告、更多 QC 图表；V1.2 方向包括扩大 IGV.js 浏览范围、增加本地注释轨道。当前预览使用鉴权区间请求，后续需验证全量注释索引开销和不同平台的文件保存行为。
6. 代码签名（Windows Authenticode）：SignPath Foundation 已接入 CI（`docs/CODE_SIGNING.md`），
   需维护者按 `docs/SIGNPATH_APPLICATION.md` 发布未签名 v0.1.0、提交申请并在获批后填写凭据。
7. 诊断包导出（脱敏级别选择）。

## 指数和个人位点研究预览

#34 已合并。本轮引入版本化人群汇总频率、固定面板 PI/CPI、授权档案七个位点与报告边界。[验证范围](INCREMENTAL.md)仅涵盖软件行为。下一步单独评估人群代表性、分型误差、近亲替代、来源维护和独立验证。保持研究限定，不设置身份判断阈值。

#36 已合并。后续研究预览增加 GD110 固定子集累计指数、瞳色参数复核、六项综合报告。仍需经授权独立队列检验概率校准与跨人群适用性，评估弱表达和稀有 ABO 亚型、发色和发质验证集，以及连锁与人群分层对指数的影响。详见[模型限制](TRAIT_MODELS.md)。

#37 合并后增加预选双位点 LD 与重组模型、EUREYE 最高分分组校准和九项研究报告。下一步需要独立且获授权、具有相同实测标签定义的多地区验证队列。跨人群复核未显示改善，保留原始分数。多位点重组图谱、性别特异传递和真实家庭验证尚未完成。
