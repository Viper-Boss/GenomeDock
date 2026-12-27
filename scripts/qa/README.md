# 本地端到端检查

先构建 Web，再编译包含最新界面的服务端。检查脚本均从仓库根目录运行，要求 Node.js 22 或更新版本，使用已安装的 Playwright 和 Chromium，无需为项目添加依赖。只使用本机测试数据，不要指定个人测序文件。

| 环境变量 | 指向 |
| --- | --- |
| `GD_QA_SERVER` | 已编译的 `genomedock-server` 可执行文件 |
| `GD_QA_SAMTOOLS` | 本机 samtools 可执行文件 |
| `GD_QA_CHROMIUM` | Chromium 或 Chrome 可执行文件 |
| `GD_QA_PLAYWRIGHT` | 已安装的 `playwright` 模块目录 |
| `GD_QA_MINIMAP2` | FASTQ 打包检查必需，本机 Minimap2 2.31-r1302 可执行文件 |
| `GD_QA_SHOTS` | 归档、复查和任务历史检查可选，保存合成截图的目录 |
| `GD_QA_CHR21` | 可选，本地公开参考 FASTA，见下文 |
| `GD_QA_BCFTOOLS` | 可选，本机 bcftools 可执行文件 |

公共模块 `local-session.mjs` 用随机密码和系统分配的回环端口启动临时服务，关闭使用统计、开启离线模式并阻止浏览器访问外部来源。退出时清理测试进程与临时目录。测试失败返回非零退出码，只报告失败阶段。

## FASTQ 归档与参考压缩

运行 `node scripts/qa/read-pack.mjs`。在 Windows PowerShell 中可使用以下示例，按本机安装位置设置环境变量。示例假设浏览器、samtools 和 Minimap2 均可通过 PATH 找到。

```powershell
$env:GD_QA_SERVER = (Resolve-Path .\target\debug\genomedock-server.exe).Path
$env:GD_QA_SAMTOOLS = (Get-Command samtools.exe).Source
$env:GD_QA_MINIMAP2 = (Get-Command minimap2.exe).Source
$env:GD_QA_CHROMIUM = (Get-Command chrome.exe).Source
$env:GD_QA_PLAYWRIGHT = (Resolve-Path .\node_modules\playwright).Path
node scripts/qa/read-pack.mjs
```

脚本生成两份序列名称和长度相同、内容不同的合成 FASTA，从归档表单分别导入并检查逐序列 MD5。只有手动选择已验证结果后才可切换参考。在空文件库中从打包界面登记一份单端 FASTQ 和 gzip 双端 R1/R2，实际提交四种打包组合。单端 ZIP 留空参考，双端 ZIP 故意记录与比对不同的参考，用于核对清单严格遵循用户选择。两次 CRAM 分别使用对应的参考，并验证重新确认与自定义输出名。

- ZIP 逐项比对解压字节、压缩方式及清单，检查归档没有额外的 FASTA 或原始路径。
- CRAM 检查登记结果、文件头与所选参考的 MD5、比对位置、读段及质量值，用 samtools 解码并通过 CRAI 查询有读段和无读段的区间。
- 在任务详情展开核对来源、参考、产物和索引的 SHA-256，检查 390 和 1380 像素布局。再次提交同名 ZIP 应返回 409，原产物及所有测试输入的 SHA-256 保持不变。
- 故意颠倒带端标记的 R1 和 R2。任务应失败，无成功结果卡片、错误中无路径或读名、磁盘无半成品。点击「核对输出」检查计划路径确实没有文件，单独请求才显示位置。
- 检查键盘打开文件框、Tab 与 Shift+Tab 不回到背景、Esc 回焦且保留已选读段。

默认不输出截图。若设置 `GD_QA_SHOTS`，在该目录保存选择参考、双端 ZIP 和 CRAM 的表单、摘要折叠状态下的结果卡片及备份复查过程。目录可以尚未创建，遇到同名 PNG 会停止，不覆盖原文件。

## 仪器目录归档

运行 `node scripts/qa/instrument-pack.mjs`，仅需表中前四个环境变量。脚本用任意合成字节模拟七种文件后缀，不测试信号解析。导入一份合成 FASTA，选择参考并扫描测试目录，在确认后添加新文件。旧预览提交应返回 409，不创建产物，重新扫描和确认后才能继续。

- 检查来源目录下禁止输出、跳过点文件及隐藏子目录、忽略无关文件。ZIP 应只含八个目标文件与清单，包含中文子目录及不同目录中的同名文件。
- 核对压缩方式、原始字节、CRC、逐项 SHA-256、所选参考摘要与产物摘要，检查源文件保持不变、预览和结果不含来源路径、浏览器无外部请求。
- 在支持大小写别名的 Windows 卷上，输入与磁盘拼写大小写不同的来源目录。再次提交同名归档应被拒绝，改名后不选参考应成功，原产物保持不变。
- 检查 390 和 1380 像素布局。可选 `GD_QA_SHOTS` 保存 `instrument-form.png` 和 `instrument-result.png`，遮盖两处绝对路径、保持摘要折叠，遇到同名截图停止。

## 换机后的清单和参考原件

使用与 `read-pack.mjs` 相同的工具运行 `node scripts/qa/portable-backup.mjs`。创建并关闭首个隔离工作区，使用浏览器实际下载校验清单和参考恢复记录。只把合成数据、ZIP、CRAM、索引和清单带到第二套空数据库，不沿用账号、浏览器配置、任务或参考 ID。

检查 ZIP 和 CRAM 清单的选择和粘贴、配错的 JSON、改名与更换换行的 FASTA、等长 CRAI 损坏、无外部页面请求、任务响应脱敏、文件不变及 360/768/1380 像素布局。可选截图为 `portable-reference.png` 和 `portable-result.png`。

## 归档路径与备份复查

FASTQ、仪器和换机脚本共用 `archive-checks.mjs`，无需另行运行。

- 检查创建任务、详情、列表、任务事件与请求参数没有来源和输出路径。主动查看输出路径时仅请求一次，核对实际文件，隐藏后在结果卡 DOM 中不可见。
- 浏览器确认下载前检查取消和访问次数。用独立计算的成品与索引 SHA-256、文件名及参考信息核对下载内容，参考 JSON 不得包含任何名称和路径。
- 对 ZIP 与 CRAM 的原输出和测试副本发起复查，核对与原任务的关联、字节数和索引大小。未授权位置应返回 403，缺少 CRAI 返回 404，长度变化返回 409。
- 只改动临时副本，在保持大小不变的情况下分别更改 ZIP 或 CRAI 的一个字节。复查应失败并提示校验不一致。复查前后再次计算各文件摘要，确认原件与副本都未被复查任务写入。
- 检查从复查结果返回原归档任务、390 和 1380 像素布局。若设置 `GD_QA_SHOTS`，额外保存 `check-<任务类型>-copy.png`、`-match.png` 和 `-mismatch.png`，仅截取复查面板和结论。

## 可选的长任务历史检查

单独运行 `node scripts/qa/job-history.mjs`，只需表中前四个环境变量。脚本在临时服务中使用正常 API 创建一个合成仪器归档、102 次复查和一个对照用 SHA-256 任务。核对归档分类的 103 项在六页中没有重复或遗漏，并确认原归档已经不在最近 100 项中。

浏览器直接打开该归档、刷新任务详情、用键盘翻页，再从复查结果返回原任务，验证当前分类及页码不丢失。检查窄屏布局、链接不含路径及输入和归档摘要保持不变。可选 `GD_QA_SHOTS` 生成 `history-original.png`、`history-check.png` 和 `history-mobile.png` 三张合成截图。

## 多标签页退出

运行 `node scripts/qa/session-close.mjs`，仅需表中前四个环境变量。脚本创建临时管理员账号和一个合成 VCF，用同一浏览器上下文打开两个标签页。输入错误原密码时应收到 403，且两页仍可访问。两页产生真实错误通知后，在第二页退出，第一页面不做交互，应在 20 秒内自动回到登录页。

检查两页均无工作区内容或旧通知、事件流没有反复收到 401，然后使用原密码重新登录并检查文件和事件流。密码只用于本次临时服务，不打印、不截图。

## 个人工作台

运行 `node scripts/qa/personal-workspace.mjs`。默认生成合成 BAM 和 VCF，核对逐位深度、缺口筛选、BED3 下载、年度统计和静态 HTML，并检查 390 与 1380 像素宽度下的页面布局。

### 可选的收藏复查

同时提供两个可选变量以启用该场景。都不提供时显示 `SKIP`，仅设置一个或参考校验失败时测试会终止。脚本不会下载参考。不要提供个人测序文件。

使用本地 Broad GRCh38 assembly38 v0 的 chr21 单序列 FASTA。文件首行为 `>chr21`，使用 LF 换行，保留原序列的大小写和每行 100 个碱基的折行。以下文件摘要是该测试输入的本地实测值，仅适用于这一种排版。

- 文件长度为 47,177,090 字节，SHA-256 为 `d30a2fa4477d7dac982a9bf071be94f6036128d3e5c1202c3fb584b19c49ffb2`。
- 去除换行并转成大写后共 46,709,983 个碱基，M5 为 `974dc7aec0b755b19f031418fdedf293`，对应仓库 [参考字典](../../crates/genome-core/src/assembly38.tsv)。

脚本仅向临时服务导入已校验的参考副本，生成单样本合成 VCF、两份模拟证据快照和 12 条收藏，检查各类复查状态、筛选与打印版 HTML。所有变异和证据均为测试构造，不能用于个人解读。
