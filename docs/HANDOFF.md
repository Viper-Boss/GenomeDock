# GenomeDock 交接文档 / Handoff

> 当前源码 **v0.1.8**，包含 #58 及后续完整性、隐私和登录保护更新。详见[本地验证记录](INCREMENTAL.md)和 [GitHub Releases](https://github.com/Viper-Boss/GenomeDock/releases)。
> 接手的人（或 AI 助手）请先完整读完本文，再读 [README](../README.md)、[SPEC](SPEC.md)、[SECURITY](SECURITY.md)。

---

## 0. 三十秒速览

- **项目**：开源（AGPL-3.0-only）、隐私优先的个人基因组数据工具。它把 samtools / HTSlib / aria2 做成图形界面，用来管理 CRAM / BAM / VCF：登记文件、按 MD5 精确匹配参考基因组、格式转换、建索引、做统计、下载参考基因组。**数据只在用户本机或 NAS 上处理，从不上传。**
- **平台**：Windows 桌面版（Tauri，NSIS 安装包）、飞牛 fnOS（x86 / ARM64 的 `.fpk`）、Docker。
- **仓库**：https://github.com/Viper-Boss/GenomeDock（主分支 `main`）
- **历史版本**：
  - [v0.1.0](https://github.com/Viper-Boss/GenomeDock/releases/tag/v0.1.0)：首个公开版本。
  - [v0.1.1](https://github.com/Viper-Boss/GenomeDock/releases/tag/v0.1.1)：加入区块链赞助地址。
  - v0.1.2 和 v0.1.3 已发布，Windows 安装包仍未做代码签名。
- **状态**：#24、#26、#27、#28、#29、#30、#31 至 #41 已合并。0.1.4 包含实验预览功能，包括 GENCODE 推荐版、基因详情与个人变异汇总、染色体概览。升级 GENCODE 前核对 EMBL-EBI 清单、文件大小、SHA-256 和完整 GTF 导入，见验证矩阵。分段恢复、资源预算和比对前后报告仍为实验预览。可用 cargo test -p genome-service --test realign -- --nocapture 在已配齐工具的环境检查取消、服务重启和损坏分段重算。重新比对测试还需 Minimap2 2.31-r1302，可设置 GENOMEDOCK_MINIMAP2。设置 GD_TEST_ENSEMBL 指向包含两个原始 Ensembl .chain.gz 的目录会额外校验真实映射，否则使用合成映射。VCF 归一化和参考版本转换为实验预览。执行真实迁移集成测试时将 GD_TEST_PICARD 指向与清单 SHA-256 一致的 Picard 3.5.0 JAR，提供 Java 17+、samtools 和 BCFtools 1.19+。CI 强制执行。后续增量详见 [验证矩阵](INCREMENTAL.md)，发布前需复核安装版和 NAS。

---

### v0.1.7 芯片与测序数据比对

使用[操作指南](USER_GUIDE.md#微基因与全基因组比对)和[合成验证记录](INCREMENTAL.md)复测。芯片比对限双方授权的本地研究，禁止输出亲子判定。断点默认关闭，更改过滤规则、工具调用或存储格式时须更新断点绑定版本。完整 30× 实际吞吐、不同批次的导出和真机兼容性仍待核实。

### v0.1.6 文件库与本地复查

#51 已合并，包含清单问题定位、更正对照及 HTML 核对单。#52 增加文件库体检、双文件校验和任务履历。#54 增加覆盖图表、区间标记、参考下载保护和本地诊断包。前后端须一起更新，无数据库迁移。使用合成工作区验收，详见[文件库验收](INCREMENTAL.md#文件库验收)。不要把登记摘要作为当前文件或独立备份的证明。

### v0.1.5 升级与对话预览

#44 基因组影室、#45 个人工作台和测序归档、#47 对话模式与启动互斥已合入。前后端一起升级，无新增数据库迁移。先等任务结束并退出旧版。新版会在打开数据库和恢复任务前锁定数据目录，请保留 `.service/.instance.lock`。旧版不检查这个锁，不能与新版共用正在使用的数据目录。

默认手动工作台。对话设置入口在「系统设置 → AI 与 API」及对话页。保持无内置密钥、无持久化聊天记录、每次确认标签、完全离线禁用所有模型接口。本地命令、任务与报告使用现有鉴权接口，模型返回值不包含可执行参数。见[指南](USER_GUIDE.md#ai-接管模式)、[隐私说明](PRIVACY.md#对话与自填-api)、[接口](API.md#对话规划与推荐)和[验证边界](INCREMENTAL.md#对话与自填-api)。修改操作或候选项请同时更新 `assistant.rs`、Web 的 `intent.ts`、`guidance.ts` 和前后端回归。只用合成输入。不要把供应商密钥、个人路径、测序数据、实际账户或生产截图写入仓库。

## 1. 红线（任何修改都不能违反）

1. **不上传任何个人数据**：基因数据、文件名、路径、用户名、硬件信息都不许发出去。BT 只用于公开参考数据，私人文件永不做种。
2. **原始文件只读**：只登记路径，从不复制、移动、修改、删除用户的原始文件。所有输出先写 `.part` 临时文件，校验通过后再原子改名。
3. **参考基因组 fail-closed**：按每条序列的 MD5（M5）精确匹配。名称相同但内容不同时，**拒绝转换**。
4. **不提供医疗诊断或建议**，界面和文档都不能暗示有医疗用途。
5. **任何新增的联网行为，都必须同步更新 [PRIVACY.md](PRIVACY.md)**，并且能被用户关闭。目前唯一的后台联网是 NKN 匿名使用人数统计（见第 5.2 节）。
6. **外部工具一律用参数数组调用**，不经过 shell。
7. **不改写 Git 历史、不强制推送**，改动一律走 PR 合并进 `main`。历史曾在 2026-09-27 由仓库主人亲自重写过一次，见第 7 节。
8. **不要修改** `apps/desktop/src-tauri/tauri.conf.json` 里的 `productName`、`publisher`、`mainBinaryName`。它们影响安装路径、用户数据位置，以及将来的签名配置。
9. **赞助收款信息**（二维码、区块链地址）改动前必须按第 5.6 节的流程核验。

---

## 2. 仓库结构

| 路径 | 内容 |
|---|---|
| `crates/genome-core` | 数据模型、格式识别（魔数）、SAM 头解析、参考基因组匹配、错误类型 |
| `crates/genome-storage` | SQLite 存储（rusqlite），迁移脚本 |
| `crates/genome-tools` | 调用 samtools / bgzip / tabix |
| `crates/genome-download` | aria2 RPC、BT 配额、URL 安全检查（防 SSRF）、种子制作 |
| `crates/genome-nkn` | NKN 匿名统计：身份、交易构造与签名（与官方 Go 实现逐字节对照测试）、RPC、节点发现 |
| `crates/genome-service` | 业务层：文件、参考、任务调度、下载、资源监控、NKN 调度、设置 |
| `crates/genome-api` | Axum HTTP API，把前端 `apps/web/dist` 编译进二进制 |
| `apps/server` | NAS / Docker 用的服务端程序 `genomedock-server` |
| `apps/web` | Vue 3 + Pinia + vue-i18n 前端（中英文、深浅色主题） |
| `apps/desktop` | Tauri 2 桌面壳，Windows NSIS 安装包（含隐私说明页和统计开关） |
| `packaging/fnos` | 飞牛 fpk：manifest、安装向导（含统计开关）、启停脚本 |
| `packaging/docker` | Dockerfile 与 `compose.yaml`（本地构建，镜像没有发布到镜像仓库） |
| `packaging/engines` | samtools / aria2 固定版本和 SHA-256（`versions.env`）及构建脚本 |
| `packaging/signpath` | SignPath 签名配置，**目前停用**（见第 5.1 节） |
| `promo/` | 宣传片工程（Remotion）和配乐合成脚本 |
| `docs/` | 用户指南、隐私、安全、架构决策（ADR-001）、API、打包、NKN、路线图（PLAN）等 |
| `docs/media/` | README 用的截图、预告动图、宣传片、收款码 |
| `.github/workflows/ci.yml` | 每次推送都跑：Rust 格式检查 / clippy / 测试（真实 samtools 和 aria2）、Web 类型检查 / 测试 / 构建、桌面端编译 |
| `.github/workflows/packages.yml` | 构建 Windows 安装包、两个 fpk、Docker 镜像；推送 `v*` 标签时生成草稿 Release |

---

## 3. 开发与验证

环境要求：Rust stable（zip 9.10.1 要求 ≥ 1.89，使用当前 stable）、Node.js 22、pnpm 10。运行时需要 samtools / bgzip / tabix / aria2c，可以放在 PATH 里，也可以用 `--engine-dir` 指定目录。

```bash
# 提 PR 前必须全部通过（CI 跑的是同一套）
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test
pnpm -C apps/web install && pnpm -C apps/web typecheck && pnpm -C apps/web test && pnpm -C apps/web build

# 本地运行服务端（先构建前端，因为前端是编译进二进制的）
pnpm -C apps/web build
cargo run -p genomedock-server -- serve --data-dir ./gd-data --root /path/to/genomes --port 17878
# 浏览器打开 http://localhost:17878，首次创建管理员须使用服务数据目录中的 .service/setup-code

# 前端热更新开发（会把 /api 代理到 17878 端口）
pnpm -C apps/web dev

# 桌面安装包（Windows 上）
pnpm -C apps/desktop install && pnpm -C apps/desktop tauri build
```

**测试环境的坑：**
- 软件默认要求磁盘剩余空间大于 **5 GiB**（设置项 `low_water_bytes`），否则会拒绝转换任务。云沙箱磁盘小的时候，e2e 测试里的 CRAM 转换会因此失败，这不是代码 bug，清一下 `target/debug/incremental` 之类的缓存就好。
- 很多云沙箱连不上 NKN 网络，所以 NKN 相关逻辑只能用模拟节点测试。

**更新 README 截图的方法**：用演示数据（随机生成一个小参考序列，模拟测序 reads，用 samtools 转成 BAM / CRAM，再生成一个小 VCF）启动服务端。然后用 Playwright 调接口：创建管理员 → 完成首次向导 → 登记文件 → 导入参考 → 跑几个任务。最后逐页截图，转成 1600×1000 的 WebP 存进 `docs/media/`。

两点注意：
- 主题和语言保存在服务端设置里（`PUT /api/v1/settings/general`），只改浏览器 localStorage 没用。
- 页面有一条 SSE 长连接一直开着，Playwright 不要用 `networkidle` 等待，改用 `load` 加固定等待。

---

## 4. 发布流程

1. 从最新 `main` 拉分支，改版本号（**四处必须一致**）：
   - `apps/desktop/src-tauri/tauri.conf.json` 的 `version`
   - 根目录 `Cargo.toml` 的 `[workspace.package] version`，改完运行 `cargo update -w` 更新 `Cargo.lock`
   - `apps/web/package.json`、`apps/desktop/package.json` 的 `version`
2. `CHANGELOG.md` 把 `## Unreleased` 改成 `## x.y.z — 日期`。
3. 走 PR 合并，等 CI 通过。
4. `git tag vX.Y.Z && git push origin vX.Y.Z`，这一步会触发 `Packages` 工作流。Windows 构建大约 10 分钟，属于正常现象。
5. 工作流自动生成**草稿** Release。检查附件：
   - `GenomeDock_<版本>_x64-setup.exe` 及其 `.sha256`
   - 飞牛 x86 和 arm 两个 `.fpk`
   
   然后手动上传 `docs/media/genomedock-film.mp4`。
6. 说明里保留“未签名，SmartScreen 点‘更多信息 → 仍要运行’”的提示，再贴 CHANGELOG 对应段落，正式发布。
7. 如果构建失败：修复走 PR，然后删掉旧标签（`git push origin :refs/tags/vX.Y.Z && git tag -d vX.Y.Z`）重新打。

---

## 5. 关键决定与原因（改之前先问仓库主人）

### 5.1 不做 Windows 代码签名
- 仓库主人决定**暂不签名**。README 的 “Code signing” 一节已说明未签名，并附带 `.sha256` 校验方法。
- SignPath Foundation 的签名流程**完整保留但处于休眠状态**：
  - `packages.yml` 里的签名步骤，在仓库没有配置 `SIGNPATH_API_TOKEN`（Secret）和 `SIGNPATH_ORGANIZATION_ID`（Variable）时自动跳过，照常出未签名安装包。
  - 相关文件：`packaging/signpath/artifact-configuration.xml`、`docs/CODE_SIGNING.md`、`docs/SIGNPATH_APPLICATION.md`（申请步骤和可以直接复制的申请表答案）。
- 以后想签名：按 `docs/SIGNPATH_APPLICATION.md` 申请，获批后在 GitHub 填上上面两项配置即可，代码不用改。之后每次发版，要在 SignPath 网页上手动批准两个签名请求。

### 5.2 匿名使用统计（NKN）默认关闭
- 新安装和未记录选择的旧安装都保持关闭。仅首次启动向导或「设置 → 隐私与统计」中明确启用才视为同意。升级保留已保存的选择。完全离线会关闭统计，恢复联网后需另行开启。
- 首次启动只在本机生成随机身份。启用统计并完成向导后，程序约每 24 小时向三个 NKN 主题提交订阅。订阅约在 2 / 31 / 91 天后过期。页面按订阅地址数估算近 24 小时、30 天、90 天的使用情况。公钥和主题名会公开上链，节点可见公网 IP。
- Windows 安装程序询问是否保留设置，选择“否”会关闭统计。静默安装保留设置。飞牛安装向导可勾选“关闭已开启的匿名统计”。Docker 示例保留原有设置，可主动指定 `GENOMEDOCK_USAGE_STATS=off`。
  - 主动拒绝时写入 `usage-stats.off`。服务启动时按文件路径和修改时间识别新标记，每个标记只处理一次。缺少标记或设置环境变量为 `on` 都不能授权统计。
- 签到后程序会轮询 `getsubscription`，确认上链后才刷新人数；5 分钟内没上链就会在一小时内重试。
- 节点选择顺序：用户在设置里填写的节点 → 环境变量 `GENOMEDOCK_NKN_RPC` → 从邻居节点自动发现并缓存（`nkn_nodes.json`）→ 内置种子节点。
- 细节见 [NKN_STATS.md](NKN_STATS.md) 和 [PRIVACY.md](PRIVACY.md)。

### 5.3 路线图的表述
- 路线图共 8 个阶段：基因数据工作台（已完成）→ 从基因看容貌 → 遗传风险 → 个体化人造血液 → **体外器官再生**（仓库主人明确要求：用自己的细胞在实验室培育，不借助动物、不伤害任何生命）→ 身体焕新 → 超越寿命 → 飞向星辰大海。
- 所有地方都必须附带说明：这是**长期愿景，需要科研突破、伦理审查和法律许可，不是承诺**。
- **不要写**：“捐款能让你永葆青春”这类对捐款人的个人回报承诺，以及克隆人、无脑克隆体之类的内容（涉及法律和伦理风险，也容易被平台下架）。

### 5.4 赞助页
- 位置：左侧“赞助作者”按钮 → `apps/web/src/views/SponsorView.vue`。这是深色影院风格的滚动故事页，深浅主题下都保持深色，是有意为之。
- 内容包括：一封信、四章路线图、¥2 / $1 的赞助请求、支付宝和微信收款码、区块链地址、赞助者权益（付款备注留邮箱，新功能内测时优先邀请）。
- 配置在 `apps/web/src/sponsor.config.ts`：
  - `SPONSOR_INTL_URL`：海外赞助链接，目前为空，页面上不显示；
  - `SPONSOR_CRYPTO`：区块链地址列表。
- 收款码图片在 `apps/web/src/assets/sponsor/`，README 用的副本在 `docs/media/`。

### 5.5 宣传片
- `docs/media/genomedock-film.mp4`：66 秒，1080p，中英双语字幕，18 MB 分享版。源码在 `promo/`（Remotion），说明见 [promo/README.md](../promo/README.md)。
- 配乐由 `promo/music/score.py` 用 numpy 从零合成：F 小调，112.5 BPM，每小节正好 64 帧，所有转场卡在小节线上，**没有使用任何采样或版权音乐**。
- 画面风格参考了一部第三方的宇宙题材短片，但**只借鉴镜头语言**，没有使用对方的内容和标识。**不要把参考素材放进仓库**：曾经误传过一次，已从历史中清除。
- 高画质原始版（48 MB）和 29 MB 版不在仓库里，仓库主人本地有备份；丢了可以用 `cd promo && pnpm render` 重新生成。

### 5.6 修改收款信息的核验流程（必须执行）
区块链地址填错一个字符，钱就找不回来。任何改动都要做到：
1. 仓库主人给的文字，要和钱包截图里二维码**解码出来的内容**逐字一致。
2. 通过各条链自己的校验：
   - TRON：base58check，前缀 `0x41`
   - BTC：bech32
   - ETH：EIP-55 大小写校验
   - SOL：base58 解码后为 32 字节（SOL 地址本身没有校验码）
3. 软件渲染出的二维码、README 里的二维码图片，都要**解码回原地址**再比对一次。

当前地址（2026-09-27 已按上述流程核验）：

| 币种 | 网络 | 地址 |
|---|---|---|
| USDT | TRC20 (Tron) | `TEwbANy1Mo3DFdT6CMphgjU511LzbCoQsm` |
| BTC | Bitcoin | `bc1q8m5fp9jgmve8sjva2cfdwhs3pc65723nezrc3v` |
| ETH | Ethereum | `0x9d955292BD72904fB5D5D9A147250A625f80c6E5` |
| SOL | Solana | `24BL4HqrJUdDzg6fu3yk4Qi5oh6utRUWEQitpCa5HgwS` |

---

## 6. 还没在真实环境验证的（优先处理）

| # | 事项 | 怎么验证 |
|---|---|---|
| 1 | Windows 安装包在真机上安装 | 安装时是否出现隐私说明页；选“否”后，设置里是否显示统计已关闭；自带的 samtools 能否完成一次 CRAM→BAM |
| 2 | 飞牛 fpk 在真机上安装 | 安装向导里的统计开关是否生效；桌面图标能否打开；能否登记 NAS 上的文件 |
| 3 | NKN 统计在真实网络上的表现 | 开着软件等 1–2 分钟，看“设置 → 隐私与统计 → 本机签到”是否变成“已上链”，人数是否 ≥ 1。节点发现依赖 `getneighbor` 返回 `addr` 和 `jsonRpcPort` 字段，这一点只按官方源码推断过，没有实测 |
| 4 | 真实 30× 全基因组数据 | CRAM 15–20 GB。检查 CRAM→BAM 的耗时、磁盘空间估算是否准确、资源监控是否正常 |
| 5 | 参考基因组下载 | v0.1.6 默认官方 HTTPS。仅允许在已核验的公开参考上逐次确认 BT，需分别验证 HTTPS 和自愿开启的 Web Seed 下载。见 [下载限制](DOWNLOAD_LIMITS.md) |

---

## 7. 已知问题和遗留事项

- **合并请求 #1 仍然引用旧提交**：误传的 `9月27日.zip` 已从 `main` 和开发分支的历史里彻底删除（2026-09-27 由仓库主人强制推送）。但 GitHub 会永久保留 PR #1 的引用，从那个页面还能翻到。要彻底删除，需要仓库主人到 https://support.github.com 申请移除缓存。
- **所有旧克隆都已失效**：2026-09-27 之前的克隆和新历史对不上，必须重新克隆，不能直接 pull。
- **依赖安全提示**：Linux 桌面版使用本地修补的 glib 0.18.5，详见[安全说明](SECURITY.md)。升级 Tauri / GTK 时重新核实依赖树。继续跟踪停止维护的编译依赖 proc-macro-error。
- **Docker 镜像没有发布到镜像仓库**，用户需要先下载源码再本地构建。可以考虑发布到 GHCR。
- **可视化浏览为实验预览**。固定 IGV.js 3.8.10，构建时作为独立资源打包。升级后必须复核离线请求、区间边界、缩放、窄屏及沙箱，检查随包许可证。

---

## 8. 建议的下一步

1. 把第 6 节的真机验证做完，发现问题就修。
2. 在安装版和 NAS 复核 IGV.js 区间预览与大文件分析工作流。
3. （可选）把 Docker 镜像发布到 GHCR，README 改成直接拉取镜像。
4. （可选）用户多了、有人反馈报毒时，再启用 SignPath 签名（见第 5.1 节）。
5. 界面有较大改动时，更新 README 截图（方法见第 3 节）。

---

## 9. 历史记录

| PR | 内容 |
|---|---|
| #1 | 首次合并：全部代码、打包、NKN 修复、赞助页、宣传片、README |
| #2 | vitest 安全升级 |
| #3 | 文档改为“未签名”，准备发布 v0.1.0 |
| #4 | 区块链赞助地址（USDT / BTC / ETH / SOL） |
| #5 | 发布 v0.1.1 |

更完整的变更见 [CHANGELOG.md](../CHANGELOG.md)。构建和发布**不需要任何 Secret**；只有将来启用签名时才需要配置 SignPath 的两项（见 5.1）。

## 本地研究预览

#33 合并到 c0a39cf，main 的 CI、代码扫描和 Packages 已通过。后续档案迁移 003 会更新本地数据库，试用前备份应用数据，旧版不读取较新 schema。不要把用户数据库或报告放入仓库。个人档案与亲子比对独立授权。测试时用合成样本并安装 samtools、BCFtools。参阅[验证矩阵](INCREMENTAL.md)和[研究边界](USER_GUIDE.md#亲子比对与本地-pdf)。未做真实人群验证，禁止从共享计数推断身份或亲子概率。

## 频率库、指数和个人位点

#34 已合入 main（a89ab3c）。升级至迁移 004 前请备份数据库。内置表编译进服务，自定义表保存在 SQLite。审查时核对[计数来源](FREQUENCIES.md)、[完整面板限制](USER_GUIDE.md#亲权指数与频率库)及[合成例验证](INCREMENTAL.md)。Linux 配有 samtools 和 BCFtools 时运行真实工具测试。使用合成 VCF，勿提交本机参考序列、个人样本、报告或数据库。

## 扩展人群频率和模型

#35 合并到 3082cd4。本轮不升级数据库或应用版本。内置数据由 phase3.json 和原 GD21 快照构建。请保留旧指纹，单独验证新版本。更新个人模型时复核[已知限制](TRAIT_MODELS.md)及[测试范围](INCREMENTAL.md)。不得把预测接入未授权的分析、身份判定或医疗决策。

## 固定子集和六项报告

#36 合并到 59401ef。保留顶层 GD110 的空累计值，单独处理 subset 并复核 GD22，见[频率库](FREQUENCIES.md)。瞳色预测响应升级为第 3 版，旧客户端需同步更新。综合导出须逐次明确授权，单主题授权不能复用。服务端与客户端一起部署，无数据库迁移。回归和限制见[验证记录](INCREMENTAL.md)。

## 连锁研究与九项报告

#37 合并到 b2047a4。升级应用前后均无需数据库迁移。两位点汇总不入库，GD22 CPI 与联合 PI 始终分开。旧版导出请求仍只读六项，九项必须发送 extended 并有相应授权。EUREYE 对照在网页计算，服务端瞳色第 3 版分数保持不变。[外部复核](TRAIT_MODELS.md)显示不能直接替换个人得分。保留测试中的汇总计数，勿提交真实分型或个人报告。

## GD110 与多位点评分

#38 已合并为 e2ddbe0。前后端一同更新，无数据库迁移。验证两份实际压缩包时把 GD_TEST_RECOMBINATION 指向含 plink.GRCh37.map.zip 和 plink.GRCh38.map.zip 的测试目录。不要提交压缩包、参考序列、个体档案、汇总输入或用户报告。地图请求与样本请求分离，离线只读本地投影。九项 PDF 新增 polygenic 显式授权。眼睛颜色本地分段对照独立于欧洲表。[操作](USER_GUIDE.md) · [联合模型](FREQUENCIES.md) · [评分](POLYGENIC.md) · [验证](INCREMENTAL.md)。

合并 #39 到 d89129b 后，加入[分相快照](PHASED.md)、[中国瞳色研究与本地校准](IRIS_CN.md)和[独立身高模型](HEIGHT_PGS.md)。不需要数据库迁移。不随安装包分发权重。维护者更换数据前须复核参考方向、模型许可、摘要与三份说明中的验收条件。

合并 #40 到 c48b2ad 后，本轮升级工作台、导航、搜索与移动端，加入内置 GD110 零计数敏感性研究和独立的本地成年身高校准。前后端需同步更新，无数据库迁移。已合入 0.1.4。参见[验收记录](INCREMENTAL.md#工作台与研究工具更新)。
