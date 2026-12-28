<p align="center"><img src="apps/desktop/src-tauri/icons/128x128.png" width="96" alt="GenomeDock"></p>

<h1 align="center">GenomeDock</h1>

<p align="center"><b>以热爱，改写生命的边界</b><br><i>Built for love, to redraw the limits of life.</i></p>

<p align="center">
开源、隐私优先的个人基因组数据工具 · Open-source, privacy-first personal genome toolkit
</p>

<p align="center">
  <a href="https://github.com/Viper-Boss/GenomeDock/actions/workflows/ci.yml"><img src="https://github.com/Viper-Boss/GenomeDock/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/Viper-Boss/GenomeDock/releases"><img src="https://img.shields.io/github/v/release/Viper-Boss/GenomeDock?include_prereleases&label=release" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-blue" alt="AGPL-3.0"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20fnOS%20%7C%20Docker-555" alt="Platforms">
</p>

<p align="center">
  <a href="docs/media/genomedock-film.mp4"><img src="docs/media/teaser.webp" width="800" alt="GenomeDock film teaser"></a><br>
  <a href="docs/media/genomedock-film.mp4"><b>▶ 观看 66 秒宣传片《生命之书》/ Watch the 66-second film</b></a>
</p>

---

拿到了 30× 全基因组测序的 CRAM / BAM / VCF，却不会用命令行？

GenomeDock 把 **Samtools / HTSlib** 这些专业工具做成了一个图形界面：登记文件、自动识别需要的参考基因组、
下载并按 MD5 校验、一键把 CRAM 解压成 BAM / FASTQ、建索引、做统计——**个人基因组数据只在你自己的电脑或 NAS 上处理，
从不上传**。开源、免费、没有广告。

> ⚠️ 本软件仅用于个人数据管理与格式处理，**不提供任何医疗诊断或建议**。

## 截图

<table>
  <tr>
    <td width="50%"><img src="docs/media/screenshot-dashboard.webp" alt="首页"><p align="center">首页 · 深色主题</p></td>
    <td width="50%"><img src="docs/media/screenshot-dashboard-light.webp" alt="首页浅色"><p align="center">首页 · 浅色主题</p></td>
  </tr>
  <tr>
    <td><img src="docs/media/screenshot-files.webp" alt="基因组文件"><p align="center">基因组文件：只登记路径，不复制、不修改原始数据</p></td>
    <td><img src="docs/media/screenshot-convert.webp" alt="格式转换"><p align="center">格式转换：CRAM ↔ BAM、提取 FASTQ、VCF → BGZF、建索引</p></td>
  </tr>
  <tr>
    <td><img src="docs/media/screenshot-references.webp" alt="参考基因组"><p align="center">参考基因组：按每条序列的 MD5 精确匹配</p></td>
    <td><img src="docs/media/screenshot-jobs.webp" alt="任务中心"><p align="center">任务中心：进度、时间线、结果与命令记录</p></td>
  </tr>
  <tr>
    <td><img src="docs/media/screenshot-downloads.webp" alt="下载管理"><p align="center">下载管理：aria2 引擎，BT + 官方 Web Seed</p></td>
    <td><img src="docs/media/screenshot-dashboard-en.webp" alt="English UI"><p align="center">English UI</p></td>
  </tr>
</table>

## 基因组影室 · 实验预览

从「分析与探索 → 基因组影室」打开 3D 示意图，也可从已完成的全基因组质控报告进入。查看平均深度、VCF 记录密度和收藏标记，选定区间后进入本地 IGV。可对比同一参考的两份质控报告并导出差异表。切换到「DNA 艺术画」即可离线制作壁纸、定格画面或保存草稿。默认使用合成图案，无需导入个人文件。[操作指南](docs/USER_GUIDE.md#基因组影室) · [验证范围](docs/INCREMENTAL.md#基因组影室)

| 3D 染色体示意 | DNA 艺术画 |
| --- | --- |
| ![GRCh38 主序列示意](docs/media/incremental/chromosomes44.png) | ![合成双螺旋壁纸](docs/media/incremental/artwork44.png) |

## 本地工作台

新版工作台按导入、参考核对、转换与分析引导新用户，已登记文件则显示下一步建议。按 Ctrl+K 搜索本地文件、最近任务及功能。支持浅色、深色和窄屏。[界面与验证记录](docs/INCREMENTAL.md#工作台与研究工具更新)

| 浅色 | 深色 |
| --- | --- |
| ![新工作台](docs/media/incremental/day41.png) | ![夜间工作台](docs/media/incremental/night41.png) |

[变异工作台](docs/USER_GUIDE.md#变异归一化与参考版本转换)新增实验预览。使用本地参考左对齐插缺，可选拆分多等位位点及复合替换。准备另一份参考和匹配的 chain 后，可转换 VCF 坐标并逐条复核拒绝原因。GRCh37 与 GRCh38 之间可按方向下载 Ensembl 主染色体映射。BAM / CRAM 请使用[跨参考重新比对](docs/USER_GUIDE.md#跨参考重新比对)，恢复短读段后用 Minimap2 生成新的 BAM。可选保存断点，重试时复用已校验的分段。系统按可用资源调整线程和内存预算，任务中心可对比前后比对率并导出汇总。

The VCF workbench now previews local normalization, optional allele splitting and Picard liftover with separate rejected records. Choose a local chain or explicitly fetch a pinned Ensembl GRCh37 ↔ GRCh38 primary chromosome mapping. In Convert, preview local BAM/CRAM short-read realignment with Minimap2. Both workflows require verified references. Realignment sizes workers and buffers automatically. Opt in to local checkpoints to reuse verified batches on retry and open Jobs to compare and export mapping statistics.

新增[离线参考版本库、分段恢复和 ClinVar 本地查询](docs/USER_GUIDE.md#离线版本与恢复)。坐标排序的 BAM 与 CRAM 可选择保留转换断点。工具箱的「研究预览」可按需从 NCBI 更新 ClinVar 或导入公开快照。进入[变异工作台](docs/USER_GUIDE.md#批量注释个人-vcf)可离线生成带逐位点证据的 VCF 副本，不推断个人携带情况。

Offline reference dictionaries, opt-in checkpoints for sorted BAM/CRAM and local ClinVar lookups are available for review. Download a public release on request or import it offline, then annotate a VCF copy by exact allele. No genotype interpretation.

首页选文件核对参考序列、实测深度和磁盘空间，再进入转换或质控。任务中心支持导出指标摘要。需要停止外联时，到设置 → 隐私与统计打开完全离线模式（预览）。查看[操作示例](docs/USER_GUIDE.md#本地工作台)和[平台验证记录](docs/INCREMENTAL.md)。

## 功能

| 模块 | 说明 |
|---|---|
| 基因组文件 | 登记 CRAM/BAM/SAM/VCF(.gz)/gVCF/FASTQ(.gz)/FASTA(.gz)；按魔数识别格式；读取文件头（@SQ/@RG/@PG）；只登记路径，从不复制或修改原始文件 |
| 参考基因组 | 按每条序列的 M5（MD5）精确匹配，名称相同但内容不同时**拒绝转换**；内置 NCBI / 1000 Genomes / UCSC 官方资源目录 |
| 格式转换 | CRAM→BAM、BAM→CRAM、提取 FASTQ（collate 后分 R1/R2/singleton/other）、BAM↔SAM、VCF→BGZF、BAI/CSI/CRAI/TBI/FAI 索引 |
| VCF 工作台 | 工具箱内打开；BCFtools 全文件统计、染色体/坐标/已有 rsID 查询、SNP/Indel、PASS 和最低 QUAL 筛选，导出新的 BGZF VCF.gz 和可选 CSI 索引；全部本地处理 |
| 统计与校验 | quickcheck、flagstat、stats、覆盖度（实测深度，区别于文件名里的“标称 30×”）、SHA-256 |
| 下载管理 | aria2 引擎：HTTPS/FTP/磁力/种子；**BT + 官方 Web Seed**：用的人越多越快，没人做种时自动走官方源；每日 BT 上传配额；可选交给已安装的迅雷 |
| 资源监控 | 类似任务管理器的 CPU / 内存 / 磁盘读写实时曲线与任务进程表，**只在任务运行时出现**，结束后自动隐藏 |
| 使用人数统计 | 选择参加后显示 24 小时 / 30 天 / 90 天 NKN 订阅地址数及更新时间。完全离线时关闭统计 |
| 界面 | 浅色 / 深色主题，简体中文 / English，桌面与手机浏览器自适应 |

## 下载安装

**升级到 v0.1.5 前**，请等正在运行的任务完成，退出旧版或停止原服务，再启动新版。同一数据目录只允许一个新版服务运行。

在 [Releases](https://github.com/Viper-Boss/GenomeDock/releases) 页面下载：

- **Windows 10/11 x64**：`GenomeDock_<版本>_x64-setup.exe`。安装包已内置 BCFtools、samtools、bgzip、tabix、Minimap2 和 aria2，无需安装 Rust/Python/WSL。
- **飞牛 fnOS**：x86 机器用 `genomedock_<版本>_x86.fpk`，ARM64 机器用 `genomedock_<版本>_arm.fpk`。在「应用中心 → 手动安装」上传，安装向导中设置管理员账号，之后在桌面图标或 `http://<NAS地址>:17878` 打开。
- **Docker**：`docker compose -f packaging/docker/compose.yaml up -d`，然后访问 `http://<主机>:17878`。

详细说明见 [用户指南](docs/USER_GUIDE.md)。

## 隐私与安全

- 基因数据、文件名、路径从不上传；BT 只用于公开参考数据，私人文件永不做种。
- NKN 签到由用户选择开启。下载引擎运行时也可能产生网络流量。完全离线模式会停用两者。
- 对话模式的外部模型功能默认关闭。主动测试连接或确认发送后，选定的服务会收到固定标签与必要的模型配置。完全离线模式阻止这些请求。
- 完整说明见 [隐私政策](docs/PRIVACY.md)。
- 桌面版 API 只监听 `127.0.0.1` 且需要随机令牌；NAS 版必须登录（Argon2id 密码、HttpOnly Cookie、CSRF 防护、登录限速）。
- 所有外部工具以参数数组调用（不经过 shell），输出先写 `.part` 临时文件，校验通过后才原子改名，取消/失败只清理本任务的临时文件。
- 详见 [SECURITY.md](docs/SECURITY.md)。

## 路线图

从读懂一份基因组开始，一步一步，走向生命更远的地方。

| | 阶段 | 状态 |
|---|---|---|
| 01 | **基因数据工作台**：CRAM / BAM / VCF 的转换、索引与校验，开源免费，数据不出本机 | ✅ 已完成 |
| 02 | **从基因看见容貌**：以 AI 解读基因组，重建可能的面容轮廓 | 下一步 |
| 03 | **遗传风险预警**：在疾病到来之前读懂它 | 规划中 |
| 04 | **个体化人造血液**：以自己的细胞培育血液，手术不再等待血源 | 远景 |
| 05 | **体外器官再生**：在实验室中用自己的细胞培育器官，无需等待捐献，不伤害任何生命 | 远景 |
| 06 | **身体焕新**：当身体老去，心智依然年轻 | 远景 |
| 07 | **超越寿命的边界** | 远景 |
| 08 | **飞向星辰大海** | 远景 |

> 路线图越往后越遥远：每一步都需要科学突破，并经过严格的伦理审查与法律许可。它是我们的方向，而非承诺——但每一段伟大的旅程，都始于第一步。
> 近期的开发计划见 [docs/PLAN.md](docs/PLAN.md)。

## 赞助

这个项目没有公司，没有融资，只有无数个下班之后的深夜。如今的软件由人与 AI 协作完成，而每一次思考都有成本——
**一次公交车的车费，两块钱**，就会化作下一段算力、下一个功能。

<table>
  <tr>
    <td align="center"><img src="docs/media/alipay.png" width="220" alt="支付宝"><br><b>支付宝</b></td>
    <td align="center"><img src="docs/media/wechat.png" width="220" alt="微信支付"><br><b>微信支付</b></td>
  </tr>
</table>

- 付款时在备注里留下邮箱或微信号，新功能内测时你将第一批收到邀请。
- 赞助不是购买：GenomeDock 始终开源免费。软件左侧的「赞助作者」页面有完整的故事。

### 区块链赞助 / Crypto

面向全球的支持者，无需银行账户。/ For supporters anywhere in the world.

<table>
  <tr>
    <td align="center"><img src="docs/media/crypto-usdt-trc20.png" width="170" alt="USDT TRC20"><br><b>USDT · TRC20 (Tron)</b></td>
    <td align="center"><img src="docs/media/crypto-btc.png" width="170" alt="BTC"><br><b>BTC · Bitcoin</b></td>
    <td align="center"><img src="docs/media/crypto-eth.png" width="170" alt="ETH"><br><b>ETH · Ethereum</b></td>
    <td align="center"><img src="docs/media/crypto-sol.png" width="170" alt="SOL"><br><b>SOL · Solana</b></td>
  </tr>
</table>

| 币种 / Coin | 网络 / Network | 地址 / Address |
|---|---|---|
| USDT | TRC20 (Tron) | `TEwbANy1Mo3DFdT6CMphgjU511LzbCoQsm` |
| BTC | Bitcoin | `bc1q8m5fp9jgmve8sjva2cfdwhs3pc65723nezrc3v` |
| ETH | Ethereum | `0x9d955292BD72904fB5D5D9A147250A625f80c6E5` |
| SOL | Solana | `24BL4HqrJUdDzg6fu3yk4Qi5oh6utRUWEQitpCa5HgwS` |

> ⚠️ 请用与地址对应的网络转账：USDT 只支持 **TRC20（Tron）**，ETH 只支持**以太坊主网**。转错网络的资产无法找回。
> Send on the matching network only — funds sent on the wrong network cannot be recovered.

<p align="center"><img src="docs/media/screenshot-sponsor.webp" width="800" alt="赞助页面"></p>

## 宣传片

[`docs/media/genomedock-film.mp4`](docs/media/genomedock-film.mp4)：66 秒，1920×1080，中英双语字幕，原创配乐。

用 [Remotion](https://www.remotion.dev/) 以代码制作，源码在 [`promo/`](promo/)：粒子双螺旋、测序成本计数器、
路线图环绕的细胞、群星连成的双螺旋星座都是实时计算绘制的；配乐由 [`promo/music/score.py`](promo/music/score.py)
从零合成（F 小调、112.5 BPM，每小节正好 64 帧，所有转场都卡在小节线上），没有使用任何采样或版权音乐。

```bash
cd promo && pnpm install && pnpm render   # → promo/out/genomedock-film.mp4
```

## 从源码构建

需要 Rust (stable)、Node.js 22 + pnpm 10；运行时需要 samtools/bgzip/tabix/aria2（`packaging/engines/` 提供固定版本与 SHA-256 的构建脚本）。

```bash
pnpm -C apps/web install && pnpm -C apps/web build   # 前端
cargo test                                            # 单元 + 集成测试（有 samtools/aria2 时跑真实引擎）
cargo run -p genomedock-server -- serve --root /path/to/genomes   # NAS/服务器模式，http://localhost:17878
pnpm -C apps/desktop install && pnpm -C apps/desktop tauri build  # 桌面安装包
# fnOS / Windows / Docker 打包步骤见 docs/PACKAGING.md
```

| 目录 | 内容 |
|---|---|
| `crates/` | Rust 核心：格式识别、参考匹配、任务调度、下载（aria2）、NKN 统计、HTTP API |
| `apps/web/` | Vue 3 前端（中英文、深浅色主题） |
| `apps/desktop/` | Tauri 桌面壳与 Windows 安装包 |
| `apps/server/` | NAS / Docker 服务端 |
| `packaging/` | fnOS fpk、Docker、引擎构建、SignPath 签名配置 |
| `promo/` | 宣传片工程（Remotion）与配乐合成脚本 |
| `docs/` | 用户指南、隐私政策、安全、架构决策、API、打包说明 |

架构与决策见 [docs/ADR-001.md](docs/ADR-001.md)，接口见 [docs/API.md](docs/API.md)。

## AI 接管模式 / AI autopilot · 实验预览

默认打开原工作台。点顶部的「AI 接管模式」，再用一句话安排本地任务，例如「把双端 FASTQ 压缩为 CRAM，再做综合质控，画图出 PDF」。选文件、参考和输出位置，分别确认归档和质控。下载前可以直接核对图表和报告。

**不附带 API 密钥。** [本地指令](docs/USER_GUIDE.md#ai-接管模式)无需联网或模型。需要模型建议时，去「系统设置 → AI 与 API」，或点对话页的「设置自己的 API」。可选 OpenAI、DeepSeek、Ollama 或自填兼容地址。每次先核对固定标签，原话、文件、参考和结果留在本机或自管 NAS。见[隐私说明](docs/PRIVACY.md#对话与自填-api)和[验证范围](docs/INCREMENTAL.md#对话与自填-api)。

| [对话首页](docs/media/incremental/assistant-home.png) | [同一次质控的图表](docs/media/incremental/assistant-followup.png) |
| --- | --- |
| ![深色对话首页](docs/media/incremental/assistant-dark.png) | ![合成数据的覆盖与深度](docs/media/incremental/assistant-followup.png) |

Manual mode remains the default. The [chat preview](docs/USER_GUIDE.md#ai-接管模式) recognizes a limited set of English and Chinese tasks locally. No API key is bundled. Bring your own key to check action labels or ask for a short list of next steps. A model never receives your files, results or chat text. You choose the input, confirm each job and save the report yourself.

## 测序归档 / Sequencing archives

在「格式转换」中按[交付文件类型](docs/USER_GUIDE.md#测序归档与参考压缩)选择操作。先检查输出位置和空间，确认后才会创建任务。

| 拿到的文件 | 选择 | 参考基因组 |
|---|---|---|
| 仪器原始目录 | [仪器目录归档](docs/media/incremental/instrument-pack.png) 会预览七类支持的文件和跳过原因，在 ZIP 中保留入选文件的原始字节及相对路径 | 可选，仅记录指纹 |
| 单端或双端 FASTQ、FQ，也可带 `.gz` | [原样归档 · ZIP](docs/media/incremental/fastq-zip.png) 保留文件字节。[多组归档](docs/media/incremental/batch-plan.png) 每组一份 ZIP，每批最多 12 组 | 可选，仅记录指纹 |
| 用于浏览和质控的短读段 FASTQ | [参考压缩 · CRAM](docs/media/incremental/fastq-cram.png) 生成新比对及 CRAI 索引 | 必选。可[导入并校验本地 FASTA](docs/media/incremental/reference-choice.png)，再点「使用这份参考」 |

请保留原始目录、FASTQ 和准确的 FASTA。ZIP 未加密，已有压缩的文件可能不会变小。CRAM 会重排读段并丢弃 FASTQ 头部注释。任务中心可[复查副本](docs/media/incremental/archive-verify.png)或[核对解包文件](docs/USER_GUIDE.md#核对解包文件)。[换机前先导出校验记录](docs/USER_GUIDE.md#换机或重装后用清单复查)，在新设备复查 ZIP 后还能[核对已解出的文件](docs/media/incremental/transfer-folder.png)。

Use **Convert** to archive supported instrument files or FASTQ groups, or to align short reads locally and create a CRAM and CRAI. A ZIP stores the selected bytes and an optional reference fingerprint. It omits unsupported files, including run metadata. CRAM needs the exact verified FASTA, reorders reads and drops header comments. Keep the original data and reference privately. Export trusted checksums and recovery records separately to verify backups in a new workspace.


## 我的基因组 / My genome

拿到测序文件后，可先[导入交付方的 SHA-256 清单](docs/USER_GUIDE.md#批量核对并打包)，按原因筛选问题或[直接定位清单原行](docs/USER_GUIDE.md#查找清单问题行)。[预览读取量和顺序](docs/media/incremental/delivery-review-zh-CN-1280.png)后逐份核对，遇到不一致会停下。收到更正清单时，先记录当前状态，再[按文件编号对照前后结果](docs/USER_GUIDE.md#对照更正后的清单)。可[保存交付核对单](docs/USER_GUIDE.md#保存交付核对单)，按状态筛选预览、定位文件并离线打印全部记录。已核对的 R1 和 R2 可以一起带入打包页，由你确认原样 ZIP 或选择已验证参考生成 CRAM。

在[个人工作台](docs/USER_GUIDE.md#我的基因组)核对测序交付清单、查看授权档案的位点证据，并对比两份本地 ClinVar 快照。缺失与未匹配单独显示。还可检查局部低覆盖区间、批量复查收藏的变异和查看工作区年度回顾。个人数据示例均为合成。

[Review a supplier’s checksum list](docs/USER_GUIDE.md#批量核对并打包) locally. [Filter issues by reason or find a line](docs/media/incremental/delivery-lookup-en-1280.png), then confirm each batch before reading the files. [Compare a corrected list](docs/media/incremental/delivery-compare-en-1280.png), filter the [numbered preview](docs/media/incremental/delivery-report-en-1280.png), jump to a file and print the full summary offline. After the [batch preview](docs/media/incremental/delivery-review-en-1280-dark.png), a verified FASTQ pair can open together in the ZIP or CRAM packing form. You can also [review a locus](docs/media/incremental/personal-locus.png), [compare local ClinVar snapshots](docs/media/incremental/personal-changes.png), inspect coverage gaps, recheck favorites and [review workspace activity](docs/media/incremental/personal-year.png). Research preview only.

## 全基因组质控与浏览 / Genome workspace

实验预览。从首页「全基因组质控」或侧栏「可视化浏览」进入[基因组工作台](docs/USER_GUIDE.md#基因组工作台)。对本地 BAM / CRAM 检查结构、补建索引、汇总读段与逐染色体覆盖，点选染色体可在离线 IGV.js 窗口查看读段和兼容的变异。需要更换参考时，先预览资源预算，再单独确认重新比对。

Development preview. Run local alignment QC, inspect the depth distribution and per-sequence coverage, or open a bounded [IGV.js](https://github.com/igvteam/igv.js) window with an optional compatible VCF. Realignment requires separate confirmation. See the [test matrix and screenshots](docs/INCREMENTAL.md).

## Code signing

Windows 安装包目前**未做代码签名**。首次运行时 Windows SmartScreen 可能提示
“Windows 已保护你的电脑”，点“更多信息 → 仍要运行”即可；个别杀毒软件可能误报。
每个安装包都附带 `.sha256` 文件，可以用 PowerShell 核对：
`Get-FileHash .\GenomeDock_<版本>_x64-setup.exe -Algorithm SHA256`。
所有安装包都由本仓库公开的 [GitHub Actions 工作流](.github/workflows/packages.yml) 从源码构建。

The Windows installer is currently **not code-signed**. Windows SmartScreen may warn on first run
(“More info → Run anyway”). Verify downloads with the attached `.sha256` files. All packages are built
from source by the public [GitHub Actions workflow](.github/workflows/packages.yml).

隐私 / Privacy: This program will not transfer any information to other networked systems unless
specifically requested by the user or the person installing or operating it — **except** the anonymous
usage statistics described in the [privacy policy](docs/PRIVACY.md), which are shown during installation
and can be turned off there or at any time in Settings. 见 [隐私政策](docs/PRIVACY.md)。

## English

GenomeDock turns Samtools / HTSlib into a desktop and NAS app for your own genome data: register CRAM / BAM / VCF files
(paths only, originals are never copied or changed), match the exact reference genome by per-sequence MD5, download
references over HTTPS or BitTorrent with official web seeds, convert CRAM → BAM / FASTQ, build indexes and compute
statistics — **everything runs on your own computer or NAS**. Windows installer, fnOS packages (x86 / ARM64) and Docker
are available on the [Releases](https://github.com/Viper-Boss/GenomeDock/releases) page. The UI is available in English
(switch in the top bar). Version 0.1.5 adds local task chat, sequencing archives and verification, a personal workspace and Genome Studio. The manual workspace stays the default. Close older versions before upgrading. See the [privacy policy](docs/PRIVACY.md).

<p align="center"><img src="docs/media/screenshot-sponsor-en.webp" width="800" alt="Sponsor page"></p>

## 许可 / License

Copyright (C) 2026 Viper-Boss and GenomeDock contributors.

本项目以 **GNU AGPL-3.0-only** 发布（见 [LICENSE](LICENSE)）：你可以自由使用、修改和分发；分发修改版，
或把修改版通过网络提供给他人使用时，必须以同样的许可公开完整源代码。第三方组件见
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

### 基因注释与证据浏览

实验预览，可通过[操作指南](docs/USER_GUIDE.md#本地基因注释与证据浏览)导入本地 GTF，按基因名或 ID 定位并查看转录本与外显子。浏览器支持按区间和等位基因查本地 ClinVar，也可在工具箱独立浏览数据库。质控报告可导出 PDF、独立 HTML 和 JSON。

Search local GTF annotations, inspect transcripts and exons in IGV.js, browse a local ClinVar snapshot and export QC to PDF or offline HTML. Research preview. No genotype or clinical interpretation.

### 染色体概览与个人变异汇总

在[个人变异档案](docs/USER_GUIDE.md#个人变异档案与收藏)中分样本筛选变异、收藏基因和编写本地笔记。质控概览新增交互式环形图。[个人位点分析](docs/USER_GUIDE.md#个人遗传特征位点)涵盖 ABO、发色、瞳色、发质、耳垢类型、成年乳糖酶活性、身高、肤色和酒精代谢。可单独授权[研究估计](docs/TRAIT_MODELS.md)，或从一个已授权档案生成九项综合 PDF，合计 24 个不同位点。可查看[四位点身高差值与三位点皮肤明度](docs/POLYGENIC.md)。另有[东亚身高多基因研究评分](docs/HEIGHT_PGS.md)，支持 GRCh37 的 955,806 个非零权重位点和 GRCh38 的独立 251 位点模型。缺少合格分型时仅显示覆盖和范围，不换算厘米。完整评分可用[经授权的实测汇总表进行本地成年身高校准](docs/HEIGHT_PGS.md#本地成年身高校准)，未内置人口换算系数。瞳色提供 EUREYE 欧洲队列对照和[中国实测研究与本地校准工具](docs/IRIS_CN.md)，尚无内置中国实测校准曲线。[亲子比对](docs/USER_GUIDE.md#亲子比对与本地-pdf)支持双人或三人统计和本地 PDF。可选用[人群频率库](docs/USER_GUIDE.md#亲权指数与频率库)查看逐位点亲权指数。GD21 和 GD22 提供累计指数，GD110 另列预选 GD22 子集的累计指数，不累乘全部 110 项。可查询[26 个队列的真实分相汇总](docs/PHASED.md)，使用四项计数均为正的位点对研究[双位点连锁与重组](docs/FREQUENCIES.md#双位点连锁研究)，或在有图谱和完整授权资料时，选择严格模式或仅限内置表的[零计数敏感性分析](docs/PHASED.md#零计数敏感性分析)，使用[GD110 全面板联合模型](docs/FREQUENCIES.md#gd110-全面板联合模型)分析 88 组相邻位点。均为研究预览，不能确认或排除亲子关系，不能用于医疗或司法鉴定。

Research preview. Explore indexed variants by profile, keep local notes, inspect chromosome rings and learn about inherited traits. Consent-gated pair and trio summaries support PDF export. No parentage determination or personal trait prediction.

从「一键分析与质控」展开[染色体概览](docs/USER_GUIDE.md#染色体概览与个人变异汇总)，查看平均深度、覆盖广度和可选 VCF 记录密度，按需扫描局部低覆盖区。进入浏览器后，可为匹配的参考一键安装经校验的 GENCODE 推荐版。搜索基因可查看转录本，选择单样本 VCF 后可按完整基因跨度汇总符合条件的变异。仅供研究。

Development preview. Install pinned GENCODE CHR annotations, inspect gene details and summarize single-sample VCF calls locally. Open the chromosome map from a completed QC report to scan local windows. [Synthetic examples and limitations](docs/INCREMENTAL.md).
