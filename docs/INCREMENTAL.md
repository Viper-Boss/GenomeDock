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

此前未支持转换断点。现已增加可选分段恢复，见下文。仍未支持 VCF lift-over、跨参考重新比对和进程原地暂停。批次冲突回滚不提供断电事务保证。

## P2 · 本地质量摘要与研究预览

WSL cargo test 通过，bcftools stats -s - 统计合成 VCF，测试确认 3 条记录和已测 0 缺失率，另有 25% 和未知值解析用例。仅在每个样本均有完整 PSC 行且分母为正时汇总，不保留样本名。Web 类型、测试和构建通过。任务中心按任务显示 samtools、fastp、SeqKit 和 bcftools 指标。未实现统一的临床质量评级。

工具箱 → 研究预览可手动旋转合成人偶、切换骨架、示意年龄和材质色。使用局部三维坐标与透视投影，无外部模型。授权预检只在页面内存，不接收亲缘样本，不存报告。ClinVar 支持离线索引、手动查询和按需批量注释。微基因、亲缘分析和表型推断均未接入。现有插件、任务和工作流沿用，未额外引入 FastQC、MultiQC、IGV.js 或 Picard。

## P3 · 控制台和离线模式

| 验收项 | 状态和证据 |
|---|---|
| Windows x64 服务 | 已验证。cargo fmt、clippy、cargo test（99 项通过）。实际执行 samtools 和 SeqKit，bcftools 及 fastp 的真实运行见 Linux |
| Linux x64 / WSL | 已验证。cargo test（106 项通过），含真实 bcftools、samtools、aria2、SeqKit 与 fastp。fastp → SeqKit 的下一步输入 ID 与上一步输出 ID 一致 |
| 桌面与移动浏览器尺寸 | 已验证。Web 类型检查、12 项测试和生产构建通过（含旧版任务诊断脱敏回归）。本地无头 Chrome 1440 和 390 像素视口，无页面错误，未观察到页面外部请求。使用临时管理员、临时目录及合成 FASTQ |
| 离线模式 | 实验预览。浏览器打开开关后重启服务，保持离线，统计刷新、工具安装返回 403，登记 Demo.fastq 并执行 SeqKit，导出 JSON 含版本且未见合成文件名和临时路径。关闭离线模式后 NKN 仍关闭。服务测试覆盖远程探测及下载拒绝、离线 CRAM 转换和原件哈希 |
| 研究区 | 实验预览。手动模型旋转和骨架切换可操作。授权表仅演示，不保存，不作法律或医学判断 |
| 尚未验证 | Windows Tauri 安装版、fnOS 两架构与 Docker 实机，系统级 DNS 抓包、外部二进制全程网络隔离、30× 全量 WGS 性能与掉电恢复、NKN 真实链上人数。本轮不触发真实签到 |

截图均来自本地浏览器的合成数据测试，展示最终分支。P0 [工具商店](media/incremental/store.png) · P1 [首页文件指引](media/incremental/home.png) · P2 [质量摘要](media/incremental/quality.png) / [手动人偶](media/incremental/figure.png) · P3 [隐私开关](media/incremental/privacy.png) / [窄屏首页](media/incremental/mobile.png) / [英文深色](media/incremental/mobile-en.png)。

### 范围和来源

- [refget](https://samtools.github.io/hts-specs/refget.html) 提供序列标识背景。自动关联限定已导入参考，不推定完整组装版本。
- [Picard LiftoverVcf](https://gatk.broadinstitute.org/hc/en-us/articles/30332012241051-LiftoverVcf-Picard) 用于后续评估坐标映射、参考核验与拒绝记录。本轮没有迁移执行器。
- [遗传检测结果的局限](https://medlineplus.gov/genetics/understanding/dtcgenetictesting/dtcresults/) 用于研究预览的说明。未上传任何基因文件。

## 依赖复核

移植 Dependabot #20 和 #21 的锁文件更新，cookie 0.18.4、zip 9.10.1。原 #21 在 CI 编译失败，原因是新版 zip 的条目名称读取可能返回错误。现遇到不可读名称直接拒绝解压。工作区声明的 Rust 下限同步到 1.89，实际测试用更新的 stable，并未验证最低工具链。glib 0.18.5 由 Tauri 的 Linux GTK 3 依赖链引入，未强行替换为 ABI/API 不兼容的系列。待上游依赖升级后复核。

## 版本库、转换恢复与本地证据 · 2026-12-26

前序 #24 在 d2b9ecb 合并，主分支 CI、CodeQL 和 Packages 成功。四条 zip / cookie 告警已消失。glib 告警的范围见 [安全说明](SECURITY.md)。新功能尚未发布，入口与操作示例见[用户指南](USER_GUIDE.md#离线版本与恢复)。

| 项目 | 已验证 | 限制 |
|---|---|---|
| [参考版本库](media/incremental/version-library.png) | 对照两个完整字典。单元测试覆盖缺项、M5 冲突、别名、重复序列和大小写。合成 SAM 的 85 条记录在浏览器匹配 assembly19 | 不代表覆盖所有补丁、decoy、HLA 或发布渠道。已登记文件展示的是登记时的头信息 |
| [断点转换](media/incremental/checkpoint.png) | Windows x64、WSL x64 实际 samtools 双向转换，含未定位读段共 1,201 条。模拟索引冲突、身份不符、单段校验损坏、取消与清除。独立 Windows 本地服务在第 2/3 段被终止，重启后标记中断，重试复用 1 段，输出 69 条与解码原件逐条相同，原件 SHA-256 不变 | 实验预览。仅支持坐标排序的 BAM 和 CRAM。按整条序列分组，重新校验时仍须全量读取。未做 30× 全量测试、系统断电或 NAS 文件锁验证。硬中断可能遗留临时文件 |
| [ClinVar](media/incremental/clinvar.png) · [窄屏](media/incremental/clinvar-mobile.png) | Windows 离线服务，NCBI GRCh38 2026-12-21，4,628,437 条。来源文件 202,509,693 字节，发布方 MD5 cda874a91e880fcf3e1eb70f103a2fd6，SHA-256 f87c25d84d3dbad0ff6e90df7e4b8bba0e11b5a145cdbdd824743689e8f2d1e3。SQLite 索引 640,262,144 字节。验证已知 ID、ALT 不匹配、版本冲突返回 422、清空旧结果和移除索引。浏览器未观察到外部请求 | 研究预览。GRCh37 用合成数据。仅查询原始坐标及碱基，此阶段仅手动查询，不输出个人结论。建库可取消，不能续建 |
| 回归 | Windows 102 项、WSL Linux 109 项、Web 12 项通过。Rust fmt 和 Clippy、Web 类型和生产构建通过 | 未验证 Windows 安装包、fnOS x86/ARM64 或 Docker 实机 |

序列字典取自 Broad 公共参考桶的 [assembly19 v0](https://storage.googleapis.com/gcp-public-data--broad-references/hg19/v0/Homo_sapiens_assembly19.dict) 和 [assembly38 v0](https://storage.googleapis.com/gcp-public-data--broad-references/hg38/v0/Homo_sapiens_assembly38.dict)。原始 SHA-256 和 URL 见两个 TSV 首行。复核时按原始 @SQ 顺序仅提取 SN、LN、M5 三列。下载到的 [1000 Genomes S3 字典](https://1000genomes.s3.amazonaws.com/technical/reference/GRCh38_reference_genome/GRCh38_full_analysis_set_plus_decoy_hla.dict) 与 assembly38 三列集合相同，不据此推断发布渠道。

[NCBI ClinVar 下载说明](https://www.ncbi.nlm.nih.gov/clinvar/docs/ftp_primer/)及[公开 VCF 目录](https://ftp.ncbi.nlm.nih.gov/pub/clinvar/vcf_GRCh38/)。latest 文件会更新，导入时务必匹配同一发布批次的校验码。仓库不分发 VCF 或建好的 SQLite。

## 个人 VCF 批量注释与一键更新 · 2026-12-26

#26 已合并到 5d811a1，主分支 CI、CodeQL 和 Packages 已通过。以下功能为后续研究预览。详见[操作步骤和字段说明](USER_GUIDE.md#批量注释个人-vcf)。

| 操作 | 已验证 | 边界 |
|---|---|---|
| [下载更新](media/incremental/clinvar-update.png) · [离线](media/incremental/clinvar-offline.png) | Windows 本地服务从 NCBI 下载上述 GRCh38 完整快照，核对 MD5、SHA-256、日期、坐标版本并建立 4,628,437 条索引。再次提交返回已是最新。GRCh37 在下载中取消，无数据库和临时文件残留。离线更新请求返回 403 | 仅主动更新。发布方 MD5 用于传输校验，SHA-256 在本地计算。发布目录布局或校验格式变化会停止更新。失败不续传 |
| [批量注释](media/incremental/clinvar-batch.png) · [窄屏](media/incremental/clinvar-mobile-batch.png) | Chrome 1440 和 390 像素宽度下，使用合成 VCF 和真实 GRCh38 索引离线运行。两个 ALT 命中一个，ID 3385321，原 GT 为 0/2 并保留。页面未产生外部请求。合成 GRCh37 测试覆盖多 ALT、冲突、未命中、符号变异、版本冲突、重复注释、损坏输入、目录边界和拒绝覆盖。WSL 用 BCFtools 读回 GT 及状态。Windows 本地服务另测合成 20 万行、40 万 ALT。写入中取消后临时文件清理，重新执行全部完成，20 万个 GT 字段及输入 SHA-256 核对通过 | 每次一个文件，全文件扫描。仅精确匹配，不判断携带、致病风险或健康状况。拒绝缺少结束标记的 BGZF，普通 gzip 不要求 BGZF 标记。未做个人全量 30× 压力测试 |
| 平台 | Windows x64 共 105 项，WSL Linux x64 共 112 项，Web 14 项。格式、Clippy、前端类型检查和构建通过 | 未做安装版、fnOS、ARM64、Docker 实机或系统级断网验证 |
