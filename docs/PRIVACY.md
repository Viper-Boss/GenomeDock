# 隐私政策 / Privacy policy

### 芯片数据预检与比对 / Chip review (研究预览)

芯片与 BAM / CRAM 的断点默认关闭。双方同意后才可启用。服务在应用数据目录的 `.service` 中加密保存已完成的染色体汇总，不保存路径、样本名或原始分型。输入、参考、索引和工具的内容摘要参与匹配。密钥也在该目录，能读取整个目录的人可能解密汇总，请限制访问和备份权限。完成或主动取消会清除本次已关联的断点。关闭页面、异常退出或尚未匹配时取消可能留下断点，直到恢复完成或手动删除。「清理全部断点」作用于整个服务，保留密钥。

Chip + BAM/CRAM checkpoints are off by default and require both participants’ permission. The service stores encrypted chromosome summaries without paths, names or raw calls under `.service`. Matching uses content digests of inputs, references, indexes and tools. Protect this directory and its backups. Anyone who can read the entire directory may also access the key. Completion or explicit cancellation removes the attached checkpoint. Closing the page, interruptions or early cancellation can leave saved summaries until a successful resume or manual deletion. Clearing all checkpoints affects the entire service and retains the key.

BAM / CRAM 直读在本机或自管 NAS 上运行 samtools 与 bcftools。目标坐标和中间分型通过进程管道传递，不保存中间 VCF。为限制到已核对的样本，程序在本地应用数据的 `local-analysis` 目录短暂写入读组 ID 列表，结束或取消时自动清理。异常断电可能留下临时文件，读组 ID 也可能含身份信息。请保护整个应用数据目录。原件和索引保持只读，系统进程列表可能显示工具使用的本地文件路径。

Direct BAM/CRAM review runs samtools and bcftools locally. Pipes carry target coordinates and intermediate calls. A temporary list of approved read group IDs in the service's private `local-analysis` directory is removed on completion or cancellation. A crash can leave a file behind. Protect the application data directory because read group IDs may identify people. Local process listings may show file paths. No intermediate VCF is saved.

芯片预检会把所选路径和选项发给本机或你配置的自管 NAS 服务。服务只读已授权目录，在内存中解析分型，不解压到磁盘，不登记芯片档案，不写入比对历史，不向检测商或 AI 服务发送数据。预检凭证与本次服务进程、输入文件内容和选项绑定。比对时重新读取并核对。另行授权查看特征时，服务会把内置特征列表所涉及的位点分型返回当前页面。关闭面板会清空页面中的分型。比对 PDF 不包含文件路径、样本名或个人分型，但仍属敏感资料。清空页面不会删除下载过的副本或已登记的 WGS 文件。

The local or self-hosted service receives the selected path and options, reads the authorized chip file in memory and rechecks it on comparison. This feature creates no chip registration, extracted file or comparison history and sends no data to testing providers or AI services. A separate opt-in returns selected marker calls to the current page. Closing the panel clears them from the view. Summary PDFs omit paths, sample names and genotypes but remain sensitive. Clearing the view does not remove downloaded copies or registered WGS files.

### 文件库体检与对比 / Library review

体检仅向本机或自管 NAS 的已登录界面返回登记编号、文件名、大小、格式和检查标记。体检响应省略路径、摘要值和样本头信息。打开具体文件或对比会读取文件详情。确认复算后由本机或 NAS 读取原件，任务记录保存在原有本地数据库。任务履历按登记编号关联，省略命令、原始结果和文件路径。请留意截图中的文件名。

Library checks return names, IDs, sizes, formats and review flags to your signed-in session. Comparing files loads their details. Confirmed checksum jobs read the files on the computer or NAS and use its local job records. These features add no external requests. Screenshots may reveal filenames.

适用于 GenomeDock（Windows 桌面版、飞牛 fnOS 版、Docker 版）。最后更新：2026-12-28。

GenomeDock 是在**你自己的电脑或 NAS 上**运行的开源软件，NAS 登录账号保存在本地，项目方不运营基因数据服务器。
项目维护者收不到、也存不下你的任何数据。本页列出软件会进行的**全部**联网行为。

## 对话与自填 API

**默认只使用本地指令。** 打开对话、填写设置和选择「使用此引擎」不会联系模型。GenomeDock 不附带供应商密钥，不运营模型中转服务。对话原文由页面内的规则解析。文件、路径、样本、参考、任务编号、质控数值、图表和报告不发给模型。请勿在聊天框、服务地址或模型名称中输入密钥或任何个人资料。

| 你选的操作 | 本机或自管 NAS 会做什么 |
|---|---|
| 测试连接 | 通过所选接口用固定的 `overview` 标签检查返回格式，不读取工作区。可能产生费用。 |
| 发送这些标签 | 先显示目标、模型和精确标签。确认后发送这些标签和固定的规划指令、模型参数。请求推荐时还会发送一个固定目标及对应备选项。标签可能反映使用了哪类功能。 |
| 本次用本地指令 | 直接按本地规则处理，不用供应商接口。推荐卡只有在点选后才会打开对应的本地操作。 |
| 断开、重置或退出 | 应用清除临时配置。重置或退出还会清除当前对话。已经提交的任务、任务记录及另存的 PDF 不随对话删除。 |

- 云端接口为 `api.openai.com`、`api.deepseek.com` 或用户自行指定的公网 HTTPS 域名。请求从 GenomeDock **服务端**发出。解析域名会经过服务主机的 DNS。服务端能读取本次请求中的密钥，使用 Bearer 认证转交所选供应商。对方可见其收到的请求、请求账户、源 IP 和时间，可能计费或留存。OpenAI 请求设置 `store: false`，各供应商的实际留存仍取决于其政策。仅向自己信任的目标提供专用密钥。
- Ollama 使用服务端回环地址 `127.0.0.1:11434`，不提交密钥，不自动拉取模型。请单独管理本机 Ollama 进程的网络设置。完全离线会阻止全部模型调用，包括 Ollama 和测试连接。关闭完全离线不会自动启用模型。已经送达的请求无法撤回。
- 当前对话和模型配置只存于页面内存，不写入应用设置、浏览器存储、任务日志或诊断包。切换供应商、地址或模型后需重填密钥。退出对话、新建对话、注销、离开页面、检测到离线或服务连接中断时，应用丢弃临时密钥。页面清理无法保证物理内存立即擦除，也不能清除外部副本。
- 使用自管 NAS 时请选择可信 HTTPS 并关闭代理、调试工具和监控系统的请求体日志。浏览器扩展、密码管理器、截图、系统剪贴板和下载目录由用户管理。系统文件选择器、用户主动执行的任务以及本地 PDF 仍可涉及敏感信息。详见[安全边界](SECURITY.md#对话模式)。

## 测序归档与副本复查

这些操作由当前电脑或自管 NAS 执行，不向项目方或第三方交付样本。请先检查所选路径指向的实际设备，映射盘、挂载盘、同步目录和操作系统备份可能通过网络复制文件。完全离线模式无法控制这些系统服务。

- 桌面端归档选取 FASTQ 和参考文件时可手动粘贴本机路径。程序不会主动读取剪贴板。确认后按原流程在本机登记输入或待选参考。单组任务在选择首份文件后读取存储设置，用当前确定的输出目录检查空间并提交，完整路径可按需查看。输入框关闭后请自行管理系统剪贴板和同步记录。
- 批量 ZIP 的草稿只在当前页面内存中保存。登记过的文件和已提交的任务仍会保留在服务端。停止发送剩余任务不会取消已经入队的任务。主动查询空间时，已选输出目录和登记标识或仪器估算值发给当前服务，响应只含行号、容量及分组信息。
- 仪器目录预览读取名称与元数据，仅返回格式计数、总量、跳过数及原因计数、目录指纹和空间估计，不列出被跳过的名称。确认后生成的 ZIP 保留入选内容及相对路径，名称、读名和内容可能识别个人。FASTQ ZIP 使用固定条目名，仍完整保留原始字节。两个 ZIP 的清单包含逐项摘要和可选参考指纹。
- 参考压缩会在输出目录的 `.reads-part-` 临时目录处理读段、参考和比对结果。保存的 CRAM 包含读名首字段、序列与质量，CRAI 记录索引信息。ZIP、CRAM、索引和临时目录均未额外加密，异常中断后可能有残留。请使用访问受限、无自动同步的目录。
- 任务数据库保存路径、输入和参考标识、大小、校验值及运行状态。归档和复查任务的列表、详情及推送隐藏输出路径和原始请求。选中已完成的归档任务后可主动查看输出位置。复查副本只读所选文件及配套索引，与原任务记录核对，不解压、不登记副本。移除文件登记不会擦除任务历史或导出物。

- 归档失败、取消或中断后，点击「核对输出」会向当前服务查询原定目录、文件名及存在状态，不搜索其他临时目录。
- 本地 FASTA 导入会在参考管理记录中保留参考名称和路径。普通 FASTA 旁可能新建索引，压缩参考会在参考库中保存展开的 FASTA。导入阶段的当前任务、列表、历史事件和实时通知不返回原始路径或工具报错详情。
- 「核对解包文件」只读用户指定的目录，原机复核还检查原始位置以避免误选原件。应用不自动解压、删除或上传文件。仪器内容指纹由相对路径、长度和文件摘要共同计算，可能关联你的文件。
- 导出 `SHA256SUMS.txt` 包含成品文件名及其 SHA-256。可选的 `GenomeDock-reference.json` 含归档类型、成品和参考的摘要、序列数、碱基数和参考版本线索，不含名称、目录、读段和参考原文。这两类记录都可能关联个人文件，请像保护其他备份一样保护它们。
- 换机复查时，浏览器在本机解析清单和参考记录。提交后，已选的服务端文件路径、预期校验值及可选参考 ID 交给当前电脑或自管 NAS，保存在任务数据库用于重试。清单文本、参考 JSON 原文及客户端目录不会作为文件发送。核对参考会再次读取已登记的 FASTA。数据库可能保留私人信息，结束会话不会删除备份和任务。
- 可选的 `GenomeDock-extracted.json` 含 ZIP 摘要、大小、类型和原始总字节数。FASTQ 附固定条目名、字节数和各项摘要，仪器归档附内容指纹、文件数、格式计数和跳过总数。它不含原始名称、目录或样本标识。确认换机解包复核后，浏览器将解析后的**完整解包记录**、所选目录和本机 ZIP 复查任务 ID 发送至当前服务，保存在私有任务记录中用于重试。请分开保管可信清单和备份，防止两者一起被替换。

Packing and verification use the current machine or your NAS. ZIP entries, read names, CRAM, temporary data and local job records may identify you. They are not additionally encrypted. Keep them on trusted, private storage. Mapped drives, backups and sync clients operate independently of the app. Checksum lists include output names. Reference records include hashes and reference metadata. Both may identify your files. The browser parses them locally. On confirmation, the selected server path, expected hashes and optional reference ID go to your own service and remain in its task database for retries.

Batch drafts stay in the current page. Registration and submitted jobs persist. Checking space sends the selected destination and IDs or size estimate to your service. A separate `GenomeDock-extracted.json` may identify files by size, hashes and counts. Confirming a restored-folder check sends that parsed record, the directory and the previous ZIP check ID to your service for storage and retries.

## 我的基因组

选择或粘贴的交付清单和手填的预期 SHA-256 只在当前面板的内存里比较。导入不会把清单、清单文件名或预期值发给服务。切换面板会清空本页比对状态。逐份检查时，前端向本机或自管 NAS 发送检查类型、文件登记 ID 和请求 ID。任务服务按授权读取文件，保存任务、来源快照和计算结果，文件登记保留实测摘要或结构检查状态。离开面板会停止后续提交，已提交的任务继续运行。文件库更新或重新连接时，页面会向本地服务复核已检查文件的登记。

问题列表只使用清单行号、原因和能唯一对应的文件编号。按原因筛选、查找原行号、翻页、定位文件和返回都在当前面板完成，不发起请求。GenomeDock 不把查找内容写入网址或浏览器存储。请注意，直接粘贴的清单原文仍会显示在输入框内。

「记录当前状态」仅在面板内存保留一组文件编号、核对状态、来源或原因类别和问题行总数。这份对照记录不保留文件名、路径、登记 ID、任务 ID、校验值、清单原文或行号。清空清单、替换失败或连接中断时暂停对照，保留起始记录。「结束对照」、重新检查、改选文件或离开面板都会清除起始记录。对照本身不发请求，不写入浏览器存储、网址或导出的 HTML。

「预览核对单」在当前页面生成预览。问题筛选和核对状态筛选都不会缩小下载范围。确认下载时，浏览器按已比对文件的登记 ID 向本机或自管 NAS 逐份请求文件详情，核对登记信息和实测摘要，不发送清单或手填值。复核可取消，不重新计算文件摘要。浏览器生成的静态 HTML 只记录文件编号、来源类别、核对状态、计数、清单行号、问题类别和生成时间，不带文件名、目录、登记或任务 ID、原始清单和摘要值。文件不含脚本或外部资源。下载文件未加密，浏览器可能保留下载记录，打印时请关闭页眉和页脚以免附带本机路径。切换面板或清空选择不会删除已保存的副本。

校验任务列表、详情和实时状态默认不显示原件名称。登录后可主动查看仍可用的文件名及任务摘要。SHA-256 也可能用于关联同一文件，请保护任务库和屏幕内容。跳转到任务或打包页的地址只含相关 ID 和操作类型。归档时需另外确认输出位置和参考选择。此流程不增加外部网络请求。

个人档案和位点查询通过请求体传给本地服务，面板地址只记录功能页。切换面板会移除查询界面，主动选择对比时只带入参考版本、染色体、位置及等位序列。

对比只查询本地 ClinVar 库。明确确认导出后，浏览器生成明文 JSON，包含位点、证据、快照日期和校验值，不附加个人档案代号、源文件名或本地路径。位点仍可能敏感。下载目录、浏览器历史及同步备份由你管理。此次功能未增加外部请求。

覆盖盲区检查按选定文件和区间执行，本地系统的进程查看工具可能显示文件路径和查询区间。导出的 BED 记录序列和区间。选择档案时即会核对授权及本地 VCF 状态，复查时临时保存目标区间，生成的打印摘要含变异位置、等位序列和证据。年度回顾按工作区汇总不同样本的文件和任务，不输出个人名称和路径。明文 HTML 可以离线打印，浏览器、打印机、PDF 和打印队列中的副本都需要妥善保管。

导出收藏复查摘要时，应用重新核对授权及结果，仅导出当前筛选的全部页。授权失效或结果变化时需重新复查。打印前请检查筛选范围。

文件检索和目录浏览在新界面中使用请求体传参。快捷搜索把文件搜索词放在发往本机或自管 NAS 的请求体中，任务匹配在当前页面完成。请勿将请求体或响应内容写入服务和反向代理日志。升级不会删除旧版产生的访问日志。API 响应禁止缓存。NAS 注销成功后，支持同源跨标签通信的浏览器只发送固定的退出信号。收到信号的旧页面会清空工作区、停止待处理的请求和事件流，需在该页主动登录。该保护只在当前页面内存中生效，刷新或新开标签时仍按当前 Cookie 验证。不支持跨标签通知时依赖服务端会话失效检查。已下载文件、浏览器记录、打印件和截图无法远程撤回。

Quick search sends file queries in the request body to the local service or your NAS. Tasks are filtered locally in the page. Keep request and response bodies out of service and proxy logs. Upgrading leaves existing access logs intact.

My genome uses the local service and local ClinVar snapshots. Supplier checksums stay in the panel. Jobs can continue after navigation. Explicit JSON exports include sensitive locus information in plain text. Protect the download and any synchronized copies. BED exports and printable HTML may include sensitive coordinates, alleles and annotations. Local process lists may show paths and intervals.

Manifest issues and the delivery summary preview stay in the page. Filtering, finding an original line, paging and jumping to a file reuse loaded records without sending requests or changing the URL. GenomeDock does not save the lookup in browser storage. Pasted text remains visible in the input box. Both filters leave the download scope unchanged.

**Keep current results** stores only file numbers, result and source categories, and the flagged line count in panel memory. Clearing the list, a failed import or a disconnection pauses comparison. Ending the comparison, inspecting again, changing the selection or leaving the panel removes the starting point. Comparing sends no requests. The starting point stays out of URLs, browser storage and downloads.

Confirming the download rechecks each compared file’s registration with your own service by ID, without sending the supplier list or expected checksums. The static HTML contains file numbers, source categories, line numbers, statuses, counts and the generation time. It omits filenames, paths, IDs and hashes. The download is unencrypted. Keep it private and disable print headers and footers to avoid including a local path.

## 1. 你的基因数据

- 个人 CRAM/BAM/SAM/VCF/FASTQ/FASTA 文件只在自己的电脑或 NAS 上处理，**从不上传**，也从不做种或加入 BT。用户主动选择分发的公开参考见第 3 节。
- 开发版的区间标记和 BED 标签只保存在当前页面内存中。浏览时会向自己的 GenomeDock 服务请求所选坐标的数据。切换比对文件或参考、离开浏览器会清空标记。原 BED 文件仍留在本机。
- 诊断包由页面按固定字段生成，基础档包括软件版本、运行模式、数据库结构版本、离线开关和事件连接状态。扩展档另含受限的工具信息。两档均不包含个人文件、路径、命令、日志或凭据。保存的 JSON 由你管理，分享前请检查软件和工具版本信息。
- 主数据库保存路径、文件头摘要和任务信息。开启断点后，应用数据目录 local-analysis 会保存含个人读段的分段、校验值和索引。它们未另行加密。成功后清理，取消、失败、中断时保留，可在任务中心清除。强制终止时输出目录也可能留下临时文件。请限制数据目录权限和备份范围。
- ClinVar 索引只保存导入的公开记录子集及来源版本信息。建库路径会保留在本地任务记录中。查询通过本机或 NAS 的 POST 请求提交，不写入查询历史，不调用第三方服务。浏览器与 NAS 间请使用可信网络及加密连接。移除索引不会删除来源文件或清除任务历史。
- BAM / CRAM 重新比对在输出目录临时保存私密的输入快照、参考、FASTQ、排序数据和新 BAM。合成的单一读组可保留样本名，结果和索引仍是个人数据。用受保护的本地目录，避免云同步或公开共享。强制退出后请检查 .realign-part- 临时目录。任务历史包含本地文件标识、参考摘要、比对前后计数和资源估算。手动导出的 JSON 仅含汇总指标，不含文件路径、样本名和哈希。请自行保管。
- 基因详情、个人变异和染色体扫描仅通过本机或 NAS 鉴权接口查询，应用不保存查询历史。页面可能展示敏感基因型。区间扫描短暂在私有目录写入未加密的 BED 坐标，正常返回后删除。请保护截图、NAS 连接和崩溃残留。
- 基因搜索和证据查询通过鉴权 POST 发送给当前本机或 NAS，不向第三方提交关键词、坐标或等位基因。应用不保存检索历史。GTF 索引和任务记录在本地保存注释、版本、路径和文件摘要。移除索引保留导入记录和源文件。PDF 与静态 HTML 在浏览器本地生成，不加载外部资源。序列名以序号代替，报告仍含工具版本、时间和汇总指标，下载后由用户保管。
- 基因组工作台在本地保存工作流、质控指标和染色体统计。导出的综合摘要用序号替代序列名称。浏览区间时，浏览器会通过已登录的本机或 NAS 服务读取重叠读段、质量、参考片段和可选变异。返回前删除原读名、配对信息和标签。应用私有目录短暂写入未加密的 .igv-window- 临时目录，正常结束后清除。响应禁止缓存，IGV.js 使用禁止联网的沙箱。读段本身仍属敏感信息，请保护终端、NAS 连接与截图。
- 重新比对断点默认关闭。开启后会在应用私有目录保存含个人读段的分段 BAM 和 SHA-256 校验信息，应用不另行加密。取消、失败或中断后保留，成功后尝试自动清理，也可在任务中心「清除断点」。清除操作会影响共享同一断点的重试任务。以上处理无需上传。
- 变异归一化和参考版本转换仅使用本地文件。任务保留输入、参考和映射文件的路径及摘要，输出目录内会暂存参考副本、个人 VCF 和排序文件。迁移新建的拒绝文件仍含源坐标、样本名及基因型，请与输出副本一起保护。强制退出时可能遗留 .vcf-part- 开头的目录。外部工具在本机运行，应用离线开关无法替代系统级网络隔离。
- 批量注释逐行读取个人 VCF，在本机或 NAS 上查询索引。注释副本和写入中的临时文件含个人位点、样本名及基因型，未另行加密。任务记录包括文件信息、输入 SHA-256、数据库版本和数量汇总。请保护输出目录及备份，强制退出后留意残留临时文件。
- BAM、CRAM、SAM 互转的结果不写入本机命令行（`@PG CL`），新生成的 CRAM 也不含参考文件路径（`@SQ UR`）。源文件头原有的内容（样本名、上游命令行、注释）会保留，转成 BAM 或 SAM 时原有的参考路径也会保留，旧版 GenomeDock 生成的文件不会自动改写。分享前请自行检查文件头。BAM 转 CRAM 时会在应用私有目录暂存一份文件头，任务结束后删除，强制退出时可能残留。
- 日志中的路径会脱敏；样本名（`@RG SM`）和原始命令行（`@PG CL`）不写入日志。

## 完全离线模式（应用层预览）

启用 `offline-first` 构建选项的桌面预览版，在没有已保存的离线偏好且尚未完成向导时，首次启动会先保存完全离线、关闭统计，再探测工具和恢复任务。已保存的离线选择和已完成向导的旧安装不会被这个默认值覆盖。此默认值不适用于普通构建或 NAS。`usage-stats.off` 是拒绝统计的标记，不能单独开启完全离线。

Desktop preview builds with `offline-first` start offline with usage statistics disabled on a fresh setup. Existing offline choices and completed setups are respected. This default does not apply to standard builds or NAS installations.

在首次向导或设置中开启，范围为整个服务。开关持久保存。切换成功后停用 aria2、NKN 签到、节点发现和查询，禁止新下载、远程文件大小查询、迅雷交接、工具安装、模型连接测试与规划请求及 SnpEff 任务。若请求尚未结束会拒绝切换。回到联网模式需另行恢复下载或开启统计。

本地服务、浏览器和已挂载的 NAS 目录仍须可用。没有系统防火墙或第三方进程强制隔离。未验证任意外部二进制、系统 DNS 或网络共享的全部行为。严格隔离场景请同时配置主机或容器网络。报告预览与页面导出仅保留静态内容，禁止脚本和外部资源。原始报告、索引、参考缓存、任务数据库与输出目录可能含路径、样本名或遗传数据。请限制本地访问权限。复制诊断信息仅包含任务类型、状态、错误代码和应用版本，即使旧任务记录有路径也不会复制。指标摘要不导出文件名或路径，仍应视为私人数据。

## 2. 匿名使用人数统计（NKN，首次使用需选择参加）

按最近 24 小时、30 天和 90 天的订阅地址计数，不等于独立用户或实时在线人数。已有明确选择的用户保留原设置。

| 项目 | 说明 |
|---|---|
| 生成什么 | 首次启动时在本机随机生成一个 NKN 密钥对（`nkn_identity.json`，只存在本机，不含资金）。 |
| 发送什么 | 每 24 小时最多一次，向 NKN 公共节点提交 3 笔零手续费的“订阅”交易，内容只有：该密钥的**公钥 / NKN 地址**、固定主题名 `genomedock.usage.24h`、`genomedock.usage.30d`、`genomedock.usage.90d`、订阅时长（约 2 / 31 / 91 天）和签名。 |
| 读取什么 | 查询上述 3 个主题的订阅者数量，得到使用人数；查询本机订阅是否已写入区块。 |
| 发给谁 | NKN 节点：先用你在“设置 → 隐私与统计”中填写的节点，再用程序自动发现并缓存的节点（向能连上的节点查询其相邻节点，逐个测速后保存在 `nkn_nodes.json`，每天更新一次），最后用内置的公共节点（`mainnet-rpc-node-0001.nkn.org`、`seed.nkn.org`、`mainnet-seed-000x.nkn.org`）。设置环境变量 `GENOMEDOCK_NKN_RPC` 后只连它指定的节点。节点测速只发送“查询最新区块高度”的请求。交易会写入**公开的 NKN 区块链**。 |
| 不发送什么 | 基因数据、文件名、路径、用户名、设备信息、硬件标识、使用时长或任何功能使用记录。 |
| 谁能看到 | 任何人都能在 NKN 区块链上看到“某个 NKN 地址订阅了这些主题”。该地址是随机生成的，与你的身份无关。与任何联网请求一样，接收请求的 NKN 节点能看到你的公网 IP 地址。 |
| 何时开始 | 新安装默认关闭。完成首次使用向导并主动选择参加后才会签到。 |

**如何关闭**（关闭后不再发送交易，也不再读取人数）：

- **安装时**：升级时默认保留原选择。Windows 安装程序询问是否保留设置，选“否”即关闭。飞牛 fnOS 可勾选“关闭已开启的匿名统计”。Docker 可设置 `GENOMEDOCK_USAGE_STATS=off`。
- **首次启动向导**中关闭开关。
- 任何时候在 **设置 → 隐私与统计** 中关闭。

已经提交的订阅会在到期（最长 91 天）后自动从链上统计中消失；也可删除应用数据目录中的
`nkn_identity.json`，下次启动会生成一个新的、互不关联的地址。技术细节见 [NKN_STATS.md](NKN_STATS.md)。

## 3. 只在你操作时才发生的联网

开发预览中，参考目录默认通过发布方 HTTPS 获取数据。启用下载设置里的 BT 选项后，还需对具体下载单独确认。BT 节点可能看到 IP 和资源标识，下载期间及完成后可能上传该公开资源。取消新下载的选择不会停止已提交的任务。手动添加磁力链接和种子是独立操作，只应用于有权公开分享的资源。关闭 BT 上传可将每日额度设为 0 B。要阻止所有下载引擎联网，请开启完全离线模式。

The preview defaults to official HTTPS for references. Peer transfers need both a settings preference and approval for the individual download. Peers can see the IP and resource identifier, and the public file may be shared during and after transfer. Previously submitted jobs retain their own settings. Use fully offline mode to stop the download engine.

| 行为 | 连接对象 | 说明 |
|---|---|---|
| 对话模型连接测试或规划（实验预览） | 选定的 OpenAI、DeepSeek、自填公网 HTTPS 域名或本机 Ollama | 仅在用户主动测试或确认发送后调用。目标、内容和清除方式见[对话与自填 API](#对话与自填-api)。 |
| 下载身高研究模型 | ftp.ebi.ac.uk | 仅在同意条款并点击下载后通过 HTTPS 取得指定版本。对方可见 IP、时间和模型编号。不携带档案、文件名、基因型或得分。离线模式仅用校验通过的缓存。 |
| 下载 GD110 重组图谱 | bochet.gcc.biostat.washington.edu | 仅主动点击时用 HTTPS 下载固定版本。对方可见 IP、时间和图谱版本。不会发送队列、汇总表、分型或路径。完全离线时禁止联网，仅复用校验过的 110 个遗传坐标。 |
| 下载或更新 GENCODE | ftp.ebi.ac.uk | 仅在主动下载或重试时通过 HTTPS 访问固定版本的公开 GTF，可能发送续传字节范围。对方可见 IP、时间和公开版本。完全离线时禁止，查询推荐版在本机完成。不会传送基因名、样本、序列、路径或查询区间。 |
| 下载 Ensembl 参考映射 | ftp.ensembl.org | 仅在用户点击「下载并使用」时通过 HTTPS 下载所选方向的公开 chain。对方可见请求 IP、时间及方向。只访问两个固定地址，拒绝重定向，不发送样本、变异、文件名或用户路径。完全离线模式阻止下载，已有副本可离线校验使用。 |
| 一键下载 / 更新 ClinVar | ftp.ncbi.nlm.nih.gov 的 GRCh37 或 GRCh38 公开目录 | 仅在主动提交或重试更新任务时通过 HTTPS 获取校验文件，必要时下载指定日期的公开 VCF。对方可见请求 IP、软件版本、所选参考版本和文件名。不会提交本地文件信息、位点或查询内容。完全离线模式下禁止更新。 |
| 下载参考基因组 / 公开资源 | 资源目录中的官方源（NCBI、1000 Genomes/EBI、UCSC 等）或你输入的地址 | 通过内置 aria2 下载。已固定 SHA-256 的参考使用内置值，其他条目按需读取发布方清单。 |
| 安装开源生信工具与运行时 | 清单中固定版本的 GitHub Releases | 手动点击安装后通过 HTTPS 下载并核对 SHA-256。选择 Picard 时可能同时下载 Temurin 21，参考版本转换不会自动获取映射文件。没有强校验值的条目不提供自动安装。 |
| BT 下载与做种 | 其他节点、可选的 DHT、外部种子中的 Tracker | 内置种子不含 Tracker，新安装默认关闭 DHT。其他节点可能看到你的 IP 和公开资源标识。引擎重启后应用 DHT 设置。每日额度设为 0 会阻止 BT 传输。 |
| “实时获取大小” | 官方资源的下载地址 | 发送 HTTP HEAD 请求读取文件大小。 |
| 交给迅雷（Windows） | 由迅雷处理 | 只把公开资源的下载链接交给你已安装的迅雷。 |
| Windows 安装 | Microsoft | 系统缺少 WebView2 运行库时，安装程序会从微软下载安装。 |

GenomeDock **不检查更新、不上报崩溃、不含广告或第三方分析 SDK**。

## 4. 本地保存的数据

诊断包由用户在系统设置中预览并手动保存。基础级只含程序版本、运行模式、数据库版本、离线模式和事件流状态。扩展级另含平台及六个内置工具的状态、版本和来源。不读取任务日志、文件路径、样本、账号、API 密钥或机器编号。保存前请确认内容，转发后对方仍可了解你的软件环境。浏览器中的临时区间标记和粘贴的 BED 文本不写入应用数据库，主动跳转时所选区间由本机或 NAS 读取。

Diagnostics are prepared locally from selected fields and saved only after preview and confirmation. The optional extended view adds platform and built-in tool details. It excludes logs, paths, samples and credentials. Temporary interval marks remain in the page. Opening a region requests that interval from your own service.

个人变异档案由你手动创建。本地 SQLite 明文保存代号、登记文件与参考的 ID、文件头与元数据摘要、时间、授权状态、收藏目标和笔记。同一账户可访问所有档案，请避免真名并保护 NAS、数据目录和备份。撤销授权暂停档案读取，保留笔记，不限制账户的其他文件功能。删除档案同步删除对应数据库条目，不删除源文件，不保证清除数据库日志、旧备份或其他已打开的页面。

亲子比对只在本机或自管 NAS 处理。逐人授权仅对本次比较生效，涉及未成年人须有合法监护授权。服务端不创建比较历史或持久化报告。选择指数模型后页面会显示逐位点统计，清空或离开后移除。主动导出的 PDF 保存在浏览器下载位置，仍属敏感资料。内置人群频率来自公开汇总。自定义频率库含用户填写的来源和版本，保存在本地服务的 SQLite 中，直至删除。请勿填入个人信息。遗传特征页可跳转到本地基因搜索。单项分析经另行同意后只向本地服务请求所选主题的位点分析，返回分型和质量信息。个人预测另行选择，开启后只在本机或自管 NAS 计算该主题的研究估计，切换档案或取消授权后清除页面结果，不创建结果历史。点击文献链接将由浏览器访问外部网站。档案、比对、报告、环形图和科普均未引入新的外部请求。

应用数据目录（Windows：`%LOCALAPPDATA%\io.github.viperboss.genomedock\`；fnOS：应用数据目录；Docker：`/data`）
中保存数据库、设置、下载状态和 NKN 身份文件。卸载时 Windows 与 fnOS 默认保留这些数据（fnOS 卸载向导可选择删除）；
你可以随时手动删除。NAS 版的管理员密码只保存 Argon2id 哈希，会话令牌只保存 SHA-256。首次通过网页创建管理员时，设置码临时保存在服务数据目录的 `.service/setup-code`，不会写入应用日志。服务重启会更换设置码，设置成功后删除。

## 5. 变更与联系

本政策随源代码一起版本化，变更记录见 Git 历史。问题或疑虑请在
[GitHub Issues](https://github.com/Viper-Boss/GenomeDock/issues) 提出；安全问题请按 [SECURITY.md](SECURITY.md) 私下报告。

---

## English summary

The offline preview stops application downloads and NKN, blocks remote reference checks, package installs and SnpEff, and persists across restarts. It does not firewall other processes or NAS access. Local databases, original reports and caches may be sensitive. Static HTML previews discard scripts and network resources.

GenomeDock runs entirely on your own computer or NAS. NAS accounts stay local. There are no servers operated by the
project; the maintainers never receive your data.

- **Optional model APIs.** No key is bundled. The app recognizes commands locally. A connection test uses the fixed `overview` label. After review, your own GenomeDock server can send fixed labels, an optional goal and menu, model settings and fixed instructions to OpenAI, DeepSeek, a public HTTPS provider you configure, or Ollama on the server's loopback interface. No chat text, filenames, paths, samples, references or results go to the model. Labels can disclose the kind of action requested.
- A cloud provider receives your credential, IP address and request time, and may charge or retain records. Only trust a NAS you control, with HTTPS and request logging disabled. The application keeps keys in memory for the current chat. Disconnecting, leaving, resetting, signing out or detecting offline mode drops the key. This cannot recall requests or remove third-party copies. Full offline mode also blocks tests and Ollama. Submitted tasks and saved reports survive chat cleanup.
- **Personal genome data** (CRAM/BAM/VCF/FASTQ/FASTA) is processed locally and is **never uploaded or shared over BitTorrent**. Public reference downloads default to HTTPS. Using a catalog torrent requires both the setting and consent for that download. New installations disable DHT by default. Existing preferences persist. DHT changes take effect on engine restart.
- **Local review tools.** BED labels stay in page memory. Viewing an interval requests its coordinates from your own server. The optional JSON export includes basic application state and, if selected, restricted tool information. Check the preview before saving or sharing it. No automatic submission occurs.
- **Anonymous usage statistics (NKN) — opt-in for new users.** A random NKN key pair is generated
  locally at first start. After the first-run wizard, at most once every 24 hours the app sends three zero-fee
  SUBSCRIBE transactions to public NKN RPC nodes, containing only the key's public key / NKN address, the fixed
  topic names `genomedock.usage.24h|30d|90d`, the subscription duration and a signature, and reads the subscriber
  counts of those topics. The transactions are public on the NKN blockchain. No genome data, file names, paths,
  user names, device information or feature usage are sent; as with any network request, the NKN nodes see your
  public IP address. New installations start with statistics off. Updates preserve the saved choice unless you
  decline in the installer or set `GENOMEDOCK_USAGE_STATS=off` in Docker. You can opt in during first-run
  setup or change your choice at any time in Settings → Privacy.
- **First administrator.** The server keeps a temporary code in `.service/setup-code` in its data directory.
  A restart replaces it. Setup removes it. The application does not log the code.
- **Only when you act**: downloads of public reference data from official sources (NCBI, 1000 Genomes/EBI, UCSC)
  or a URL you enter; on-demand downloads of open-source bioinformatics tools and shared runtimes (Temurin JRE 21,
  uv, SeqKit, mosdepth, Picard) from pinned HTTPS releases with mandatory SHA-256 verification
  (only when you click Install); BitTorrent download/seeding of **public** data only (peers see your IP; upload quota
  can be 0); HTTP HEAD size queries when you click "fetch size"; handing a public link to Thunder; the Windows installer
  downloads WebView2 from Microsoft if it is missing.
- No update checks, crash reporting, ads or third-party analytics.
- Local data (database, settings, NKN identity) stays in the app data directory and can be deleted at any time.

- Optional conversion checkpoints contain sensitive reads in local app storage without extra encryption. Cancellation and failure retain segments until discarded or successfully resumed. Interrupted jobs can leave temporary files. Limit access and backups.
- On an explicit ClinVar update or retry, the service requests the public checksum and, if needed, a dated VCF over HTTPS from ftp.ncbi.nlm.nih.gov. NCBI can see the requesting IP, application version, assembly and requested public filename. No personal file details or queries are sent. Offline mode blocks updates.
- Realignment uses private local copies of reads and references, temporary FASTQ and sort files, and a new BAM/CSI. Sample names may be retained. Protect the output folder and check for .realign-part- remnants after crashes. Jobs stores counts, resource estimates and local identifiers. The optional JSON export contains aggregate metrics only.
- The genome workspace stores QC metrics locally. The authenticated app or NAS sends the requested slice and overlapping reads to your own browser. A temporary private .igv-window- folder holds unencrypted records without original names, mate fields or tags. It is cleaned on normal exit. The viewer uses a network-denied sandbox and no-store responses. Protect the device, NAS connection and screenshots.
- Realignment checkpoints are off by default. When enabled, BAM batches containing personal reads and SHA-256 metadata remain in private app storage after cancellation, failure or interruption. The app adds no encryption. Success triggers cleanup. Use Discard checkpoints in Jobs to clear the shared retry session manually. No upload is required.
- Explicit Ensembl chain downloads contact ftp.ensembl.org over HTTPS for the selected public mapping only. The service sees IP, time and direction. No personal file details, variants or reads are sent. Offline mode blocks new requests and allows verified cached copies.
- Normalization and liftover use local inputs. Installing Picard may also download a missing Java runtime. No automatic chain downloads. Local jobs retain paths and digests. Staging files, outputs and source-coordinate rejects contain personal data. Protect these directories and check for temporary files after a crash.
- Batch annotation runs locally. Temporary and output VCFs contain private variants, samples and genotypes without additional encryption. Job history includes file information, input SHA-256, release and aggregate counts. Protect the output directory and backups.
- On request only, GENCODE installation contacts ftp.ebi.ac.uk for a pinned public annotation, possibly with byte range retries. It exposes the IP address, time and public release. Offline mode blocks it. Gene summaries and depth scans stay local. Temporary BED intervals in the private directory are unencrypted and normally deleted after use. Protect your screen, NAS connection and crash remnants.
- Gene and allele searches go only to your authenticated local service. GTF indexes and job history contain local annotation data, paths, versions and checksums. Removing an index preserves the source and job history. Offline PDF and HTML exports use sequence numbers and contain timestamps, tool version and aggregate metrics. Protect downloaded copies.
- Local ClinVar queries use POST to your own service without a query history or external API. Import jobs retain local paths. Removing an index retains the original file and job history.

Questions: [GitHub Issues](https://github.com/Viper-Boss/GenomeDock/issues).

Profiles, consent timestamps, file and reference IDs, metadata fingerprints, bookmarks and notes are stored in the local unencrypted SQLite database under one account. Deleting a profile leaves originals and backups intact. Pair and trio results are transient unless you explicitly download a sensitive PDF. Trait estimates require a separate opt-in and are computed on the local service without saving result history. These features add no external network requests.

九项综合报告单独授权。旧版请求仍只读取原六项。新界面一次请求同一档案的九项本地分析，接收分型、质量和研究估计。浏览器生成的 PDF 省略档案代号、文件路径和原始分型，但研究结果仍可能透露遗传信息。取消会中止浏览器请求、清空预览并阻止迟到结果触发下载，服务端已开始的读取可能继续至结束。清空页面或撤销档案不会删除已下载副本。

瞳色分段校准在浏览器本地使用公开汇总计数，不上传分型，不自动判断用户所属人群。两位点连锁研究默认关闭。浏览器先读取所选 JSON，通过格式校验并另行同意、开始比对后，将汇总计数、来源和重组参数发送至本机或自管 NAS。来源字段不得含人名、文件路径或密钥。服务端不入库。PDF 包含联合统计和摘要指纹，不含来源自由文本，仍应按敏感资料保管。

全 110 位点模式另行授权，仅提交汇总计数、队列及来源信息至本机或自管 NAS，不持久化这些输入。图谱下载与比对分开，选择队列不会自动下载。中国队列瞳色汇总表只在当前浏览器内存中处理，撤回同意、折叠校准区或切换结果时清除。不导入照片、真实姓名或个体分型，不将此表写入报告。身高和肤色多位点评分需额外授权，九项 PDF 会在确认前说明扩大后的位点范围。

GD110 内置分相表仅含公开汇总，浏览与计算只需本机或自管 NAS。大规模身高评分与九项报告的授权分开，模型文件保存在本地。运行时仅读取选定档案，结果不写入档案、九项报告或统计服务。关闭页面会丢弃显示结果，已经开始的本地计算可能仍在运行。

## v0.1.4 工作台与旧版日志

以下是已发布 v0.1.4 的行为。从 v0.1.5 起，文件搜索改用请求体，详见上方「我的基因组」一节。

工作台插图完全在设备绘制。快捷搜索仅向本机或自管 NAS 的文件与任务接口请求，搜索词可能出现在本地服务或反向代理访问日志中，请避免在日志中保存查询串。零计数研究与原始联合分析共用本地接口，敏感性设置、汇总和推算值随导出的 PDF 一并受保护。成年身高校准表、输入年龄、性别分组与厘米估计只在当前浏览器页面处理，撤回、关闭或更换档案会清空，不写入九项报告。

## 基因组影室与本地导出

**3D 染色体**默认使用公开的 GRCh38 主染色体长度。主动选择已完成的质控工作流或加载 VCF 统计、基因及收藏时，界面向本机或自管 NAS 读取对应资料。跳转到本地 IGV 时会使用所选区间。影室不向外部网站或模型服务发送数据。深度、记录密度和标记位置可能透露样本特征或研究兴趣。含敏感标记的画面导出前需单独确认，保存后请按敏感资料保管。

**艺术画**默认只使用合成参数，不需要照片、个人身份或亲属资料。仅在主动选择某一项统计后，画面采用五档疏密中的一档。导出的 PNG 和动态 WebP 只包含画面，不写入档案名、文件路径、基因型、精确统计值或位点坐标。选择统计映射后，画面疏密可能反映粗略档位。作品在当前设备上生成，无需联网。切换或删除档案不会清除已下载的图片或动画。

**对比与草稿**　每次导出 CSV 都需要确认。文件含染色体名称、长度、两份报告的指标及差值，不含文件路径、样本名或笔记。统计值仍属敏感信息。艺术画草稿仅保存手动绘图参数、画幅、分辨率及动画位置。打开草稿只在浏览器或桌面端读取，文件不上传到 NAS。关闭影室不会删除已下载的文件。

**Comparisons and drafts.** Each CSV export requires confirmation and contains chromosome labels, lengths and paired measurements with their differences. These measurements may be sensitive. Artwork drafts contain only manual design settings and frame position. Draft files are read on the viewing device and are not uploaded.

**Genome studio.** The 3D view starts with public GRCh38 chromosome lengths. Optional QC, VCF, gene and bookmark data come from the local service or your own NAS. Exports showing sensitive markers require confirmation. Protect saved images, as patterns and positions can disclose information. Artwork uses synthetic settings by default. If you choose a local statistic, only one of five visual density levels reaches the renderer. PNG and animated WebP files contain rendered pixels without sample identifiers, exact measurements or genotypes. Removing a profile does not delete downloaded copies.
