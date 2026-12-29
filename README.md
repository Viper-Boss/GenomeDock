<p align="center"><img src="apps/desktop/src-tauri/icons/128x128.png" width="96" alt="GenomeDock"></p>

<h1 align="center">GenomeDock</h1>

<p align="center"><b>以热爱，改写生命的边界</b><br><i>Built for love, to redraw the limits of life.</i></p>

<p align="center">
开源、隐私优先的个人基因组数据工具 · Open-source, privacy-first personal genome toolkit
</p>

<p align="center">
  <a href="https://github.com/Viper-Boss/GenomeDock/actions/workflows/ci.yml"><img src="https://github.com/Viper-Boss/GenomeDock/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/Viper-Boss/GenomeDock/releases"><img src="https://img.shields.io/github/v/release/Viper-Boss/GenomeDock?label=release" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-blue" alt="AGPL-3.0"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20fnOS%20%7C%20Docker-555" alt="Platforms">
</p>

<a id="english"></a>

<p align="center">
  <b>简体中文</b> · <a href="README.en.md">English</a><br>
  <a href="https://github.com/Viper-Boss/GenomeDock/releases/tag/v0.1.8">下载 v0.1.8</a> · <a href="#下载安装">安装指南</a> · <a href="docs/USER_GUIDE.md">用户手册</a> · <a href="docs/media/genomedock-film.mp4">观看 66 秒短片</a>
</p>

拿到测序机构交付的一大批文件，先做哪一步？用 **GenomeDock** 在电脑或 NAS 上核对文件、找到对应的参考基因组，再看实际覆盖度和感兴趣的区间。日常操作都可以在图形界面完成，原件留在你指定的位置。

![GenomeDock 浅色工作台](docs/media/incremental/day41.png)

## 第一次使用

1. **登记原件。** 打开「基因组文件」，选本地文件或已授权的 NAS 目录。登记只记录位置和文件信息。按 `Ctrl+K` 可以查找文件、任务和功能。
2. **核对交付。** 在「我的基因组 → 交付验收」导入测序方提供的 SHA-256 清单。[预览读取量与顺序](docs/media/incremental/delivery-review-zh-CN-1280.png)，每批最多 24 份。遇到不一致会停止后续核对。先保留原件，检查文件名、压缩状态和清单来源。
3. **按文件类型选下一步。** 如果只想备份，可以直接考虑 ZIP。要查看比对结果或做质控，请先核对参考版本。计算前检查输出位置与可用空间，提交后到「任务中心」查看进度。

| 手里的文件 | 想做什么 | 入口与注意事项 |
| --- | --- | --- |
| 仪器目录、FASTQ / FQ，含 `.gz` | 原样备份 | 「格式转换」中选择[仪器目录归档](docs/media/incremental/instrument-pack.png)或[原样归档](docs/media/incremental/fastq-zip.png)。检查跳过项，ZIP 只保留入选文件的字节和相对路径，未加密。 |
| 单端或双端短读段 FASTQ | 生成便于浏览的比对文件 | 选择[参考压缩](docs/media/incremental/fastq-cram.png)，指定已校验的 FASTA，生成 CRAM 和 CRAI。读段会重排，头部注释会丢失，请保留 FASTQ 和参考。 |
| CRAM / BAM / SAM | 看覆盖、转换或提取读段 | 先做快速检查。可转换 CRAM ↔ BAM、提取 FASTQ、建立索引。BAM 保存比对信息，从中提取的读段可能无法还原原始 FASTQ。 |
| VCF / VCF.gz / gVCF | 查找个人变异 | 在 VCF 工作台按区间、已有 rsID、类型和质量筛选，导出新的 BGZF VCF。查询前确认坐标所属的参考版本。 |
| FASTA | 导入参考 | 在「参考基因组」校验本地 FASTA。读取 CRAM 时用文件头中各序列的 M5 与参考的 MD5 核对。同名不足以确认匹配，校验不符时请向交付方索取准确版本。 |

[批量核对并打包](docs/USER_GUIDE.md#批量核对并打包) · [归档与参考压缩](docs/USER_GUIDE.md#测序归档与参考压缩) · [换机复查](docs/USER_GUIDE.md#换机或重装后用清单复查) · [核对解包文件](docs/USER_GUIDE.md#核对解包文件)

> **v0.1.8 更新亮点**
>
> 转换前检查 BAM 和 CRAM 文件完整性，转换后核对读段数、顺序及必填字段。亲缘比对默认只使用通过过滤的 VCF 记录。首次通过网页创建管理员需要服务器本地设置码。详见[更新日志](CHANGELOG.md)。

> **v0.1.7 更新亮点**
>
> [芯片与全基因组比对](docs/USER_GUIDE.md#微基因与全基因组比对)支持微基因等格式的实测数据，可直接对照 BAM、CRAM、VCF 或另一份芯片。读段扫描时可查看进度，双方授权后可保存断点。结果页显示候选位点可比率，支持本地导出 PDF。仅供研究，无法确认或排除亲子关系。

> **v0.1.6 更新亮点**
>
> [质控与区间复查](docs/USER_GUIDE.md#质控区间标记与诊断包)支持从覆盖盲区 BED 逐段查看本地比对。系统设置中可预览并保存两档诊断包。4 份[公开参考](docs/BT_DISTRIBUTION.md)经发布方 MD5 复核后固定了 SHA-256，默认走 HTTPS。选择 BT 前请先看[上传额度与隐私边界](docs/DOWNLOAD_LIMITS.md)。
>
> 在「基因组文件」点[文件库体检](docs/USER_GUIDE.md#文件库体检与对比)，找出路径失效、摘要相同或仅大小相同的文件。可跨页选两份对比，确认读取量后逐份复算，也能从详情回看输入和输出任务。
>
> [PR #51](https://github.com/Viper-Boss/GenomeDock/pull/51) 增加了[按原因和原行号查找问题](docs/USER_GUIDE.md#查找清单问题行)、[对照更正后的清单](docs/USER_GUIDE.md#对照更正后的清单)和[保存 HTML 核对单](docs/USER_GUIDE.md#保存交付核对单)。核对单用编号代替文件名，导出前请核对编号对应关系。

## 下载安装

在 [v0.1.8 发布页](https://github.com/Viper-Boss/GenomeDock/releases/tag/v0.1.8) 下载对应安装包和同名 `.sha256` 文件。**升级前请等任务完成，退出旧程序或停止服务。** 同一个应用数据目录只运行一个服务。

| 平台 | 下载文件 | 使用方法 |
| --- | --- | --- |
| Windows 10 / 11 x64 | `GenomeDock_0.1.8_x64-setup.exe` | [核对校验值](#code-signing)后安装。已内置 samtools、BCFtools、bgzip、tabix、Minimap2 和 aria2，无需 WSL。 |
| 飞牛 fnOS x86 | `genomedock_0.1.8_x86.fpk` | 在「应用中心 → 手动安装」上传，设置管理员账号并授权数据目录。 |
| 飞牛 fnOS ARM64 | `genomedock_0.1.8_arm.fpk` | 安装步骤同上。通过桌面图标或 `http://<NAS地址>:17878` 访问。 |

<details>
<summary><b>Docker 从源码部署</b></summary>

先把 [compose.yaml](packaging/docker/compose.yaml) 中的 `/path/to/genomes` 改成主机上的实际目录，容器内路径为 `/genomes`。新安装默认关闭匿名统计，可在首次向导或设置中主动开启。在仓库根目录运行以下命令。

```bash
docker compose -f packaging/docker/compose.yaml up -d --build
```

首次创建管理员前，在服务器上运行 `docker compose -f packaging/docker/compose.yaml exec genomedock cat /data/.service/setup-code`，将一次性设置码填入网页。服务重启后请重新读取。已有管理员直接登录。请勿分享设置码或将其写入日志。

在可信局域网内打开 `http://<主机地址>:17878`。为输出单独准备可写目录，原始数据建议只读挂载。详见[打包与部署](docs/PACKAGING.md)。

</details>

## 用自己的数据回答问题

| 想知道什么 | 在哪里查看 |
| --- | --- |
| 标称 30×，实际测到了多少？ | [全基因组质控](docs/USER_GUIDE.md#基因组工作台)查看实测深度分布和逐染色体覆盖，导出 PDF 或 HTML。点选区间，用本地 IGV.js 查看读段和兼容的变异轨道。 |
| 某个基因附近有什么记录？ | [基因与证据浏览](docs/USER_GUIDE.md#本地基因注释与证据浏览)支持本地 GENCODE 基因搜索和 ClinVar 证据查询。可[批量注释 VCF](docs/USER_GUIDE.md#批量注释个人-vcf)，按档案保存收藏和笔记，对照两版[本地证据](docs/media/incremental/personal-changes.png)。 |
| 两份文件的参考版本不同怎么办？ | [VCF 坐标转换](docs/USER_GUIDE.md#变异归一化与参考版本转换)需要匹配的映射文件，另存被拒记录。BAM / CRAM 需要[重新比对](docs/USER_GUIDE.md#跨参考重新比对)。先看资源预算，再确认任务，可选保存已校验分段供重试。 |
| 想直观看看整套染色体？ | [基因组影室](docs/USER_GUIDE.md#基因组影室)可显示深度、变异密度和收藏位置。也可用合成图案离线制作壁纸，无需导入个人数据。 |

| [3D 染色体示意](docs/media/incremental/chromosomes44.png) | [合成 DNA 艺术画](docs/media/incremental/artwork44.png) |
| --- | --- |
| ![染色体概览](docs/media/incremental/chromosomes44.png) | ![双螺旋壁纸](docs/media/incremental/artwork44.png) |

**研究预览。** 综合质控、参考迁移、变异证据和影室的验证范围见[测试记录](docs/INCREMENTAL.md)。缺失、未覆盖和未匹配均不能解读为正常。[亲缘比对](docs/USER_GUIDE.md#亲子比对与本地-pdf)和[遗传特征](docs/TRAIT_MODELS.md)仅供获授权的个人研究，不用于医学诊断、治疗决策或司法亲子鉴定。

<details>
<summary>更多截图、操作和研究方法</summary>

- **界面** · [深色工作台](docs/media/incremental/night41.png) · [文件库](docs/media/screenshot-files.webp) · [转换](docs/media/screenshot-convert.webp) · [参考库](docs/media/screenshot-references.webp) · [下载](docs/media/screenshot-downloads.webp) · [任务](docs/media/screenshot-jobs.webp)
- **备份** · [批量归档](docs/media/incremental/batch-plan.png) · [选择参考](docs/media/incremental/reference-choice.png) · [校验副本](docs/media/incremental/archive-verify.png) · [离线版本与恢复](docs/USER_GUIDE.md#离线版本与恢复)
- **个人工作台** · [档案与收藏](docs/USER_GUIDE.md#个人变异档案与收藏) · [位点证据](docs/media/incremental/personal-locus.png) · [染色体概览](docs/USER_GUIDE.md#染色体概览与个人变异汇总) · [年度回顾](docs/media/incremental/personal-year.png)
- **研究方法** · [亲权指数与频率库](docs/USER_GUIDE.md#亲权指数与频率库) · [分相与零计数](docs/PHASED.md) · [多基因评分](docs/POLYGENIC.md) · [身高校准](docs/HEIGHT_PGS.md) · [眼色校准](docs/IRIS_CN.md)

</details>

### 微基因与 30× 全基因组比对（研究预览）

芯片与 BAM / CRAM 直接比对时，可查看[扫描进度和预计剩余时间](docs/media/incremental/chip-progress.png)。双方授权保存断点后，重启也能接着已完成的染色体继续。结果页的[候选位点可比率](docs/media/incremental/chip-coverage.png)展示双方能比较多少位点，以及哪些位点因质量不足或没有记录而被排除。

打开「亲子比对 → 微基因 / 其他芯片 → 芯片 + BAM / CRAM」。预检微基因基础版原始分型表，核对参考版本、正链和实测来源，选择另一人的已登记单样本比对文件和已验证参考。无需先生成 VCF。也可改用已有 VCF 或第二份芯片。按染色体查看共有位点、核对过滤原因，在本地导出汇总 PDF。合成样本已验证，不能据此确认或排除亲子关系。[文件要求与示例](docs/USER_GUIDE.md#微基因与全基因组比对)

## AI 接管模式

默认打开手动工作台。点击顶部「AI 接管模式」翻到独立对话页，试试下面这句话。

> 把双端 FASTQ 压缩为 CRAM，再做综合质控，画图出 PDF。

本地指令支持有限的中英文操作，**无需 API 密钥**。你选择文件、参考和输出位置，分别确认归档与质控，查看图表后再保存报告。返回手动界面后，已提交的任务仍可在任务中心查看。

| [对话入口](docs/media/incremental/assistant-home.png) | [质控图表](docs/media/incremental/assistant-followup.png) |
| --- | --- |
| ![深色对话工作区](docs/media/incremental/assistant-dark.png) | ![合成数据的质控结果](docs/media/incremental/assistant-followup.png) |

如需模型建议，在「系统设置 → AI 与 API」中[设置自己的 API](docs/USER_GUIDE.md#设置自己的-api)。可选 OpenAI、DeepSeek、Ollama 或兼容服务。软件不附带账户或密钥。测试连接会发起真实请求，可能收费。模型只接收固定任务标签和必要配置，不能自行选样本或运行工具。发送前可查看标签，也可改用本地指令。[对话与隐私](docs/PRIVACY.md#对话与自填-api)

## 隐私与安全

- 个人基因组文件、路径、对话原文和分析结果留在你的电脑或自管 NAS。导出的报告和校验清单请妥善保管。
- 「系统设置 → 隐私与统计」可以关闭匿名统计。24 小时、30 天、90 天的数字表示 NKN 订阅地址数，不能据此推算实时在线人数。
- 开启**完全离线模式**会停用统计、下载引擎和模型请求，包括 Ollama。请事先备好参考、索引和所需工具。BT 仅用于公开参考数据。
- 桌面服务监听 `127.0.0.1`。NAS 需要登录，远程访问请使用可信 HTTPS。详见[隐私政策](docs/PRIVACY.md)和[安全说明](docs/SECURITY.md)。

<a id="code-signing-policy"></a>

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
usage statistics described in the [privacy policy](docs/PRIVACY.md), which are off on new installations
and can be enabled during first-run setup or changed at any time in Settings. 见 [隐私政策](docs/PRIVACY.md)。

以 v0.1.8 为例，在下载目录打开 PowerShell，执行以下命令。请将完整结果与同名 `.sha256` 文件比较。若不一致，请停止安装。

```powershell
Get-FileHash .\GenomeDock_0.1.8_x64-setup.exe -Algorithm SHA256
```

## 从源码构建

准备 Rust stable、Node.js 22 和 pnpm 10。先按[打包指南](docs/PACKAGING.md)准备[外部工具](packaging/engines/)，把示例路径换成本机目录。下列命令在仓库根目录运行，服务只监听本机 `http://127.0.0.1:17878`。

```bash
pnpm -C apps/web install --frozen-lockfile
pnpm -C apps/web build
cargo test
cargo run -p genomedock-server -- serve --bind 127.0.0.1 --root /path/to/genomes --port 17878
```

[架构决策](docs/ADR-001.md) · [HTTP API](docs/API.md) · [开发计划](docs/PLAN.md) · [版本记录](CHANGELOG.md) · [宣传片源码](promo/)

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

## 许可

Copyright (C) 2026 Viper-Boss and GenomeDock contributors.

[GNU AGPL-3.0-only](LICENSE) · [第三方组件声明](THIRD_PARTY_NOTICES.md)
