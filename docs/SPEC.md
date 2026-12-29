# GenomeDock — 产品需求与开发实施规格书

> 版本：v1.0 / 2026-09-27  
> 文档用途：直接交给 Claude Code 开发，作为产品需求、交互设计、架构约束、接口契约和验收依据。  
> 产品口号：让个人基因组数据的管理和处理变得简单、安全、可控。  
> 产品定位：个人基因组数据本地管理与格式处理工具，而非医疗诊断软件。

---

## 0. 给 Claude Code 的执行指令（先读）

你负责从零搭建开源项目 **GenomeDock**，先做可运行、可演示、可验证的版本，再按里程碑扩展。不要把需求文档当成“全部一次性生成”的指令，不要仅生成静态界面或伪造数据来宣称功能完成。

**实施规则：**

1. 先检查运行环境、可用工具链和目标平台；输出简短架构决策记录 `docs/ADR-001.md` 与迭代计划 `docs/PLAN.md`。优先完成桌面/浏览器共同使用的 Rust Core；每个阶段都要有可运行代码、测试与简洁验收说明。
2. 底层生物信息学功能通过经过版本固定和校验的 **Samtools / HTSlib / Bcftools** 调用实现，**不要重写 CRAM 编解码、BAM/VCF 格式算法**。首版无需直接引入 `rust-htslib`。
3. 前端 Vue 3 + TypeScript；Windows 使用 Tauri 2；NAS/容器使用 Axum HTTP 服务；核心业务共用一个 Rust workspace。**不得让 Tauri 前端直接拼接命令行**；统一通过 Rust 服务层调用严格定义的命令模板。
4. 原始测序数据只读，禁止默认上传任何个人基因数据；任何联网下载行为都要有清晰提示。公开参考基因组的下载和 BT 做种与私人样本必须严格隔离。
5. UI 可以先有演示模式，但必须明确标注 `DEMO`，不得将虚构的测序深度、参考版本、完整性、实时网速或转换百分比当作实际检测结果。
6. 每完成一个阶段执行格式化、静态检查、单元测试和必要的真实小样本集成测试。核心功能未实现时保留“即将支持”，按钮不能看似有效却无动作。
7. 保留变更日志与用户文档；每次调整数据结构都有 SQLite migration；不得为赶进度牺牲原始文件保护和路径访问隔离。
8. 优先级：**真实可用 > 数据安全 > 用户理解成本 > 界面美观 > 功能数量**。遇到外部依赖不可用，说明阻塞，并完成其余可运行部分，不做静默假实现。

### 交付目标

- Windows：`GenomeDock-Setup.exe`（NSIS）与可选 `.msi`；可运行的桌面程序，不强制用户自行安装 Rust、Python 或 WSL。
- 飞牛：按目标 fnOS 官方开发文档打包的 `.fpk`；安装后通过浏览器打开；非 root 运行，使用系统授权数据目录。
- 通用服务器：Docker/Compose（根据应用许可、架构和编译产物选定镜像）；本机或局域网访问。
- 项目源码、README、第三方组件许可证、测试、API 文档、示例数据说明与打包脚本。

---

## 1. 产品边界与版本范围

### 1.1 目标用户

- 已从微基因、其他测序服务或科研项目获得个人 30× WGS 数据的普通用户。
- 想在 Windows、飞牛 NAS、Linux 中管理 CRAM/BAM/VCF 等大文件的用户。
- 不熟悉 Linux 命令行，但希望保留高级技术细节的研究人员和爱好者。

### 1.2 核心使用路径（五步）

**选择本地文件或 NAS 授权目录 → 读取文件头及基本信息 → 自动检测所需参考基因组 → 按需下载安装/匹配 → 一键转换、建索引或生成统计报告。**

### 1.3 版本矩阵

| 版本 | 内容 | 发布约束 |
|---|---|---|
| V0 Demo | 界面、真实文件头解析、CRAM→BAM、小样本测试 | 不公开宣称支持完整 WGS 性能 |
| V1 MVP | 文件管理、参考基因组、基本转换、索引、下载管理、任务中心、SQLite | Windows + Docker 优先 |
| V1 Stable | fnOS FPK、完整异常处理、权限与安全审计、30×实测、升级/备份 | 可公开发布 |
| V1.1 | QC、覆盖度、HTML 报告、更多任务统计 | 区分实际计算值和标称 30× |
| V1.2 | IGV.js 浏览与局部位点查看 | 必须有索引及 Range 请求支持 |
| V2（研究性） | VCF 功能注释、可选遗传表型探索 | 非诊断；不得宣称 DNA 复原真实人脸 |

**V1 不做：**疾病诊断、自动医疗建议、CRAM 一键“转换”为 VCF（这是 variant calling 流程，不是文件格式互转）、DNA 真实长相重建、从 Y BAM/FASTQ 伪造 CRAM 参考基因组、上传基因组至第三方 AI 服务。

---

## 2. 技术架构

### 2.1 技术栈

| 层 | 方案 | 职责 |
|---|---|---|
| UI | Vue 3、TypeScript、Vite、Pinia、Vue Router | 自适应中文优先界面，预留英文 i18n |
| 桌面宿主 | Tauri 2 | Windows 窗口、系统文件选择、安装包和资源集成 |
| NAS API | Rust Axum + Tokio | REST、SSE 或 WebSocket 事件、权限、任务调度 |
| 业务核心 | Rust workspace | 文件注册、元数据、参考匹配、转换编排、路径安全 |
| 数据库 | SQLite + migrations | 文件目录、任务、设置、下载统计、日志索引 |
| 基因计算 | Samtools/HTSlib、Bcftools（按需） | 真实格式读取、索引、转换、QC |
| 下载 | aria2 受控后台 + JSON-RPC | HTTPS/FTP/BT/Magnet、限速、任务状态 |
| 迅雷 | Windows 可选“交给已安装的迅雷打开” | 不假设有稳定公开 API；无安装则隐藏或引导 |
| 可视化（后续） | IGV.js | BAM/CRAM 局部浏览、坐标跳转 |

架构层次：`Vue UI → Tauri commands 或 Axum API → genome-core/use cases → ProcessAdapter(Samtools) / DownloadAdapter(aria2) / StorageAdapter → 文件系统与 SQLite`。

不要因 Tauri 与 Axum 两条入口而复制业务逻辑。桌面端可采用同一服务层的 Tauri commands；NAS 端用 API adapter；上传大文件不是桌面默认路径，优先使用本地文件选择或 NAS 服务端的授权目录选择。

### 2.2 推荐仓库结构

```text
GenomeDock/
├── apps/
│   ├── web/                   # Vue 前端；浏览器与 Tauri 共用
│   ├── desktop/src-tauri/     # Windows Tauri 2 包装
│   └── server/                # Axum Server 启动入口
├── crates/
│   ├── genome-core/           # 核心实体/业务规则/错误类型
│   ├── genome-tools/          # Samtools/Bcftools 受控适配
│   ├── genome-storage/        # SQLite/文件系统/配置
│   ├── genome-download/       # aria2 客户端、配额策略
│   └── genome-api/            # DTO、API 路由与事件
├── packaging/
│   ├── windows/
│   ├── docker/
│   └── fnos/
├── tests/
│   ├── fixtures/              # 非个人、小型合法公开测试数据
│   ├── integration/
│   └── e2e/
├── docs/
│   ├── ADR-001.md
│   ├── PLAN.md
│   ├── SECURITY.md
│   ├── API.md
│   └── USER_GUIDE.md
├── Cargo.toml
├── README.md
└── LICENSE
```

### 2.3 运行/分发

- Windows x64 首发；若工作量允许再提供 arm64。Tauri Sidecar 打包受信任的 Windows 原生 Samtools/aria2 可执行文件及其许可证，锁定版本与 SHA-256。不能直接拿 Linux ELF 充当 Windows exe。
- Docker Linux amd64 优先；ARM64 需有可用且经过测试的依赖构建，不提前标称全平台支持。
- 飞牛 FPK 依照发布时官方开发者平台、`fnpack`、权限与网关规范打包。优先非 root、最小权限；用户授权 NAS 文件夹后方可访问。
- Windows 可选便携版，但安装路径和用户数据目录必须分离。卸载时明确询问是否保留配置和缓存，任何情况下不自动删除用户源数据。

---

## 3. 产品视觉语言与布局（按此实现，而非随意套模板）

### 3.1 整体风格

**参考已讨论的蓝白、轻盈、卡片式 NAS Dashboard：**浅灰蓝背景 `#F5F8FE`，白色卡片 `#FFFFFF`，主蓝 `#2468E8`，深蓝 `#153B75`，浅蓝选中态 `#E8F1FF`，文字 `#17243A`，次级文字 `#66758C`，成功 `#16A36B`，警告 `#E59B26`，错误 `#D64545`。颜色为设计 token，可按 WCAG 对比度微调。

- 圆角 12–16px，卡片轻阴影，细分割线；8px 间距体系；桌面侧栏 232–248px，右侧详情栏 300–360px。
- 字体：Windows 优先系统中文字体，兼容无宋/黑体环境；数字用 tabular numerals。页面标题 22–28px、卡片标题 16–18px、正文 13–14px。
- 常规数据表格保留完整行高，长文件名中间截断、悬停显示完整路径；状态采用 **色彩 + 文字 + 图标**，不能只靠颜色。
- 默认亮色，支持深色；宽度 ≥1440 为左栏+主区+右详情，1024–1439 右侧改抽屉，窄屏折叠左栏；表格允许水平滚动，不能让操作按钮消失。
- 顶栏全局搜索、`Ctrl+K` 命令面板、通知、帮助、主题、当前设备；无需强制账户登录单机桌面版。
- 产品 Logo 为简洁双螺旋 DNA 图标。首页横幅可采用低对比度山湖插画/摄影，但不能影响对比度或加载速度；其余功能页避免纯装饰占据工作空间。

### 3.2 全局侧边栏

按此顺序显示：

1. 首页（Dashboard）
2. 基因组文件（Files）
3. 格式转换（Convert）
4. 参考基因组（References）
5. 下载管理（Downloads）
6. 任务中心（Jobs，未完成数量 badge）
7. 可视化浏览（Explorer，V1.2 前标注即将支持）
8. 工具箱（Tools：文件检查、索引、报告）
9. 系统设置（Settings）

左栏底部：当前数据目录、可用空间/已占用空间条、程序版本和“本地运行，不上传私人数据”状态。空间展示不能把 NAS 整个磁盘数据都误称为本应用占用；应分别标“所在卷总空间”和“应用管理数据空间”。

### 3.3 全局状态及通用交互

所有主页面都有：Loading 骨架屏、空状态提示及主要按钮、失败重试、无权限引导、离线状态、任务取消二次确认。耗时任务只创建 job，不阻塞 HTTP 请求。所有操作完成出现可撤销或可追踪通知；破坏性动作需要展示会影响哪些**输出**，永远不对源文件执行删除。

---

## 4. 各页面详细界面规格（必须落实到交互）

### 3.4 页面布局线框（必须按信息层级实现，非静态截图）

**首页 / 桌面宽屏：**

```text
┌────────────────────左侧导航────────────────┬────────────顶部搜索/快捷键/通知/主题───────────────┐
│ DNA Logo / GenomeDock                    │ [搜索文件、任务或功能…]                 [?] [用户] │
│ 首页                                     ├─────────────────────────────────────────────────┤
│ 基因组文件                               │ [横幅：欢迎使用 / 本地·隐私·简单·专业 / 导入文件] │
│ 格式转换                                 ├───────────────────────────────────┬─────────────┤
│ 参考基因组                               │ [文件数][参考库数][完成任务][存储]   │ 文件详情    │
│ 下载管理                                 ├───────────────────────────────────┤ sample.cram │
│ 任务中心 (badge)                         │ 最近文件（可筛选表格）               │ 4 个 tabs   │
│ 可视化 / 工具箱 / 设置                    ├───────────────────────────────────┤ 文件状态    │
│                                         │ 常用工具（2×4 功能卡）              │ 参考匹配    │
│ 卷空间 / 版本 / 本地保护                 ├───────────────────────────────────┤ [详细信息]  │
│                                         │ 任务中心（近期任务+进度/日志）        │ 参考库状态  │
└─────────────────────────────────────────┴───────────────────────────────────┴─────────────┘
```

**文件页：**上方为导入/目录选择/筛选；中间为可分页文件表；点击文件后打开右侧四 Tab 抽屉；顶部抽屉文件格式和状态徽章必须醒目；狭窄窗口使用覆盖式抽屉。

**下载页：**左侧主区上方四 Tab 与 `+新建下载`；中间逐行进度、速度、协议、暂停/重试；底部实际测速折线；右栏上方新建任务输入、下方下载设置（含每日上传配额条）、网络状态与官方资源推荐。右栏宽度不够时改在主区使用折叠卡和弹框；**不能为纯粹的下载 UI 宣称任何未经实际检测的官方资源链接或大小**。

**任务页：**列表与详情为左右分栏：左边状态、阶段、进度，右边时间线、日志、真实命令摘要及取消/重试操作；停止页面刷新后，后台 job 仍继续运行。

---

### P01 首页 Dashboard

**顶部横幅：**`欢迎使用 GenomeDock`，副标题“个人基因组数据，一站式本地管理”，四个卖点小图标：本地运行 / 隐私优先 / 简单易用 / 专业工具。CTA：“导入文件”“下载参考基因组”。

**四个统计卡：**已登记基因组文件数量、已验证参考基因组数量、累计完成任务数量、应用管理文件占用空间。点击进入对应页面。无数据时显示 `0`，不填假示例数字。

**最近文件表：**文件名（类型 tag）、格式、实际大小、参考版本（已校验/疑似/未知）、标称或实测深度、修改时间、文件状态、操作 `···`。点击行在右侧显示“文件详情抽屉”。

**常用工具宫格（两行四列）：**CRAM→BAM、BAM→CRAM、提取 FASTQ、生成索引、查看 Header、参考基因组、测序统计、快速检查。点击打开相应工作流并预选当前文件，而不是直接无确认执行。

**底部：**最近任务表（任务名、阶段、进度或“不支持精确百分比”、状态、耗时、暂停/取消/查看日志），下载状态卡（速率、任务数、当日 BT 上传量），参考库健康卡。首页右详情默认显示最近选中的文件；无文件则展示三步引导。

### P02 基因组文件管理

**工具栏：**`+ 导入文件`、`选择 NAS 授权目录`（NAS）、搜索、类型筛选、参考状态筛选、排序、表格/网格切换、刷新。

**主表列：**名称、绝对路径（脱敏显示）、格式、大小、关联参考、关联索引、快速检查、标称覆盖度（如文件名/元数据提供，标注来源）、实际统计覆盖度（仅计算后有值）、最近操作、`···`。

**导入行为：**Windows 系统文件选择器；NAS 为服务端受控目录选择器，默认**注册路径，不复制几十GB数据**。支持 CRAM、BAM、SAM、FASTQ(.gz)、VCF(.gz)、gVCF(.gz)、FASTA(.gz)。按魔数/头信息校验，扩展名不一致显示警告。目录批量发现需明确范围、遍历上限、防符号链接逃逸。

**右侧详情抽屉的四个 Tab：**
- 基本信息：文件名、格式及版本、完整路径、实际大小、可用空间、时间戳、文件头摘要、read group/测序平台（若有）、排序方式、染色体/contig 数量、索引状态、参考匹配状态。
- 测序信息：read count、mapped/unmapped、duplicate、coverage 等，仅在任务计算完毕才有值，展示算法/参数及统计时间。深度未知显示“尚未计算”，不得仅凭名称 `30x` 填真实值。
- 技术参数：只读 Header 浏览、`@SQ SN/LN/M5/UR`、CRAM 版本、工具版本、关联文件、可复制安全摘要。
- 文件校验：quickcheck 结果（明确“仅快速检查，非全文件校验”）、SHA-256 可选长任务、索引有效性、参考逐 contig MD5 校验结果、日志。

**文件操作：**查看详情、运行 QC、匹配参考、创建索引、打开转换、显示文件所在目录、复制脱敏路径、从管理列表移除（不删除源文件）。如果涉及真正删除已生成的输出，必须单独确认并显示目标全路径。

### P03 格式转换

**上方步骤条：**1 选择输入 → 2 校验参考/目标 → 3 预估与参数 → 4 开始任务。

**功能卡片：**CRAM→BAM、BAM→CRAM、CRAM/BAM→FASTQ、BAM→SAM、SAM→BAM、VCF→BGZF VCF、生成 BAM/CRAM/VCF/FASTA 索引。用户点选后右侧动态显示说明、输入条件、结果文件及可能的体积变化。

**表单：**源文件、已校验参考 FASTA、输出位置、输出文件名、覆盖已有结果（默认禁止）、线程数（自动/手动，上限遵守系统限制）、压缩等级（仅工具支持时）、是否生成索引、是否在完成后 quickcheck、所需空间与剩余空间。

**关键限制：**
- CRAM→BAM 必须使用匹配的 FASTA（外部参考模式）；内嵌或 reference-free CRAM 可按实际情况处理，不做绝对化假设。
- BAM→CRAM 同样校验与输出参考相容，不允许“选了一个都叫 GRCh37 的 FASTA 就算匹配”。
- CRAM/BAM→FASTQ 需明确 Read 1、Read 2、singleton、other 的输出；执行 `samtools collate` 或合适的 name sorting，再按文档正确调用 `samtools fastq`，不得直接对任意坐标排序文件做错误双端分组；输出不保证恢复历史丢失的原始仪器 metadata/质量值。
- CRAM→VCF **不是转换卡片**；未来若做，名称“变异检测”，需独立流程、参数、QC 与能力声明。
- 含超长 contig 的 BAM 根据索引适用性选择 BAI 或 CSI，不无条件采用 BAI。

**开始按钮：**验证路径、输入可读、参考匹配、输出可写、磁盘估算通过才解锁。执行后进入任务中心，并提供“在后台继续”提示。

### P04 参考基因组管理（最重要的差异化页面）

**顶部：**“参考基因组不是疾病数据库。CRAM 解码往往需要当初编码时匹配的 FASTA 序列。”显示检测与缓存状态。

**推荐资源卡：**GRCh37、GRCh38（注意具体发行物/decoy/contig 组合），每张展示名称、供应机构、正式版本号、序列组成、压缩与解压大小、源 URL、许可/使用说明、发布与校验信息、`查看详情` / `下载`。资源目录以经过维护的 manifest 为准，禁止随意填入不确定 URL 或文件大小。可以“从 URL 导入”和“导入现有 FASTA”。

**自动匹配向导：**读取 CRAM header → 展示每条 `@SQ` 的 SN/LN/M5 → 从本地数据库匹配可用 FASTA 的 contig → 显示完全匹配/部分匹配/冲突/缺失 → 如无匹配列出可下载候选并标记“候选，未验证” → 下载后验证 MD5 → 建立 `faidx` → 绑定样本。

**参考表：**名称、具体 release、序列数量、磁盘占用、校验状态、来源、导入/下载日期、关联样本数、管理。高级面板显示 M5/SN/LN 对照、`REF_PATH` / `REF_CACHE` 与索引状态。**不要把从 Y BAM 提取的 reads 转成 FASTA 当作标准参考基因组。**

**删除管理：**引用中的参考库不能直接删除，提示关联文件/任务；允许取消关联或重新绑定后清理未使用缓存。

### P05 下载管理（HTTP/BT/迅雷可选）

**主区 Tab：**下载中 / 已完成 / BT 种子 / 下载设置。新建下载按钮弹框提供 `HTTP(S)/FTP 链接`、`Magnet`、`.torrent` 文件及“打开已安装迅雷”（仅 Windows 且检测到可用方案）。默认 aria2；迅雷调用是**外部应用委托**，只有在实际验证可用、安全且符合许可时才展示，不能假定迅雷提供稳定的受支持嵌入式引擎或控制 API。

**任务表：**资源名、来源/协议、总体进度（真实 completedLength/totalLength）、下载速度、上传速度（BT）、连接/Peer 数、ETA（无法估计时显示 `—`）、校验、状态、暂停/继续/取消、打开目录、日志；torrent 文件列表支持选择性下载但限制保存路径越界。

**右侧新建任务：**链接/磁力输入、BT 种子选择、目标目录、预计大小、来源与授权说明。公开参考基因组优先 HTTPS 官方源；只有确认发布方提供合法 BT 分发或用户手动添加合法种子时启用 BT。私人 CRAM/VCF/FASTQ **永不加入 BT 分发或做种**。

**下载设置：**
- 同时任务数、全局下载速度、BT 全局上传速度、单个 BT 上传速度、做种时长/分享率、开机自启和网络限制。
- **每日 BT 上传配额**：预设 0 B（禁止做种上传）、500 MB、1 GB、5 GB、10 GB、自定义；“无限制”需明确选择。展示 `今日已上传 / 每日配额 / 剩余量 / 下次重置时间`，默认按本地日期零点重置并显示时区。
- 达到配额：后端立即对全部 BT 种子执行暂停/停止上传，今天剩余时间不自动恢复做种；次日只有用户开启“自动恢复”才恢复。默认“配额到达后停止做种”，并提供“只暂停 BT / 继续 HTTP 下载”的状态说明。下载中的 BT 任务如无法彻底分离协议必要的上传流量，应按保护性策略暂停整个 BT 任务，而不能承诺只禁上传仍稳定下载。
- 跨重启计数：按 aria2 `gid + uploadLength` 的增量持久化到 SQLite，并处理引擎重启/任务重加 gid/计数重置，累计跨任务跨重启的当日实际采样值；采样频率建议 1s～2s。额度触发可能有采样/在途字节误差，UI 不宣传为网络层绝对零超额；需要严格物理上限时应另增 OS 级带宽限额及安全余量。
- aria2 JSON-RPC 仅绑定 localhost/Unix 受控端点，随机高强度 RPC secret，仅 Rust 后端能访问；禁止 Web 前端直接持有密钥。

**底部图表：**过去 30 分钟下载/上传速度折线图，真实时间戳。无运行数据时显示空状态而非绘制假曲线。网络状态卡显示连接情况与 aria2 版本。

**下载完成自动操作：**对拥有发布方 checksum 的公开文件进行 SHA-256/MD5 校验；解压至沙箱临时目录；对参考 FASTA 执行 `faidx` 和逐 contig 校验；校验成功后原子入库，失败保留可诊断状态。不让下载管理器自动解压不受信任 torrent 中的任意路径至应用外。

### P06 任务中心

**Tab：**全部 / 运行中 / 等待中 / 已完成 / 失败。表头：任务名、输入/输出、类型、创建时间、当前阶段、进度类型（精确/估算/不支持）、速度、耗时、资源占用、状态、操作。

点击行显示：步骤时间线、脱敏命令摘要、stdout/stderr 滚动日志、工具/版本、参数、输出路径、检查结果、重试/取消。日志不得打印完整敏感路径、个人变异文本或 RPC secret。支持按 ID 复制诊断信息。

任务优先级、并行限制、资源预留与重启恢复由服务端统一控制。CPU 密集型转换默认并行 1 个，可配置；参考下载可并行 2–3 个。转码进度默认“当前阶段 + 已写字节 + 耗时”；不能凭不同压缩格式体积映射假精确百分比。

### P07 可视化浏览（V1.2）

显示 IGV.js 画布：选择 BAM/CRAM + 匹配 FASTA + 索引，染色体/坐标框（`chr1:100000-200000`）、缩放、reference track、coverage/read track、截图。NAS 端服务提供鉴权的 HTTP Range，不能将整份私人基因组暴露成无需鉴权的公开静态 URL。未实现前显示功能路线图而不是一个空白图表。

### P08 工具箱

卡片：Header Viewer、Quickcheck、SHA-256 全文件校验、BAM/CRAM/VCF 索引、FASTA 索引、Flagstat、Stats、Coverage（版本支持时）。每张卡说明所需格式、预计资源、输出格式。报告页面区分**快速完整性检查**、**全文件哈希**和**内容级扫描**三种不同概念。

### P09 系统设置

子页：常规（语言/主题/启动）、存储（受控导入目录、输出目录、缓存目录、磁盘低水位）、性能（CPU/内存/并行数）、工具引擎（版本/校验/自检）、下载（跳转 P05）、隐私与安全、备份和更新、关于与许可证。NAS 端如开放局域网访问，必须首启设置管理员身份验证并提供会话管理；桌面本机模式不要求云账号。

### P10 首次启动向导

四屏：欢迎与隐私承诺 → 选择个人数据目录和临时空间（显示磁盘剩余量） → 引擎健康检查与参考数据库目录设置 → 导入第一个 CRAM/BAM/VCF 或使用明确标注的公开 Demo 文件。NAS 端额外包含文件夹授权/访问控制，无法访问时给出精准修复提示。

---

## 5. 文件格式、参考匹配及专业计算规则

| 输入 | 最低处理能力 | 常见产物 |
|---|---|---|
| CRAM | 读取头、校验参考、quickcheck、建 CRAI、转 BAM/FASTQ | `.bam`、`.crai`、FASTQ |
| BAM | 读取头、quickcheck、建 BAI/CSI、转 CRAM/FASTQ/SAM、QC | `.cram`、`.fastq.gz`、报告 |
| SAM | 读取头、按条件转 BAM；涉及排序时显示明确选项 | `.bam` |
| VCF/VCF.GZ/gVCF | 解析头及样本、校验、BGZF 压缩和索引 | `.vcf.gz`、`.tbi/.csi` |
| FASTQ/FASTQ.GZ | 基本读取、格式校验和文件信息 | 不承诺可直接还原比对坐标 |
| FASTA | `faidx`、contig 长度与 MD5 manifest | `.fai`、参考库记录 |

**CRAM 核心规则：**外部参考依赖的 CRAM 由 `@SQ M5`（以及 slice 校验）对应的真实参考序列解码。GRCh37/hg19/human_g1k_v37 只是相关命名，不保证每个发行物的每条序列内容/组合完全一致。`quickcheck` 不等于完整文件校验；全文件 SHA-256 不等于生物学数据有效性。CRAM 的内嵌参考和 reference-free 例外需要检测后提示。不得禁用 MD5 校验来绕过不匹配。

**典型命令由后端构造（只是语义示例，运行时需使用动态、受验证的路径参数，禁止 shell 字符串拼接）：**

```bash
samtools view -H input.cram
samtools quickcheck -v input.cram
samtools faidx matched_reference.fa
samtools view --no-PG -@ 4 -b -T matched_reference.fa -o output.tmp.bam input.cram
samtools index output.bam
samtools collate -u -O input.bam | samtools fastq -1 R1.fastq.gz -2 R2.fastq.gz -0 other.fastq.gz -s singleton.fastq.gz -
```

上述 `fastq` 流水线中的压缩输出、参考环境、参数和管道失败传播须在真实平台测试，并根据 Samtools 版本固定最终命令模板。转换成功不自动意味着输出 biological equivalence，需检查退出码、输出存在/大小、快速检查及适用的记录数一致性。

---

## 6. 任务状态机、原子输出及空间管理

**统一状态：**`created → validating → waiting_reference / waiting_space / queued → running → verifying → completed`；分支 `pause_requested → paused`（若具体引擎支持可靠暂停，否则 UI 只提供“取消/重新开始”）、`cancel_requested → cancelling → cancelled`、`failed`、`interrupted`。每次转移记录事件、原因与时间。

- 创建任务前检查：文件读取权限、真实格式、所需参考、输入/输出是否同一文件、允许的输出目录、目标冲突、剩余空间、工具版本及并发。
- 临时文件在相同卷的工作目录写入：`.<name>.<job-id>.part`；退出码成功且完成检查后再原子重命名。跨卷移动需复制+校验+替换策略，不能假称原子。
- 保守估算输出空间（使用真实输入大小、类型、历史统计与安全系数），空间不足提示“估计值”和用户调整入口；若无法估算，使用自定义阈值和运行中监控。默认预留系统低水位。
- 重启后恢复：已完成文件不重写；转换中断标为 `interrupted` 并可清理/重新执行，除非所用工具明确支持断点续转。下载任务使用 aria2 持久化 session 并在启动时对账。
- 子进程归属任务生命周期，取消须先温和终止、超时后强制结束进程组，清理已归属临时文件；不能误杀系统上其他 samtools/aria2 进程。

---

## 7. 数据模型（SQLite migrations）

建议表及关键字段：

```text
files(id, display_name, canonical_path, format, format_version, byte_size,
      sha256_nullable, mtime, sort_order_nullable, header_json, declared_depth_nullable,
      declared_depth_source_nullable, computed_depth_nullable, computed_depth_job_id_nullable,
      reference_id_nullable, index_path_nullable, quickcheck_status, created_at)
references(id, name, release_id, source_uri, fasta_path, fai_path, manifest_json,
           seq_count, total_bytes, validation_status, downloaded_at, license_url)
reference_contigs(id, reference_id, sequence_name, sequence_length, md5)
file_reference_matches(file_id, reference_id, match_status, conflicts_json, checked_at)
jobs(id, type, input_file_id_nullable, output_path_nullable, state, stage,
     progress_kind, progress_value_nullable, created_at, started_at, finished_at,
     error_code_nullable, error_message_nullable, params_json, tool_versions_json)
job_events(id, job_id, time, old_state, new_state, message_code, detail_json)
downloads(id, aria_gid_nullable, source_kind, url_redacted, target_path, status,
          total_bytes_nullable, completed_bytes, upload_bytes_last_sample, upload_bytes_lifetime,
          checksum_expected_nullable, checksum_result_nullable, is_public_resource, created_at)
daily_upload_usage(local_date, timezone, bytes_sampled, quota_bytes, last_updated)
settings(key, json_value, updated_at)
```

- 原始个人数据不进入数据库 BLOB；Header/路径只保留业务所需信息。DB 访问按应用用户权限严格限制。
- `file_reference_matches` 为多对多，避免一个用户文件被错误永久锁定到参考库；校验状态包括 exact、partial、mismatch、unknown。
- 上传额按下载增量累计，不直接跨任务叠加可能重置的原始 `uploadLength` 总量。用 UTC 存储事件，配额按用户选定时区的本地日期聚合。

---

## 8. API 合约草案（V1）

API 版本 `/api/v1`。NAS 采用授权 Session；Tauri command 使用相同 DTO 与业务 service，勿无鉴权将 localhost API 暴露给其他设备。

| Method | Endpoint | 用途 |
|---|---|---|
| GET | `/health` | 应用/引擎健康；不返回敏感路径 |
| GET | `/api/v1/dashboard` | 首页统计、最近文件/任务 |
| GET | `/api/v1/files` | 文件列表，分页、筛选、排序 |
| POST | `/api/v1/files/register` | 登记已授权本地/NAS 文件路径 |
| GET | `/api/v1/files/{id}` | 详情、Header 摘要、索引与参考状态 |
| POST | `/api/v1/files/{id}/check` | 创建校验任务 |
| DELETE | `/api/v1/files/{id}/registration` | 仅从管理列表移除 |
| GET | `/api/v1/references` | 参考库列表与缓存状态 |
| POST | `/api/v1/references/match` | header contigs 与参考库匹配 |
| POST | `/api/v1/references/import` | 导入本地 FASTA |
| POST | `/api/v1/references/download` | 创建可信下载任务 |
| POST | `/api/v1/jobs` | 参数验证并创建转换/索引/QC 任务 |
| GET | `/api/v1/jobs` | 状态与分页列表 |
| GET | `/api/v1/jobs/{id}` | 任务状态与阶段/输出 |
| GET | `/api/v1/jobs/{id}/events` | 日志与事件（脱敏） |
| POST | `/api/v1/jobs/{id}/cancel` | 安全取消 |
| GET | `/api/v1/downloads` | 下载任务与网络速率 |
| POST | `/api/v1/downloads` | 添加 URL/Magnet/种子 |
| POST | `/api/v1/downloads/{id}/pause` | 暂停 |
| POST | `/api/v1/downloads/{id}/resume` | 恢复（受配额约束） |
| GET/PUT | `/api/v1/settings/downloads` | 下载规则、每日上传配额 |
| GET | `/api/v1/downloads/upload-quota/today` | 今日已用、剩余、重置时间 |
| GET | `/api/v1/events` | SSE 推送任务/下载/存储变化 |

**错误响应统一：**`{ code, message_zh, retryable, job_id?, detail? }`；`detail` 必须脱敏。常见错误码：`REFERENCE_MISMATCH`、`REFERENCE_MISSING`、`DISK_SPACE_LOW`、`PATH_FORBIDDEN`、`FORMAT_UNSUPPORTED`、`INDEX_REQUIRED`、`ENGINE_NOT_FOUND`、`DOWNLOAD_QUOTA_REACHED`、`CHECKSUM_FAILED`、`JOB_INTERRUPTED`。所有创建型 POST 使用 client request id 避免重复点击创建重复任务。

---

## 9. 数据安全与隐私规范（强制）

1. **本地优先，零遥测默认值**：不自动上传原始 CRAM/BAM/VCF/FASTQ，不嵌第三方用户行为分析，不在错误报告夹带个人基因内容。软件更新检查可选；必须明示联网动作。
2. 只允许对用户明确授权目录操作；进行真实路径规范化、符号链接与路径穿越检查；用户输入不能作为 shell 文本执行；参数使用结构化 Command API。NAS 非 root 专用账户运行，下载解包防 zip-slip/tar traversal，外链下载防 SSRF（尤其是服务端用户输入 URL 对本机/私网/凭证端点的访问）。
3. 下载的公开文件与私人基因组目录物理/逻辑隔离；BT 仅允许下载公共资源，任何个人数据绝不作为 torrent 输入、tracker announce 或公开静态内容。
4. RPC token、会话密钥存入受权限保护的 secret/config，不进入前端、普通日志、诊断包、浏览器 localStorage。
5. Windows 本地模式不启动不必要的公网监听；NAS 管理界面若暴露到网络需鉴权、CSRF/Origin 防护、登录速率限制及反向代理 HTTPS 指南。
6. `File → 从列表移除` 只删除 DB 登记，不触碰源文件。输出删除必须单独权限与确认；备份/更新/卸载不得删除原始数据。
7. 导出诊断包前让用户选择脱敏级别，默认不含全路径、文件头中的 sample name、任何位点/变异文本。
8. 遗传表型（V2）只展示具证据模型对应的概率与局限，不生成“真实本人长相”；如调用第三方 AI，必须额外独立同意并说明传输字段。

---

## 10. 性能、测试与验收

### 10.1 非功能要求

- 导入操作默认零复制；大文件详情优先读 header，不先全文件扫描。
- 文件列表 1000 条分页可用；后台运行不阻塞前端；任务页断线重连后从数据库恢复状态。
- 转换时可控线程/并发与磁盘最低剩余空间；内存稳定，无法预测时明示。所有大小同时支持 bytes 与 IEC 显示。
- 下载任务可跨程序重启恢复（只承诺引擎原生支持的断点续传），不重复计入 BT 上传量。
- 切换语言、浅深色不丢任务；Windows 字符路径、空格、非 ASCII、NAS 权限错误都要覆盖测试。

### 10.2 测试矩阵

| 场景 | 必须通过的预期 |
|---|---|
| 有效小 CRAM + 精确匹配 FASTA | 正确读取头、转换 BAM、quickcheck、创建可用索引 |
| 匹配名称但 M5 不符的 FASTA | 阻止转换并提供明确 mismatch 说明 |
| 缺失参考、缺少索引、损坏文件 | 各自可理解的中文提示，不崩溃 |
| 文件名声称 30×、头部没有数据 | 页面显示“标称/待计算”，不填实际深度 |
| 双端 BAM→FASTQ | 正确分流 R1/R2/singleton/other，做记录数比对 |
| 用户取消转换或断电模拟 | 不影响源文件；未完成输出不能伪装正式结果 |
| 磁盘不足、无写权限、目录中断 | 任务失败可定位、能重试 |
| BT 多任务到达每日上传配额 | 停止做种/受限 BT 任务，HTTP 下载不受影响 |
| 退出重启、跨本地日期、下载 gid 变化 | 持久化上传计数不重复不清零，按明确时区重置 |
| 下载私网 URL、恶意 torrent 路径 | 服务端拒绝或安全限制，不进行目录逃逸 |
| 文件导入/移除、应用升级/卸载 | 个人原始文件绝不被误删 |
| Windows Tauri / Docker / 实际 fnOS 设备 | 各平台功能、权限、打包安装/卸载通过 |

### 10.3 可发布 Definition of Done

- 不是 mock：至少一个合法公开小样本端到端转码、建索引、再次读取通过。
- 参考不匹配时 fail closed；没有任何通过“禁用 MD5 检查”蒙混过关的功能。
- 下载配额经历暂停、重启与次日恢复的自动化或人工回归测试；UI 正确说明采样误差。
- 所有按钮有真实动作或清晰的“未支持”状态；禁用按钮必须说明原因。
- README 含 Windows 安装、Docker/FN 使用、隐私说明、参考基因组版权/来源、故障处理、第三方开源许可。
- `cargo fmt --check`、`cargo clippy`、`cargo test`、前端 typecheck/test/build、核心 E2E 与打包 smoke test 完成。

---

## 11. 开发里程碑与 Claude 的执行顺序

> 时间仅为有经验开发者 + AI 辅助的初步规划，不是交付承诺。以完成每阶段验收为准。

**M0（项目骨架与视觉，约1–2天）：**Rust workspace、Vue 布局、Tauri/Axum 双入口、SQLite migrations、假数据显式 DEMO 首页，真实导航/主题/响应式设计。验收：桌面和浏览器都能打开同一界面，所有功能入口有定义。

**M1（真实文件与参考，约2–4天）：**安全文件登记、Samtools 引擎适配、Header、quickcheck、FASTA 导入、faidx、M5 匹配、详情抽屉。验收：真实测试 CRAM 与错误参考正确区分。

**M2（转换与任务，约3–5天）：**CRAM/BAM、FASTQ、索引、输出临时文件/校验/取消、SQLite 状态机、SSE。验收：示例数据端到端，异常源文件不受影响。

**M3（下载中心，约3–5天）：**aria2 管理、HTTP/BT、参考资源 manifest、Checksum、BT 每日上传计量及跨重启规则；迅雷 Windows 可选委托只有可验证时再加入。验收：真实下载、限额停止与恢复。

**M4（打包、QA、文档，约1–2周）：**Windows 安装包、Docker、fnOS FPK 实机校验，权限与安全回归，真实30×规模性能测试；清理所有假数据。验收：不具开发环境的用户可以按说明安装使用。

**先完成 M0+M1 再扩展，不要为了“全功能大而全”跳过核心测试。**若时间受限先优先 M1/M2，再 M3；公开发布必须补 M4。

---

## 12. UI 文案和状态规则速查

| 情形 | 推荐文案 | 行为 |
|---|---|---|
| 参考未知 | “尚未确认该文件使用的参考序列” | 前往自动匹配 |
| 仅发现候选参考 | “发现可能匹配的参考版本，下载后仍需校验” | 允许下载，不能标已验证 |
| 参考冲突 | “参考序列 MD5 不一致，请勿强制转换” | 阻止相关任务 |
| 深度未计算 | “尚未计算实际测序深度” | 提供测序统计入口 |
| 快速检查通过 | “基本结构检查通过，不代表整份文件完全无损” | 可继续全文件/内容级校验 |
| 进度不可计算 | “正在处理：已写入 X GB，耗时 XX:XX” | 显示阶段与可测数据 |
| 磁盘不足 | “预计剩余空间不足，建议更换输出目录” | 阻止创建任务 |
| 配额用尽 | “今日 BT 上传额度已用尽，相关 BT 任务已暂停” | 暂停 BT，HTTP 继续 |
| 仅移除记录 | “仅从 GenomeDock 移除，原始文件不会删除” | 不触碰原始文件 |
| DEMO 数据 | “示例数据，仅用于界面预览” | 不计入真实统计 |

---

## 13. 官方技术参考与实现核对入口

- Samtools / HTSlib 手册：https://www.htslib.org/doc/
- CRAM 格式标准：https://samtools.github.io/hts-specs/CRAMv3.pdf
- Tauri 2 Windows 分发：https://v2.tauri.app/distribute/windows-installer/
- Tauri 2 Sidecar：https://v2.tauri.app/develop/sidecar/
- aria2 官方手册与 RPC：https://aria2.github.io/manual/en/html/aria2c
- IGV.js：https://igv.org/doc/igvjs/
- fnOS 官方开发者平台：https://developer.fnnas.com/docs/

设计或 API 与官方最新版冲突时，以所采用并锁定版本的官方文档及真实测试为准，不照搬网上未经核实的命令。发布前检查 Samtools/HTSlib/aria2/其他依赖的软件许可证与打包义务。

---

## 14. 最后的产品原则

**GenomeDock 是“专业软件的安全、可理解的本地图形操作层”，而不是重新发明生物信息学算法。**

用户应该不需要懂 CRAM、MD5、samtools、BAM 索引就能完成必要操作；但高级用户随时可以展开参考 contig、技术参数、日志、版本和实际命令摘要。任何来自文件本身推不出的内容，都明确标示“未提供/尚未计算/需要专业解释”，不以 AI 猜测代替数据。
