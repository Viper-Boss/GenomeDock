# 增量开发验证记录

## v0.1.8 转换完整性、VCF 过滤与首次设置

基于 `0064825`。前后端须配套升级。以下结果来自 Windows x64 本地工作区，测试使用合成样本及公开参考片段。

| 场景 | 本地结果 | 验证边界 |
| --- | --- | --- |
| 转换 | 使用 samtools 将 BAM 截断在完整 BGZF 块之后。关闭输出快速检查时，转 CRAM、转 SAM、提取 FASTQ 均失败，未发布文件，原件未改写。正常 CRAM → BAM、BAM → SAM → BAM 及分段恢复均核对 1,201 条记录 | 只比较 11 个必填字段和顺序，解码警告也会阻止提交。提取 FASTQ 只做输入检查和原件变更检查。不能证明上游原件完整 |
| 亲缘研究预览 | 验证双人、三人、芯片与 VCF 比对的默认 PASS 策略及显式兼容模式。亲权指数拒绝兼容模式。检查中文及英文网页、PDF，窄屏至 320 像素 | 不补齐缺失的 0/0。仅变异记录的 1% 提醒阈值尚无真实队列校准。ALT 为点的参考型仍不支持 |
| 服务端与隐私 | HTTP 测试覆盖设置码、CSRF、CSP 和重复设置。单元测试覆盖换码、安全 Cookie、指定代理与重复头。Chromium 验证创建账号、跨标签退出与重新登录、离线 BAM/CRAM、芯片互比和 PDF。新安装 NKN 默认关闭 | 未验证真实反向代理、fnOS、Docker 部署或安装包升级 |
| 工程检查 | Rust 默认工作区 396 项通过，格式和 Clippy 检查通过。Web 1,163 项通过，类型和生产构建通过。Windows Tauri 编译检查通过。RustSec 快照 `a55cc7f` 无已知漏洞或已撤回版本，保留 5 项停止维护提示 | 未运行 GitHub Actions。未验证真实 30×、Windows 安装包、Linux 桌面及 fastp 实际执行 |

复核可运行 `cargo test --locked`、`pnpm -C apps/web test` 和 `cargo audit --file Cargo.lock --deny unsound`。浏览器测试入口为 `scripts/qa/session-close.mjs`、`chip-alignment.mjs` 和 `chip-review.mjs`，需先构建网页和服务器并配置本地工具。

## v0.1.7 大文件进度和芯片覆盖率

| 场景 | Windows x64 已验证 | 验证边界 |
| --- | --- | --- |
| [扫描进度](media/incremental/chip-progress.png) | 本地服务与 Chromium 跑完公开 GRCh38 chr21 上的合成 BAM、CRAM，500,005 个候选位点，500,003 个可比。实测数值估时、暂停、继续、导出和输入摘要不变 | 仅一条染色体，不能代表完整 30× 文件耗时 |
| 重启续算 | Rust 两条染色体合成用例在第一条后暂停，重启服务继续，与完整扫描一致。同大小、同时间戳的内容变化未复用，损坏断点拒绝读取 | 按染色体恢复，未测物理断电 |
| [覆盖率](media/incremental/chip-coverage.png) | 小样本 BAM 与 CRAM 均为 3/5，另有低质量 1、无记录 1。双芯片预检和导出回归通过 | 仅反映位点可比性 |

本轮使用合成样本。未验证真实个人数据、原生桌面窗口、fnOS 或 Docker 实机。复现见[本地端到端检查](../scripts/qa/README.md)。

## v0.1.7 微基因原始分型与 WGS 比对

研究预览。[准备文件与操作说明](USER_GUIDE.md#微基因与全基因组比对) · [本地复测](../scripts/qa/README.md)

| 环节 | 本地已验证 | 尚未验证或不支持 |
| --- | --- | --- |
| 预检 | 合成 WeGene、23andMe、AncestryDNA 文本，gzip、单文件 ZIP，逐行来源、版本和链方向冲突、重复、损坏压缩包、越权路径、修改后重新预检 | 当前微基因基础版各批次的真实导出，未标记的混合文件无法自动识别 |
| 芯片 + VCF | Windows x64，bcftools 1.24，离线合成单样本 BGZF VCF、CSI、FASTA。经过预检和授权，3 个可比位点各有 1 个 IBS0、IBS1、IBS2，另排除 1 个等位基因不相容的位置。缺失、重复、低质量及不匹配参考均有测试 | 不支持 gVCF 和未经确认的填充数据 |
| 芯片 + BAM / CRAM | Windows x64，samtools 与 bcftools 1.24，真实本地服务和 Chrome，公开 GRCh38 chr21 与合成读段。6 行芯片排除 1 行推算、1 个无覆盖目标和 1 个低深度目标，剩下的 3 个各为 IBS0、IBS1、IBS2。两种格式均通过 PDF、清空、原件及索引 SHA-256 和浏览器外部请求检查。另以小参考测试参考冲突、重复读段、低质量、过期索引与读组混用 | 只在合成样本部分位点构造 30 条读段，未验证整份真实 30× WGS、全基因组耗时、真实家庭样本或厂商各批次兼容性 |
| 芯片 + 芯片 | Chrome 与本地服务断网模式。合成 660001 行文本和 660000 行 gzip，495000 个可比位点，三类各 165000。检查监护授权、可选特征位点、PDF、清空、原件 SHA-256，浏览器外部请求为零 | 不自动推断身份或来源，不把芯片送入个人预测模型 |
| 界面 | 模拟响应检查中英文、320、375、910、1152 像素布局和单页 PDF。Web 类型检查、1154 项测试及生产构建通过。Rust fmt、Clippy、390 项测试通过 | 未做 fnOS 或容器实机验收，未验证跨平台的真实亲子样本 |

## v0.1.6 质控、下载与诊断验证

| 范围 | 已验证 | 仍需单独验收 |
| --- | --- | --- |
| 公开参考 | [4 份压缩包](BT_DISTRIBUTION.md)核对发布方 MD5、固定 SHA-256，重新生成相同的种子元数据。下载界面默认 HTTPS | 公网节点可用性、各地区网络速度。其余无可靠校验值的条目未启用此路径 |
| 下载保护 | 真实 aria2 1.37.0、回环 HTTP、合成种子，检查临界额度、手动暂停、重启、跨日及拒绝旧 HTTP 记录恢复为 BT。Windows 脚本仅检查语法、预览和模拟策略 | 操作系统策略和真实带宽效果未实测。[应用配额](DOWNLOAD_LIMITS.md)存在采样误差 |
| 区间与报告 | Chrome、真实 IGV.js 和模拟本地接口，使用合成 BAM 检查单碱基、长区间末页、切换清空、浮点端点回归。见[操作与截图](USER_GUIDE.md#质控区间标记与诊断包) | 全基因组索引内存和真实 30× 负载 |
| 本地诊断 | 临时服务与 Chrome，窄屏和桌面逐字比较两档预览与 JSON。文档截图使用模拟状态 | 各系统 WebView 下载目录与文件权限 |
| 合成转换 | [32,768 对读段](../scripts/qa/SYNTHETIC_THROUGHPUT.md)，校验 BAM、BAI、双端 FASTQ 和输入摘要 | 真实 30× 运行时间、峰值内存与空间待测 |

本轮未在实体 fnOS x86 或 ARM 设备安装。构建、模拟界面和独立本地进程的结果分别记录，不能据此推断设备表现。

## 文件库验收

2026-12-29，开发版。使用 Windows 本地服务、临时数据库和合成文件。未连接个人数据目录。没有新增数据库表、外部请求或定时扫描。

| 场景 | 验收结果 |
|---|---|
| 文件库体检 | 51 份登记跨两页。已存摘要一致的文件和同大小候选分组正确。取消、末页移除登记、登记变化后旧结果失效均通过。10,001 份登记的服务测试验证拒绝部分结果。 |
| 双文件对比 | 搜索间保留选择，同名登记分开。预览取消不创建任务。确认后实际串行校验两份，停止后续只完成第一份。大小、修改时间均不变的内容替换触发冲突，恢复原件并复算成功后解除。连续断线用前端模拟事件验证。 |
| 任务履历 | 用成对 FASTQ 的 ZIP 任务和 SAM 转 BAM 检查主输入、第二输入、登记输出、分页与任务跳转。移除登记后旧详情失效。 |
| 界面和权限 | Chrome 中英文、浅深色、320 至 1280 像素布局及键盘操作。服务端核对会话、CSRF、目录授权和响应缓存控制。 |

复现命令见 [本地端到端检查](../scripts/qa/README.md)，操作和截图见 [文件库体检与对比](USER_GUIDE.md#文件库体检与对比)。本轮未验证 Windows 安装版的原生窗口、fnOS 或 Docker 实机、真实大文件吞吐和物理掉线。体检只读取元数据，不能检测所有等长、同修改时间的替换，需主动复算。

## v0.1.5 整合验证

- Windows 本地服务与隔离 Chrome 使用合成工作区，在完全离线模式下通过键盘往返基因组影室和对话页。核对暂停画面、草稿、撤销与重做、内存中的 JSON 恢复。
- 验证相同数据目录的跨进程互斥、不同目录独立运行、退出后重启与排队任务恢复。旧版不参与锁定，升级前需退出。
- 以下各节记录各阶段当时的版本、测试和限制。实际发布情况见 [Releases](https://github.com/Viper-Boss/GenomeDock/releases)。

## 对话与自填 API

v0.1.5 实验预览。默认打开手动页，未附带模型密钥。[操作说明](USER_GUIDE.md#ai-接管模式) · [请求约束](API.md#对话规划与推荐) · [复测脚本](../scripts/qa/README.md)

| 功能 | 已验证 | 边界 |
|---|---|---|
| 进入与返回 | Windows 上的本机服务和隔离 Chrome。检查 320–1440 px、键盘、焦点、滚动位置、手动草稿、[浅色](media/incremental/assistant-home.png)、[深色](media/incremental/assistant-dark.png)、减少动效及[系统设置入口](media/incremental/assistant-entry.png) | WebView2 原生窗口、fnOS 双架构和 Docker 未验收 |
| 密钥与连接 | OpenAI、DeepSeek、Ollama、[自定义 API](media/incremental/assistant-custom.png) 的配置、主动测试、取消、超时、错误脱敏、退出和离线清理。服务端测试鉴权、请求上限、地址与响应校验 | 浏览器拦截模拟服务，Rust 使用合成响应。未用真实凭据、外部模型、在线 DNS 或计费账户 |
| 下一步建议 | 五组固定目标菜单、选择后本机操作、未批准标签和附加字段被拒绝 | 只复核标签和推荐候选操作，不分析原话或个人数据 |
| 连续任务 | 合成双端 FASTQ 生成 CRAM 与 CRAI，核对输出与参考编号，再确认综合质控。覆盖 300 / 4096 bp、7.32%、0.07× 和 2 条主读段与下载的 PDF 一致。原件与产物 SHA-256 未变 | 手动选择输入、参考与输出，归档和质控各自确认。未用个人或生产规模数据 |
| 报告与追问 | 合成 BAM 覆盖 448 / 512 bp、平均深度 20.19×、132 条主读段。核对中英文质控及工作区 PDF、六档分布、[继续追问](media/incremental/assistant-followup.png)、解除关联、手动重选、过期结果与取消顺序 | [窄屏下载](media/incremental/assistant-pdf-mobile.png)在 Chrome 验证。实机保存路径和其他 PDF 阅读器仍待验收 |

本轮运行 `cargo fmt --all --check`、`cargo clippy --offline --locked --all-targets -- -D warnings` 和 `cargo test --offline --locked`，356 项通过。Web 类型检查、910 项测试及生产构建通过。五项对话脚本和十项手动工作台脚本使用合成数据。另测个人工作台的本地深度、年度统计与导出，未运行依赖额外 chr21 数据的可选收藏复查。浏览器未观察到外部请求，这不等同于监测主机全部网络流量。

## 测序归档与副本复查

| 功能 | 验证范围 | 边界 |
|---|---|---|
| [首次使用](media/incremental/first-tools-zh.png) | Chrome 中英文向导、键盘回退、320 像素布局和[离线下进入归档页](media/incremental/first-offline-zh-mobile.png)。独立检查桌面默认离线选项保留已有偏好 | 桌面独立预览构建才启用 `offline-first`，一般安装包和服务端默认值未改 |
| [本机服务重连](media/incremental/desktop-onboarding.png) | 独立 Chromium 模拟桌面桥接，检查启动延迟、读取失败、服务状态错误、重连后先完成首次引导、提交后 401 不重发，以及中英文界面粘贴本机路径、取消与阻止 UNC 路径。复现旧单端误选后验证两份文件重新登记时需明确类型，核对参考路径后可隐藏，重选取消清空待导入文件 | 模拟故障，未让真实桌面服务异常退出 |
| [FASTQ ZIP](media/incremental/fastq-zip.png) | Windows 服务与 Chrome 使用合成单端和双端，检查 gzip、清单、逐字节还原、异常配对和重名保护。Rust 另测多段 gzip 与后续记录不合法 | 仅受支持的 FASTQ，每端展开上限 1 TiB，未测真实 30× WGS |
| 较大 FASTQ 与取消 | Windows 本地服务，离线模式。合成 120,000 对，合计 41,092,545 字节，R1 为 CRLF、R2 含 12 个 gzip 成员。Python 分块读回 ZIP 核对 CRC、每端字节数、SHA-256 和清单。另一次在写入时取消，未见第二份成品或临时目录，首份 ZIP 和原件未变 | 合成内容高度重复。仅验证本机归档与取消，不能据此预测真实数据压缩率或性能 |
| [多组归档](media/incremental/batch-plan.png) | 登记四份合成 FASTQ，分三组、跨目录重名、重复选择、保留空间仅计一次、提交后丢失响应再只读查询。各组原件和 ZIP 哈希已查 | 一批最多 12 组，仅支持逐组确认的 ZIP。未提交的草稿仅存于当前页面 |
| 输出目录与空间 | 全局、手选及输入文件目录的切换与显隐，改动全局设置后单组 ZIP 和 CRAM 仍按预检时目录提交。Windows、Linux 空间与未知容量测试 | 空间估算不占用磁盘，网络卷配额及写权限可能变化 |
| [参考压缩](media/incremental/fastq-cram.png) | 本地 Minimap2 2.31 和 samtools 1.24，选择不同合成参考，核对序列字典、主记录、解码后序列和质量、CRAI、原件校验值、取消和失败清理 | 短读段，需确认 Phred+33。保留原始 FASTQ 及准确参考。无断点续传 |
| [仪器目录](media/incremental/instrument-pack.png) | 合成目录含七种扩展名、同名子项、跳过项、元数据变化、硬链接和越界目录。读回 ZIP 核对每项 | 只验证归档，未解析真实仪器输出，不保证整次运行可恢复 |
| Windows 解包兼容性 | 合成中文目录、空文件、不同子目录同名、硬链接。短路径由系统 tar、PowerShell 7 和 .NET Framework 成功解包。长路径下 tar 和 PowerShell 7 还原 7 项，旧 .NET Framework 仅还原 2 项，程序识别出不一致 | 属于本机工具实测，其他版本须另测。尽量选择短路径 |
| ZIP64 大文件 | WSL 中单独检查归档模块。4,294,967,419 字节的稀疏合成文件，分别测试存储与压缩；内部 SHA-256 和 Info-ZIP 6.00 解包测试通过，另测取消和损坏 | 合成稀疏数据不能用于估计真实压缩率、吞吐或部署性能 |
| [本地参考选择](media/incremental/reference-choice.png) | 从归档表单依次导入两个同名同长度序列、内容不同的合成参考，实际核对 M5、确认替换、CRAM 字典与解码。另测无 samtools 时旧 FAI 的偏移、行宽、CRLF、长序列和末行无换行 | ZIP 可选记录参考，未验证数据与其相符 |
| ZIP 写入空间 | Windows 及 Linux 卷查询。模拟初始不足、中途下降、收尾失败、未知容量和同步后不足。WSL 独立写入器对两份 4 GiB + 123 B 的合成输入进行 DEFLATE，输出 41,503,738 和 94,100,130 B。后者跨过 64 MiB 空间复核点。分别通过内部校验、Python 流式校验和 `unzip -t` | 仅测 ZIP 写入，未实际耗尽硬盘或测试生产环境配额 |
| [任务历史](media/incremental/archive-history.png) | 通过服务端提交一个归档、102 次复查与一个普通任务。分类共 103 条，分 6 页，无重复、无遗漏。验证跨页直达、刷新和移动宽度 | 浏览器模拟窄屏，未用手机真机 |
| [复查备份](media/incremental/archive-verify.png) | ZIP、CRAM 与 CRAI 的原件和移动副本。对未授权目录、文件缺失、长度变化、等长单字节变化、取消和重试做负向测试 | 需要原任务记录。不能提供来源认证或样本归属判断 |
| [解包后复核](media/incremental/check-extracted.png) | Windows 本地服务与 Chrome 在合成单端、gzip 双端、含中文子目录的 8 个仪器文件上核对成功。分别改一个字节后均报错。另用 Node 独立重算仪器目录摘要，测试未使用解出的伪清单 | 需要已有 ZIP 任务记录，用户自行解包。只核对任务覆盖的内容，不验证物理备份独立性 |
| [换机复查](media/incremental/portable-reference.png) | 两套独立临时服务、账号和浏览器。导出清单、参考记录，再从空库复查 ZIP、CRAM、CRAI。改名的参考成功，重排换行、清单配错、索引单字节损坏均被检出。对照[成功结果](media/incremental/portable-result.png) | 同一 Windows 主机上的隔离环境，未经跨机网络传输，无法检验清单来源 |
| [新工作区解包核验](media/incremental/transfer-folder.png) | 从另一套独立环境取得 ZIP、校验清单和解包记录。单端、双端、仪器目录分别[核对成功](media/incremental/transfer-match.png)，等长单字节改动[未通过](media/incremental/transfer-mismatch.png)。Windows、WSL 验证重试、重启重放、错误来源和格式 | 依赖用户另存的可信记录。先完成本机对该 ZIP 的清单复查，随后只读解出的文件，不重读 ZIP |
| Windows 原生桌面 · 仪器目录 | 使用独立数据目录的本地构建和 WebView2，桌面引擎页显示 Minimap2 2.31-r1302 与 samtools 就绪。手动输入来源、输出路径并查空间，归档 2 个合成仪器文件，跳过 1 个文本文件。独立读取 ZIP 对照相对路径、CRC、原始字节和清单条目数 | 同代码的独立测试标识。非安装程序测试，未验证全部系统原生对话框 |
| Windows 原生桌面 · 双端 CRAM | WebView2 中粘贴两条带引号的本机 FASTQ 路径，导入并明确选用 Beta 参考，生成 CRAM 与 CRAI。任务中心复查原输出通过。另用 samtools 解码合成读段，核对 M5、名称、方向、序列与质量，按索引查询两个区间分别返回 2 和 0 条，五个输入的 SHA-256 均不变 | 双端合成输入 273 B，成品加索引 1,087 B。小样例有额外开销，未测真实压缩率。未通过系统选择框提交文件或在桌面验证浏览器下载落盘 |
| 归档中断 | Windows、WSL 的 HTTP 合成终止状态，检查未知目标、权限、索引。Windows 浏览器用错误双端输入实际触发失败后手动核对输出。未自动查询路径 | 未进行断电试验，无断点恢复和遗留目录自动清理 |
| 键盘操作 | Windows Chrome 下 FASTQ、FASTA 文件选择器的焦点、Tab 循环和 Esc 关闭，确认已选读段仍保留 | 原生系统文件选择器需另测 |

[复现方法和所需工具](../scripts/qa/README.md)。除单列项目外，开发验证使用 Windows 回环服务与 Chrome。未安装 Windows 桌面包、未在 fnOS、Docker、生产 NAS 挂载与真实测序交付环境验收。浏览器离线检查只覆盖测试流程和页面发起的请求。

## 我的基因组

| 范围 | 本地验证 | 未覆盖 |
|---|---|---|
| 文件交付 | 合成 BAM 与 VCF.gz、双文件清单、拒绝路径、快速检查、哈希相符与不符、原件哈希未变 | 大型真实交付、NAS 性能 |
| [清单核对](media/incremental/delivery-review-zh-CN-1280.png)与[问题行](media/incremental/delivery-issues-zh-CN-320.png) | 合成数据、中英文及窄屏、上限 4096 个非空行、每批 24 份、遇到不符即停。两条 SQLite 连接复核取消与完成的竞态，任务、摘要与完成事件一并提交。接口与历史遮蔽路径和清单 | 大规模 NAS 性能、操作系统级访问痕迹 |
| [问题原因筛选](media/incremental/delivery-reason-zh-CN-320-dark.png) · [原行号定位](media/incremental/delivery-lookup-zh-CN-320.png) · [English](media/incremental/delivery-lookup-en-1280.png) | 4096 个合成非空行、10 万个空行。中英文浏览器跨筛选定位到第 512 页的第 104092 行并用键盘往返，检查无请求、逐键错误输入和多行粘贴。组件检查 1 MiB 边界的第 1048576 行、手填纠错和更换清单 | 实体键盘和输入法组合、屏幕阅读器、安装版 WebView |
| 放大文字与键盘操作 | 中英文 Chromium 在 320 像素宽、根字号 32 像素时检查筛选框的四位计数完整显示。另用 Windows 本机无头 Edge 检查 128 份合成文件、100 万个空行与 4096 个问题行。6 种窗口宽度、4 档字号下定位第 1000001 行并核对布局，用方向键选原因、Tab 与 Enter 往返文件 #128 | 只测问题列表。未验证系统级缩放、触屏或屏幕阅读器 |
| [交付核对单](media/incremental/delivery-report-zh-CN-320.png) · [English](media/incremental/delivery-report-en-1280.png) | 合成清单与文件。中文窄屏、英文桌面预览和取消，部分完成及全部一致时下载 HTML，隔离离线浏览器验证 320 / 1280 像素与 A4 打印。组件测试覆盖超时、登记失效和重复行 | 安装版 WebView、NAS 实机、纸质打印。复核登记不保证文件未被替换 |
| [按状态浏览](media/incremental/delivery-filter-zh-CN-320.png) · [分页与键盘返回](media/incremental/delivery-page-en-320-dark.png) | 合成清单乱序、跨页冲突、同名歧义、缺失详情与焦点失效。中英文浏览器检查 320、375、600、768、1280 像素深色界面。问题筛选显示 2 行，核对单末页显示 1 份。筛选与返回零请求，HTML 仍有 18 份记录和 11 条问题行，原件摘要不变 | 实体手机、屏幕阅读器与大规模 NAS 清单 |
| [更正前后对照](media/incremental/delivery-compare-zh-CN-320.png) · [English](media/incremental/delivery-compare-en-1280.png) | 合成清单更正后第 2 份由不一致变为一致，第 3 份待核对。更正、筛选和键盘返回无请求。18 份分页测试同时保留三处筛选，HTML 仅含当前核对结果。组件测试覆盖手填、同名、重排、重连失效与重新选择。另在无头 Edge 用 128 份合成文件和 4096 条问题行验证旧匹配失效后置顶、16 页导航和 6 种宽度、4 档字号 | 仅在本次选择内对照状态，不比较两份清单原文。未验证安装版、NAS 实机、实体手机及屏幕阅读器 |
| 交付后归档 | 双端预选、ZIP 解压逐字节核对、[指定参考](media/incremental/delivery-cram.png)生成 CRAM 后核对 M5、读段、质量与 CRAI。撤销 R2 登记后旧链接失效 | 真实测序仪整批数据、断电后续传 |
| 证据卡 | 本地服务、真实 samtools / bcftools、自定义小参考、多等位、仅参考与缺失、撤权拒绝 | 真实人类参考与个人数据，已知版本的跨页传递用组件测试覆盖 |
| ClinVar | 两份合成快照、冲突与明确无冲突、二次确认后读取浏览器导出的 JSON | 官方全量库、桌面 WebView 下载 |
| 覆盖盲区 | 合成 BAM/CRAM、局部深度、零深度和 BED 坐标，检查无索引、参考不符与截断 | 每次最多 20,000 bp，受筛选规则和输入质量影响 |
| 收藏复查 | 公开参考上的合成 VCF 和两份合成 ClinVar 快照，复查 12 条收藏，字段变化 3 条、一致 2 条、两版未匹配 1 条、无法比较 6 条，核对打印摘要 | 仅研究预览，未测真实个人数据 |
| [年度回顾](media/incremental/personal-year.png) | 本地工作区按 UTC 汇总，按月切换、打印摘要和空年份 | 依赖现存登记与任务记录，无法追溯已移除的登记 |
| 界面 | Windows 上的 Chrome，1440、375、320 像素，浅色中文、深色英文，离线设置下页面无外部请求 | 安装器、手机及飞牛实机，操作系统级流量审计 |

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

此前未支持转换断点。现已增加可选分段恢复，见下文。VCF lift-over 另见后续实验预览。跨参考重新比对见后续实验预览。仍未支持进程原地暂停。批次冲突回滚不提供断电事务保证。

## P2 · 本地质量摘要与研究预览

WSL cargo test 通过，bcftools stats -s - 统计合成 VCF，测试确认 3 条记录和已测 0 缺失率，另有 25% 和未知值解析用例。仅在每个样本均有完整 PSC 行且分母为正时汇总，不保留样本名。Web 类型、测试和构建通过。任务中心按任务显示 samtools、fastp、SeqKit 和 bcftools 指标。未实现统一的临床质量评级。

工具箱 → 研究预览可手动旋转合成人偶、切换骨架、示意年龄和材质色。使用局部三维坐标与透视投影，无外部模型。此阶段仅完成授权预检，后续独立亲子比对入口见文末。ClinVar 支持离线索引、手动查询和按需批量注释。微基因、亲缘分析和表型推断均未接入。现有插件、任务和工作流沿用，未额外引入 FastQC、MultiQC 或 IGV.js。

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
- [Picard LiftoverVcf](https://gatk.broadinstitute.org/hc/en-us/articles/30332012241051-LiftoverVcf-Picard) 已接入后续 VCF 迁移预览，见文末。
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

## 变异归一化与参考版本转换 · 2026-12-26

#27 合并至 0237d37，主分支 CI、CodeQL、Packages 成功。[操作指南](USER_GUIDE.md#变异归一化与参考版本转换)包含准备步骤、空间和样本字段注意事项。

| 功能 | 已验证 | 限制 |
|---|---|---|
| [归一化](media/incremental/vcf-norm.png) | 合成重复区插缺左移，多 ALT 和复合替换拆分，3 条变 5 条。核对分相 GT、默认保留多 ALT、CSI 及原件不变。源 REF 不符、M5 或长度冲突、参考改动、旧注释或符号变异均被拒绝 | 实验预览。未验证所有自定义标签和复杂多样本组合 |
| [版本转换](media/incremental/vcf-lift.png) · [手机宽度](media/incremental/vcf-lift-mobile.png) | 两份合成参考及带正反链的合成映射。4 条输入中 2 条迁移（含反向互补），2 条按源坐标保留拒绝原因。另测全部拒绝、压缩 chain、方向错误、区间截断、未授权路径、JAR 校验失败及文件冲突 | 实验预览。没有验证真实全量 GRCh37 ↔ GRCh38、30× WGS 资源消耗、断电事务或系统级网络隔离。chain 结构核验不能代替来源核验 |
| 平台 | Windows x64 Rust 107 项（main 构建的 BCFtools 1.24、Temurin 21），WSL x64 114 项（BCFtools 1.22、OpenJDK 17），Web 15 项。两端均运行 Picard 3.5.0。fmt、Clippy、类型检查和构建通过 | 未做完整 Windows 安装、fnOS、Docker、ARM64 实机验证 |
| 界面 | Windows 本地服务通过工具安装 API 下载并验证 Picard，切换完全离线，Chrome 中导入合成参考后从 VCF 工作台提交两类任务、查看结果和拒绝文件入口。1440 和 390 像素宽度检查 | 未使用真实个人样本。测试期间浏览器未观察到外部请求，工具下载由本地服务主动请求 |

工具清单使用 [Broad Picard 3.5.0](https://github.com/broadinstitute/picard/releases/tag/3.5.0) 发布的 JAR 和 SHA-256。下载和迁移执行前均核对。CI 强制使用同一固定版本运行合成迁移测试，不向仓库提交二进制、个人基因组或映射文件。

## 短读段重新比对和 Ensembl 映射 · 实验预览

| 范围 | 实测 | 边界 |
|---|---|---|
| [重新比对](media/incremental/realign.png) | Windows x64 自编译 Minimap2 2.31-r1302 与 samtools 1.24、WSL x64 官方 Minimap2 和 samtools。双端 BAM 及单端 CRAM 合成样本，坐标 101 移至 171，CSI 查询返回目标读段。检查主读段数、样本、M5 及原件字节不变 | 另测同一参考、源不符、孤立端、缺质量、硬剪切、取消和输出冲突。未做真实 30×、长读段、混样或大任务中途断电验证 |
| [VCF 映射](media/incremental/ensembl.png) · [手机宽度](media/incremental/ensembl-mobile.png) | 在本地 Windows 服务经 Chromium 操作真实下载两个方向的 Ensembl 文件。离线阻止新下载、已校验缓存复用、损坏检测。两份原始文件用仓库字典测试别名、长度、方向、M5 与区间。保留主染色体映射 638 / 3258 条 chain | 这是映射链条数，不能作为变异迁移成功率。Picard 坐标转换用合成样本验证，未执行真实全量人类 FASTA 双向迁移 |
| 工程 | Windows Rust 110 项、WSL 117 项、Web 17 项、fmt、Clippy、类型检查及生产构建通过。CI 使用校验后的 Minimap2 和合成数据。构建脚本接入 Windows x64、fnOS 和 Docker 的 Minimap2 | 未安装本轮 Windows 安装包，未实测 fnOS、Docker 或 ARM64。截图使用演示参考，展示选择流程，不证明其适用于人类 GRCh 映射 |

[Ensembl 公开目录](https://ftp.ensembl.org/pub/assembly_mapping/homo_sapiens/)下两个固定文件仅按需下载。上游内容变化时阻止使用，维护者须复核后更新清单。以下是本轮下载后计算的 SHA-256。

| 文件 | 字节 | SHA-256 |
|---|---:|---|
| GRCh37_to_GRCh38.chain.gz | 285250 | 351de3cd4a01d9fcffd38881981767b697090d2eba876740891b96d5c546b100 |
| GRCh38_to_GRCh37.chain.gz | 730394 | 6bee5bfdd6defc0fb2bd388ef51819c32bbfae1d3e7a3345aa5ebbdc3dd492b1 |

## 重新比对断点、资源和报告 · 实验预览

| 范围 | 已验证 | 仍有限制 |
|---|---|---|
| 分段恢复 | Windows x64、WSL Linux x64 运行实际 samtools 和 Minimap2。合成双端 CRAM 完成首段后取消，无最终输出，手动清理成功。另测索引冲突、重启服务、拒绝过期身份、破坏两段中的一段再重试，复用一段、重算一段，成功后清理，源文件字节不变 | 每次重新提取读段，最多 256 段。未验证运行中断电、真实 30× 全基因组及长时间压力 |
| 自动预算 | 内存不足拒绝、低内存缩小批量、并发和用户线程上限。任务结果保存本次计划 | 启动时估算，未测峰值保证、容器限额实机行为或多服务竞争 |
| [桌面报告](media/incremental/realign-qc.png) · [窄屏报告](media/incremental/realign-qc-mobile.png) | Windows 本地服务开启离线模式，浏览器无外部请求。合成 BAM 的 10 条主读段保留，已比对数从 1 变为 9。验证 390 px 窄屏和 JSON 汇总不含样本名、路径及摘要 | 人工设计的计数变化仅用于测试。未做真实质量评估、系统级断网、安装器、Docker 或 fnOS x86/ARM64 验证 |

操作示例见[断点与资源预算](USER_GUIDE.md#断点与资源预算)。本地 Rust 测试 Windows 114 项、WSL 121 项，Web 18 项。另通过格式、Clippy、前端类型检查及构建。

## 全基因组工作台 · 实验预览

[操作示例](USER_GUIDE.md#基因组工作台) · [质控截图](media/incremental/wgs-summary.png) · [IGV.js 轨道](media/incremental/igv-local.png) · [390 px 窄屏](media/incremental/igv-narrow.png)

| 功能 | 已验证 | 范围与限制 |
|---|---|---|
| 全文件质控 | Windows x64、WSL Linux x64，真实 samtools 处理合成 BAM 和 CRAM。检查每序列覆盖碱基、六组深度分布、结构失败及不同来源统计拒绝合并 | 结构检查无全文件完整性保证。重复率依赖上游标记。按头部全部序列汇总，不判定测序是否合格 |
| IGV.js 3.8.10 | 本地 Windows 服务和 Chrome 离线模式，选择 chr1 的 441–640，叠加经校验的 VCF，541 位点对齐。放大到 491–590 并改为 390 px 窄屏。校验缺索引、错误参考、越界及读名和标签清理 | 鉴权分段快照。一次最多 20 kb、5,000 条读段和 200 条变异。无远程搜索或配对展示。本地注释见下节 |
| 一键分析 | 两端实测补索引、取消后复用已完成的索引步骤、拒绝未确认重新比对、Minimap2 输出转入后续质控、原件字节不变。浏览器复测自动匹配、查看新 BAM 和 JSON 导出，不含样本名、路径及序列名 | 质控多次顺序扫描，正在运行的统计步骤中断后从该步重跑。未做强制断电恢复 |
| 平台 | Windows Rust 116 项、WSL Rust 123 项、Web 22 项，格式、Clippy、类型检查和构建。浏览器测试未出现外部请求 | 尚未实测真实 30× WGS、系统级网络隔离、Windows 安装包及 Tauri WebView、fnOS x86/ARM64、Docker 和真实手机 |

截图样本有 137 条合成主读段，其中 10 条设置重复标记。测试数据不代表真实人类基因组或临床结论。IGV.js 随包许可证见 [IGV-LICENSE.txt](../apps/web/public/IGV-LICENSE.txt)。

## 基因轨道、质控导出和本地证据 · 实验预览

#31 已合入 main，以上工作台和本节均未发版。[操作步骤](USER_GUIDE.md#本地基因注释与证据浏览) · [基因定位与轨道](media/incremental/gene-track.png) · [ClinVar](media/incremental/clinvar-evidence.png) · [PDF 渲染](media/incremental/qc-pdf.png) · [HTML](media/incremental/qc-html.png)

| 范围 | 已验证 | 仍需验证或暂未支持 |
| --- | --- | --- |
| 基因定位 | Windows 本地服务和 Chrome 离线。合成 GTF 经任务建库，前缀定位，两个外显子、读段和变异同窗，缩放和 390 px 窄屏。移除索引后源文件摘要不变。单测覆盖 gzip、边界、参考绑定、摘要、取消和版本冲突 | 全量人类 GTF 的耗时和空间，GFF3、别名词库、编码区未支持 |
| ClinVar | 合成快照按区间选变异，查看冲突与未知。自定义参考禁用联动。前端单测覆盖版本切换、逐 ALT 请求和过期响应，后端测试检查位点与版本 | 未用真实个人样本或完整人类库验收，无临床判定 |
| 质控导出 | 合成 BAM 完成分析后下载 JSON、中文 PDF 和 HTML，检查数值、文件名与路径缺省、中文渲染和文字提取。英文 200 行合成表格生成 8 页，顺序完整 | Windows 安装版 WebView、fnOS 双架构、Docker 和打印机待验 |
| 回归 | Windows Rust 119 项，WSL Linux x86_64 Rust 126 项，Web 24 项；fmt、Clippy 严格检查、类型检查与生产构建通过。本机 Chrome 页面拦截非本地请求，观测到 0 次 | 不覆盖系统级 DNS 或所有后台进程 |

PDF 模块按需加载，内嵌 [Noto Sans SC](https://github.com/google/fonts/tree/a85815a42757630ce188fdad368c2dfc444d4773/ofl/notosanssc) 报告字符子集，随包附 [OFL 1.1](../apps/web/public/NotoSansSC-OFL.txt)。原始可变 TTF 的 SHA-256 为 `a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da`。用 fontTools 固化字重 450，保留 ASCII 可打印字符和报告中英文字形，去掉布局替换。修改 PDF 文案须重建子集并复核导出文字。

## GENCODE、基因详情与染色体概览 · 实验预览

#32 已合并，本节为后续增量，尚未发版。[操作示例](USER_GUIDE.md#染色体概览与个人变异汇总) · [染色体概览](media/incremental/chromosome-map.png) · [手机宽度](media/incremental/chromosome-narrow.png) · [基因详情](media/incremental/gene-detail.png)

| 项目 | 已验证 | 限制 |
| --- | --- | --- |
| GENCODE CHR | 官方 GTF 完整导入，v19 索引 57,820 个基因和 1,196,293 行外显子，v50 索引 78,733 个基因和 5,078,384 行外显子，均跳过 0 行外显子。统计按外显子所属 ID 分组 | 使用内置主序列字典测试。未使用用户个人数据，未测试所有参考变体 |
| 下载更新 | Windows 服务任务对 v19 实测离线拒绝、HTTPS 下载阶段取消、清理、重新下载、校验、建库及重复更新。单测覆盖错误续传范围和字典冲突 | v50 使用独立 HTTPS 下载和应用建库测试。内置推荐清单随应用维护，同一任务最多 5 次尝试，不支持跨重启续传 |
| 基因详情 | 合成 BAM、单样本 BGZF VCF、GTF 联动。选择 DEMO1，汇总 chr1:410–630，点击 541 位点返回浏览器。单测覆盖多 ALT、缺失、单倍体、过滤、REF 冲突及多样本拒绝 | 按记录起点和 GT 汇总，非临床解读，范围及过滤条件见操作指南 |
| 染色体概览 | 合成 25 条序列，第一条 245 kb 分为 13 段，预置两段低于 10×，全部识别。390 px 窄屏无横向溢出。另测 2 kb 单序列 VCF 1 条索引记录，显示 500 条/Mb，点击深度窗口定位 | 缺失的索引统计保留为未知。未实测整套人类 WGS、安装版、Docker、fnOS 或 ARM64 |
| 回归 | Windows Rust 126 项，WSL Linux Rust 133 项，Web 27 项，格式、Clippy 严格检查、类型检查和生产构建通过 | Chrome 页面拦截非本地请求，离线操作期间 0 次，不覆盖操作系统其他进程 |

更新清单前先核对 EMBL-EBI 发布的 [v19 清单](https://ftp.ebi.ac.uk/pub/databases/gencode/Gencode_human/release_19/MD5SUMS) 和 [v50 清单](https://ftp.ebi.ac.uk/pub/databases/gencode/Gencode_human/release_50/MD5SUMS)，另算 SHA-256 和文件长度并固定在 [gencode.rs](../crates/genome-service/src/genes/gencode.rs)。不随应用分发 GTF。设置 GD_TEST_GENCODE 为含原名文件的目录，执行 `cargo test -p genome-service --lib full_primary_dictionary_required -- --nocapture`。显式设置 GD_TEST_GENCODE_NETWORK=1 后执行 `cargo test -p genome-service --test gencode` 才会额外访问 EBI 并实测下载更新。

## 个人档案、环形图与亲子比对 · 研究预览

#33 已以 c0a39cf 合入 main。以下增量尚未发版。[档案与筛选](USER_GUIDE.md#个人变异档案与收藏) · [亲子比对与 PDF](USER_GUIDE.md#亲子比对与本地-pdf)

| 范围 | 已实际检查 | 限制 |
|---|---|---|
| [档案](media/incremental/profiles.png) | 离线合成参考、GTF、单样本 VCF，基因跳转、切换筛选、保存与重载、两档案隔离、授权撤销和删除、输入 SHA-256 不变 | 按区间浏览，非全库检索。冲突筛选用合成 SQLite 单测，未做真实人群验证 |
| [环形图](media/incremental/ring.png) · [窄屏](media/incremental/ring-mobile.png) | 25 条合成序列，13 个深度区间中 2 个低于阈值，键盘切换和 390 px 宽度检查 | 每条序列显示汇总，不代表局部深度 |
| [亲子比对](media/incremental/kinship.png) · [PDF 第一页](media/incremental/kinship-pdf.png) | 真 BCFtools 双人及三人离线流程，监护授权、重复输入、过滤、迟到结果、原文件哈希和报告清空。浏览器实测两类 PDF 下载和渲染 | 未验真实人类样本、全量性能、亲权准确率、法律或实验室用途 |
| [遗传特征](media/incremental/traits.png) | 四项科普、自测和眼睛颜色页到 OCA2 预填 | 不输出个体预测 |
| 平台 | Windows Rust 133 项、WSL Linux 140 项，fmt、Clippy、Web 类型检查、36 项 Vitest 和生产构建通过。Windows 本地服务与 Chrome，拦截站外请求，观察到 0 次 | 未验证 Tauri 安装版、fnOS x86/ARM64、Docker、物理移动设备、系统级断网 |

独立交叉检查使用 BCFtools 1.22 的 `+mendelian2`。在 chr1 创建 27 行 A/C 双等位记录，B、C、Child 三个循环依次从外到内遍历 0/0、0/1、1/1。运行 `bcftools +mendelian2 grid.vcf -p Child,B,C -m e | bcftools query -f '%POS\n'`。从 1 开始的错误行号为 2、3、6、7、9、12、16、19、21、22、25、26，逐项与 Rust 回归测试相同。该检查只覆盖单个位点的枚举规则。

## 亲权指数和个人位点 · 研究预览

#34 合并提交 a89ab3c。本轮尚未发布。操作见[亲权指数指南](USER_GUIDE.md#亲权指数与频率库)和[个人位点指南](USER_GUIDE.md#个人遗传特征位点)。

| 项目 | 已验证 | 尚未验证或不提供 |
| --- | --- | --- |
| [本地频率库](media/incremental/frequency-library.png) | 26 组人群、两套坐标、21 个 SNP，核对汇总计数。离线浏览、导入合成表、使用及删除 | 适用人群判定、法医面板效能、自动联网更新 |
| [双人及三人 PI/CPI](media/incremental/kinship-index.png) · [PDF](media/incremental/kinship-index-pdf.png) | 枚举 9 组双人、27 组三人分型。合成三人浏览器实测 PI 为 2/3 和 2.5，CPI 为 5/3。下载并渲染两页 PDF。缺失、重复、冲突、授权及质量边界回归 | 未做真实家庭验证、身份核验、亲权判定或概率推算 |
| [ABO](media/incremental/trait-abo.png) · [发色](media/incremental/trait-hair.png) · [眼睛颜色](media/incremental/trait-eyes.png) | 公开 GRCh38 第 9、15、16 号参考序列配合成 VCF，6 处符合输入，另 1 处 DP=5 保持未知。两套坐标的 21+7 个位点逐一核对参考碱基 | 未用真实个人样本，未做 GRCh37 全链路、临床血型或外貌推断验证 |

Windows Rust 142 项，WSL Linux Rust 149 项（含真实 BCFtools、samtools），Web 40 项，格式、Clippy、类型和构建检查通过。Windows Chrome 连接本地服务，检查窄屏、浏览器外部请求拦截及输入 SHA-256 不变。未做系统级断网、Tauri 安装包、fnOS 或 Docker 验收。

## 扩展频率库和个人研究模型

#35 合并提交 3082cd4。以下增量未发版。参阅[频率库版本](FREQUENCIES.md)和[模型适用范围](TRAIT_MODELS.md)。

| 入口 | 已验证 | 限制 |
| --- | --- | --- |
| [频率库](media/incremental/gd110.png) | 186 个选项、原有 52 个指纹、合并组计数、同一染色体相邻和分散标记、缺失与异常拦截。浏览器检查版本筛选和本地导入删除 | GD110 不计算 CPI。未用真实家庭验证，也未对整套 110 位点开展真实家系试验 |
| [ABO](media/incremental/model-abo.png) | 两个版本各枚举 27 个组合。合成示例为 AB 候选 | 不含临床分型、相位解析或 RhD |
| [发色](media/incremental/model-hair.png) | 浅深模型端点、红发队列计数、不完整和相位未知。合成例输出 4486.6 | 未验证实际发色，未做精确分类 |
| [瞳色](media/incremental/model-eyes.png) | 729 个输入组合检查得分范围及归一化，合成示例蓝色得分约 94.6% | 仅按公开早期参数计算，部分文献示例有差异。没有本地真实人群准确率 |

Windows Rust 149 项，WSL Linux 156 项，Web 44 项，另做格式、严格 Clippy、类型和构建检查。对两版参考的 110 + 13 个位点分别核对 REF。Chrome 连本机服务，开启离线模式，使用 Broad 的 GRCh38 第 5、6、9、11、14、15、16 号染色体和合成 VCF。默认只看位点，选择预测后显示结果，撤销授权即清空。检查 390px 宽度、两页合成三人 PDF、输入 SHA-256 不变和浏览器无外站请求。未运行完整 GRCh37 流程、系统级断网或安装版、Docker、fnOS 验收。

## GD110 固定子集与六项报告（#36 之后）

| 入口 | 本轮已验证 | 仍属研究预览或尚未验证 |
| --- | --- | --- |
| [三人比对](media/incremental/gd22-subset.png) | 双人及三人单测覆盖 62 个内置 GD110 版本。GRCh38 CHB 三份合成 VCF 跑通网页、服务和 PDF。全部 110 项通过，只有固定的 22 项计入累计，排除 88 项 | 未拟合连锁、重组或人群结构模型。未做真实家庭或司法验证 |
| [六项综合报告](media/incremental/six-traits.png) | 17 个不同位置，主动授权、撤回、拒绝、缺失与冲突。浏览器生成中英文两页 PDF，检查两种语言分页、390px 宽度和取消时的迟到响应 | [瞳色复核](TRAIT_MODELS.md)限于公开参数和示例。发质、耳垢和乳糖酶活性是研究关联。未验证真实个人表型 |

复现三人示例时，仅使用合成数据。按内置 GD110 顺序在三个独立样本的每个位置分别填入 A 为 0/1、B 为 1/1、C 为 0/0，要求质量通过。CHB 固定子集每个位置的 PI 为 AN/AC，独立复算 22 个对数之和约 9.640384，与服务输出一致。完整面板的累计值仍为空。该极端输入只用于算术回归。

Windows Rust 156 项、严格 Clippy、格式、Web 50 项、类型检查和构建通过。Chrome 连接本地开发服务，开启离线模式，使用 Broad GRCh38 公开参考和合成单样本 VCF，亲权示例覆盖全部 22 条常染色体。核对原始 VCF 的 SHA-256 不变，页面没有外站请求。未做系统级断网、GRCh37 全流程、安装版、Docker、fnOS 实机验收。本机 WSL 启动报 E_UNEXPECTED，Linux 验证以对应提交的 GitHub Actions 为准。

## 两位点、瞳色与九项报告（#37 之后）

| 入口 | 本轮已验证 | 限制 |
| --- | --- | --- |
| [两位点连锁研究](media/incremental/linkage-study.png) | 单测覆盖双人、三人、相位不明、重组边界、独立分解、边际与质控失败。浏览器下载模板、导入合成汇总、逐人同意、单独授权、生成三页报告。 | 仅一对预选标记。需自备有来源的单倍型汇总和重组分数。不校正完整面板，不作司法鉴定。 |
| [瞳色](media/incremental/eye-calibration.png) | [实测研究汇总](TRAIT_MODELS.md)的五段对照、区间、上下界、缺失及小规模外部复核。界面示例的 95.0% 为合成分型得分。 | 仅分组校准，不能宣称个体或跨人群校准。 |
| [九项综合报告](media/incremental/nine-traits.png) | 双参考版本单测覆盖新增的身高、皮肤色素与酒精代谢。浏览器核对 20 个不同标记，验证旧版仍返回六项、新版三页中英文 PDF、取消下载、重复数据一致性。 | 仅研究关联，未验证个人表型、发育或酒精耐受。 |

在上轮三人合成输入基础上选 GD110 GRCh38 CHB 的模板位点 rs1490413 和 rs7520386，仅用合成数据走通界面。令两个 AC 为 a、b，AN 为 n，取 z 为 max(0,a+b−n) 和 min(a,b) 中点向上取整。四种测试计数取 n−a−b+z、b−z、a−z、z，模拟 θ = 0.125。这些数仅供回归，不能用作人群资料。独立复算联合 PI = 1 / [(1−θ)z/n + θ(a/n)(b/n)]，结果 2.62908122，与服务端相符。GD22 log10(CPI) 仍为 9.64038402。

本轮 Windows Rust 163 项，Web 56 项，另做格式、严格 Clippy、类型检查及构建。用本地开发服务和 Chrome 开启离线选项，公开 GRCh38 参考逐序列 MD5 核验，三人流程覆盖 22 条常染色体。确认浏览器没有外站请求、合成 VCF 摘要不变、390px 布局和三份 PDF 共九页。未进行系统级断网、成品安装包、GRCh37 全流程、Docker、fnOS 或真实家庭验证。

## GD110 全面板联合研究与特征评分

| 范围 | 验证及限制 |
| --- | --- |
| 重组图谱 | Windows 实际下载 GRCh37、GRCh38 两个 UW Beagle ZIP。独立复算 22 条常染色体共 110 个位置，两版投影指纹均匹配。应用服务下载 GRCh37，离线拒绝缺失的 GRCh38，网页主动下载 GRCh38，再切回离线运行分析。 |
| [联合报告](media/incremental/linkage39.png) | 合成 GRCh38 三人样本，88 对合成计数。独立枚举核实联合指数。未内置实测分相频率，未做真实家庭验证。 |
| [本地瞳色校准](media/incremental/eyes39.png) | 合成分段导入、拟合及独立验证，撤回即清空。未获得同版本中国实测队列，不能声称已完成中国人群校准。 |
| [身高](media/incremental/height39.png)与[皮肤明度](media/incremental/skin39.png) | 两版参考的全部 81 和 27 种组合检查范围。GRCh38 合成回归四处杂合差值 −0.855 cm，皮肤模型 GG、AA、TC 结果 66.9。未验证个人预测准确性。 |

**复算示例**　沿用上一节 CHB 模板和中点向上取整的合成计数生成规则，应用于每条常染色体全部相邻对。A 每处杂合，B 每处 ALT 纯合，C 每处 REF 纯合。对每条染色体枚举全部 0/1 单倍型及传递路径，按相邻条件概率计算单倍型权重，按图谱的切换概率给传递路径加权。对每条路径，分别求两个亲本同源拷贝在各自传递位置全为 ALT 的概率，乘积按路径权重求和即替代亲本假设下的子代条件概率。该例另一假设下概率为 1。22 条染色体的负十进制对数相加为 38.11279583794163，与服务端一致。该例只用于校验算法。

Windows 通过 172 项 Rust 测试、格式和严格 Clippy，网页通过 66 项测试、类型检查及构建。使用公开 GRCh38 逐条 MD5 核对、合成 VCF、本地服务和 Chrome，核对原文件 SHA-256、390px 布局、授权撤回、旧版请求范围、三份 PDF 共九页。浏览器未产生外站请求。验证的是应用离线开关，未做系统断网、GRCh37 全流程、桌面安装包、Docker、fnOS 实机或真实个人表型验证。

## 真实分相汇总与东亚身高评分（#39 之后）

| 能力 | 核对范围 | 限制 |
| --- | --- | --- |
| [GD110 分相表](media/incremental/counts40.png) | 从公开 2,504 人的分相文件重复生成相同摘要。核对 26 个队列、2,860 个单点边际和 2,288 张相邻对计数表 | 115 张表含零。26 个队列都无法直接用于全部 88 对联合模型 |
| [两位点连锁研究](media/incremental/ld40.png) | GRCh37 真实图谱，CHB 计数，合成三人，离线核对联合 PI 和三页 PDF | 仅验证计算，不确认亲子关系 |
| [中国瞳色研究对照](media/incremental/iris40.png) | 复核 4,478 眼的五级分布。用合成汇总测试本地导入、无平方误差和时的保守验证和撤回 | 未拟合中国人群校准曲线 |
| [PGS002803](media/incremental/height40.png) | GRCh37，按坐标除以 3 的余数分别取 0/0、0/1、1/1，955,806 项非零权重全覆盖。独立十进制复算 −0.654348725747849658，服务端 −0.6543487257478305 | [稀疏示例](media/incremental/sparse40.png)仅覆盖 61 项，955,745 项未记录，完整分数为空 |
| [PGS002748](media/incremental/small40.png) | GRCh38，按参考序列确定 REF，251 项全部杂合，独立权重和 14.296，服务端 14.29599999999999 | 独立研究模型，不能与上一个模型转换或合并 |

**复算双位点**　CHB 第一对 rs1490413 与 rs7520386 的 00、01、10、11 计数为 40、36、49、81。子代 0/1、比较对象 1/1、另一方 0/0，均为合成分型。取图谱重组率 θ = 0.15806299628836093，用 1 除以 `(1−θ) × 81/206 + θ × (130/206) × (117/206)` 得 2.5792728569895127。CHB 另有五对因零计数不可选。

**验收环境**　Windows 本地服务和 Chrome，真实 SAMtools 与 BCFtools，两版公开参考的 22 条常染色体逐条核对 MD5，两个公开模型与一份 GRCh37 图谱经用户操作下载并校验。启用应用离线模式计算，浏览器无外站请求。检查合成 VCF 前后 SHA-256 不变、授权不足拒绝、切换档案清除结果及 390 像素宽度。Rust 184 项、格式和严格 Clippy，Web 73 项、类型检查和构建通过。未验证系统级断网、桌面安装包、Docker、fnOS 实机或真实个人预测性能。

## 工作台与研究工具更新

| 模块 | 已核对 | 尚未验证 |
| --- | --- | --- |
| [工作台](media/incremental/day41.png)、[深色主题](media/incremental/night41.png)、[首次向导](media/incremental/intro41.png) | Windows Chrome 检查登录、向导、首页、主题与语言切换、Ctrl+K 搜索和文件筛选清空。首页 320、360、390、768、1024、1280、1440 像素宽度 | Tauri 安装包、实际手机和 NAS |
| [窄屏首页](media/incremental/mobile41.png)及[遗传特征](media/incremental/check41traits.png) | 390 像素检查 12 个功能页面无整页水平溢出，侧栏 Esc 关闭 | 复杂表格内部仍可横向滚动，未逐一验收各工具 |
| [GD110 敏感性分析](media/incremental/joint41.png) | 26 个队列 × 2 个参考版本检查完整性及原始 r² 边界。合成三人、CHB、真实 GRCh37 图谱、启用离线开关，逐页核对四页 PDF | 不验证真实亲缘、个体身份或法医学性能 |
| [身高校准合成示例](media/incremental/cm41.png) | 完整 PGS002803 合成评分 −0.6543487257478305，拟合均值 170 cm、评分均值 0、斜率 2.4 的合成汇总得 168.4 cm。未成年输入、撤销授权和缺失分型不出结果 | 没有适用的内置实测校准表，不证明预测性能 |

GD110 复算使用子代全杂合、比较对象全 ALT 纯合、另一方全 REF 纯合的合成 VCF。按每条染色体枚举所有单倍型和传递路径，用相邻条件概率累乘计算单倍型权重。对每条传递路径，在两个同源拷贝上分别累加所传位点均为 ALT 的单倍型概率，取乘积再按路径概率加权。用该替代亲本概率的负对数求和，k 为 0.5、1、2 时依次为 36.48334280525314、36.486611563860585、36.493116574577265，与服务端误差均小于 1e−12。22 条贡献分别复核。该算例不代表实际家系。

Windows 本地 Rust 187 项、格式及严格 Clippy，Web 80 项、类型检查与构建通过。原始合成文件 SHA-256 不变，界面测试无外站请求。公开参考与模型另行主动取得，未测试系统断网。

## 基因组影室

| 功能 | 验证记录 | 边界 |
| --- | --- | --- |
| [3D 染色体](media/incremental/chromosomes44.png) | 本地 Chrome 查看 22 组常染色体及 X、Y，点选、键盘切换、旋转、PNG 和 SVG 导出。覆盖层单测区分缺失值和 0，拒绝不一致参考、重复别名及无效区间。 | 每个模型独立投影，配对、纹理和着丝粒都是示意。全景以整条染色体为单位上色，局部深度需要主动扫描。 |
| 质控与浏览 | 在 Windows 本地服务启用离线模式，用合成 2,000 bp 参考、BAM、已索引 VCF.gz 和 GTF 完成质控、每 Mb 记录数、基因定位、收藏、局部扫描，并在 IGV 打开第 520 个碱基。校验 BAM、VCF.gz 内容不变。检查导出确认、切回示例时清空标记，以及 SVG 不含测试标识和笔记。 | 精确匹配只验证参考，不能证明用户所选的文件和档案属于同一人。未使用真实个人样本。 |
| [DNA 艺术画](media/incremental/artwork44.png) | 六种主题和四种配色，Chrome 实测 4K、8K PNG，解码 160 帧循环 WebP 的末帧并检查取消导出。 | 动画为 720p、20 fps、8 秒。8K 依赖设备内存。家庭主题用手动设置的图案数，不推断亲缘。 |
| [两次质控对比](media/incremental/studio-comparison.png) | 两份合成 BAM，5 条等长序列。核对平均深度 24.3× 与 21.9×，差值 +2.4×。覆盖比例差 +3.88 个百分点。两种 CSV 均实测，复查了导出授权、排序及跳转。 | 仅比较精确匹配同一参考的报告，不推断样本同一性。 |
| [艺术画草稿](media/incremental/studio-draft.png) | Chrome 逐像素核对撤销、重做、切换标签及刷新后重开 JSON。含三组固定构图复测。异常及超大文件不替换作品，统计映射不带入手动草稿。 | 不保证不同设备或浏览器之间逐像素相同。 |
| 平台 | Windows Rust 188 项、Web 126 项、格式与类型检查、Clippy、生产构建。Chrome 检查中英文、浅深色及 320 至 1440 像素布局，合成流程未观察到站外页面请求。 | 双指缩放用模拟事件。未实测物理触屏、Tauri 安装版、fnOS、Docker 或系统级断网。 |

## 报告口径与文件头隐私

| 项目 | 合成验证 | 边界 |
| --- | --- | --- |
| 转换文件头 | 用 samtools 1.19 和 1.24 生成 CRAM，直接转换与断点合并的结果均无 `UR`、无新增 `@PG`，逐条序列保留 M5。非 UTF-8 注释原样保留，读段内容不变 | 不改写旧版生成的文件，上游已有的 `@PG` 保留 |
| IBS0 | 两名无关的合成样本共 6,000 个位点，真实 IBS0 为 513。0/0 记录写明 ALT 的 VCF 得 513，仅含变异的 VCF 显示「—」并提示偏低，网页与 PDF 一致 | 0/0 占合格记录不足 1% 视为仅记录变异，该阈值未用真实 VCF 校准。ALT 为 `.` 的参考型记录不计入 |
| 过滤与 MD5 | FILTER 全为 `.` 时可比 2,055 个位点，与 PASS 版本相同。缺少 MD5 时拒绝并提示归一化，归一化副本可用于比对 | 仍依赖 GQ、DP 两个字段 |
| 深度口径 | 20× 唯一读段加 10× 重复、10% 为 N 的合成 BAM。平均深度 17.99×，已覆盖位置 19.98×，分布集中在 20–29× | 未用真实 30× 数据复核 |
