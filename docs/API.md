# API（v1）

基础路径 `/api/v1`。除 SSE 等特殊响应外，默认使用 JSON。业务错误示例

```json
{ "code": "REFERENCE_MISMATCH", "message_zh": "…", "message_en": "…", "retryable": false, "job_id": null, "detail": "…" }
```

桌面版用 `Authorization: Bearer <token>`，NAS 版用 Cookie `gd_session`。POST、PUT、PATCH、DELETE 均带 `X-GenomeDock: 1`，包括只读 POST。NAS 浏览器请求的 Origin 主机和端口须与 Host 一致。除根路径 `/health` 和 `/api/v1/auth/` 下的接口外，业务接口均需认证。遵守 `Cache-Control: private, no-store`，不要记录含文件名、路径、位点或档案信息的请求和响应。

## 对话规划与推荐

对话默认使用本地规则。GenomeDock 不附带模型密钥。以下两个接口都要登录，规划请求还需 `X-GenomeDock: 1`。浏览器只调用当前 GenomeDock 服务，由服务访问所选供应商。密钥和联网限制见[对话模式的安全边界](SECURITY.md#对话模式)。

### 供应商与模型

`GET /assistant/providers` 返回 `{providers:[{id,models,requires_key,endpoint}],custom_available,offline}`。这是一份本地配置清单，不查询供应商，不证明模型已安装、密钥有效或账户有余额。完全离线时仍可读清单，所有模型请求均被阻止。

| `provider` | `model` | 目标 | `api_key` |
|---|---|---|---|
| `openai` | `gpt-5.4-mini` | `https://api.openai.com/v1/responses` | 用户提供 |
| `deepseek` | `deepseek-flash` | `https://api.deepseek.com/chat/completions` | 用户提供 |
| `ollama` | `qwen3:4b`、`qwen3:8b`、`llama3.2:3b` | `http://127.0.0.1:11434/api/chat` | 省略 |
| `custom` | 用户填写 | 支持 JSON 输出的 OpenAI Chat Completions 兼容服务 | 用户提供 |

前三项来自 `providers`。仅当 `custom_available=true` 时可另选 `custom`，没有默认地址。密钥只放在本次请求体的 `api_key`，限 1–512 个 ASCII 字母、数字、点、下划线或短横线。桌面端的请求头仍使用 GenomeDock 自己的令牌。

仅 `custom` 要求并接受 `base_url`。可填 `https://example.org/v1` 或完整的 `https://example.org/v1/chat/completions`。服务去掉末尾斜杠，按需补上 `/chat/completions`，不会代加 `/v1`。地址最多 512 个 ASCII 字符，限公网 HTTPS 域名、443 端口。路径段限字母、数字及 `._~-`，拒绝空段、`.`、`..`、转义、查询、片段和用户凭据。自定义模型名满足 `[A-Za-z0-9][A-Za-z0-9._:/-]{0,127}`，按斜杠分段后不得包含空段、`.` 或 `..`。疑似误填密钥的地址或模型名会被拒绝。

### 请求与结果

`POST /assistant/plan` 使用 `application/json`，不带查询参数。提交一个 JSON 对象，只允许 `provider`、`model`、`signals` 及按需使用的 `api_key`、`base_url`、`goal`。可选字段不用时直接省略。不要提交对话原文、文件标识或工作区信息。示例使用已在服务端本机安装的 Ollama 模型。

```json
{"provider":"ollama","model":"qwen3:4b","signals":["files","jobs"]}
```

- `signals` 是有序数组，含 1–6 个互不重复的编码。服务端允许 `overview`、`files`、`jobs`、`sha256`、`quickcheck`、`reads_zip`、`reads_cram`、`instrument_zip`、`run_qc`、`qc_report`、`chart`、`pdf`、`help`、`unknown`。网页在本地处理帮助和无法识别的提问。
- 不传 `goal` 时，响应示例为 `{"actions":["jobs","files"]}`。服务只返回本次标签的不重复子集，空数组表示无法规划。网页还要求完整保留所有步骤，任务和报告的位置不得改变。只有概览、文件列表和任务列表可以互换顺序。单步请求也需用户确认发送，不能增加新动作。
- 传 `goal` 时，`signals` 必须与下表整行完全一致，包括顺序。响应如 `{"actions":["quickcheck","run_qc"]}`，包含 1–3 个不同的备选项，按推荐顺序显示。用户选中一项后才进入本地操作，列表不会依次执行。使用本地建议时直接显示菜单前三项，无需调用模型。

| `goal` | 必须提交的 `signals` |
|---|---|
| `first_steps` | `["files","sha256","quickcheck","overview","run_qc"]` |
| `preserve_files` | `["sha256","reads_zip","instrument_zip","files"]` |
| `save_space` | `["overview","reads_cram","reads_zip","files"]` |
| `inspect_quality` | `["quickcheck","run_qc","qc_report","chart"]` |
| `present_results` | `["qc_report","chart","pdf","jobs"]` |

例如，下列请求会返回 1–3 个检查质量的建议，不读取用户文件或创建任务。

```json
{"provider":"ollama","model":"qwen3:4b","goal":"inspect_quality","signals":["quickcheck","run_qc","qc_report","chart"]}
```

设置里的“测试连接”也调用本接口，操作列表固定为 `["overview"]`，要求返回同一标签，不查询工作区。测试可能计费。

### 限制与错误

- 请求体最多 4096 字节，读取限时 5 秒。每个服务实例同时只处理一次规划，含连接测试。规划总时限 25 秒，自定义 DNS 等待和建立连接各限 5 秒。上游非流式响应最多 64 KiB，其中模型返回的 JSON 文本最多 1024 字节。模型输出只允许 `actions` 字段，拒绝工具调用、多候选、截断、重复项和越界动作。
- HTTP 413 或 422 `INVALID_INPUT` 表示请求过大或参数不合规。401 表示会话无效，403 `FORBIDDEN` 可由完全离线或请求来源检查引起。409 `IN_USE` 表示其他规划占用中，429 `RATE_LIMITED` 表示上游限流。其他上游错误、超时或无效结果返回 500 `ENGINE_FAILED`，不转发上游原文。不要自动重试。

## 文件检索和登记

- `POST /api/v1/library/check` 只接受空对象 `{}`，使用与文件检索相同的鉴权和 CSRF 保护。返回 `checked_at` 与 `items`，每项含 `id/name/format/bytes/access/has_digest/same_group/size_group/extension_mismatch/quickcheck_failed/checksum_conflict`。可用性为 `available/changed/missing/unavailable`。相同大小和有效摘要归为同摘要组。同大小组至少含一份缺有效摘要的可用文件。组号只在当前快照内有效。超过 10,000 份返回 INVALID_INPUT，并发体检返回 RATE_LIMITED，检查期间登记变化返回 CONFLICT。
- `GET /api/v1/files/{id}/jobs?role=all&page=1` 按登记 ID 查任务。可选 `all/input/output`，每页 6 条，返回 `items/page/page_size/total`。只显示能确认关联的任务，不返回命令、参数或原始结果。
- 文件详情的 `checksum_conflict` 为真时，历史 SHA-256 不能当作当前校验证据。成功复算可解除冲突，取消任务或快速结构检查不会解除。

- `POST /files/search` 与 `GET /files` 共用筛选条件。请求体可为 `{}`，或传 `{"search":"run_1","format":"bam","reference":"matched","sort":"name","page":1,"page_size":50}`。按显示名作字面子串匹配，搜索词最多 4096 字节。`reference` 可选 `matched` 或 `unmatched`，`sort` 可选 `name` 升序或 `size` 降序，默认按登记时间倒序。返回 `{items,total,page,page_size}`，每页最多 200 项。
- `POST /fs/browse` 传 `{}` 列出授权根目录，或传 `{"path":"/data/run"}`。返回 `{path,parent,entries,truncated}`，`entries` 每项含 `{name,path,is_dir,size,format_hint}`。`truncated=true` 表示清单不完整。优先使用这两个 POST，避免把名称和路径写入 URL。
- `DELETE /files/{id}/registration` 和 `DELETE /references/{id}` 仅移除登记。有依赖时返回 HTTP 409 `IN_USE`，`detail` 只有计数，如 `profiles=1;files=0;jobs=0;workflows=0`。检查档案（含已撤销授权的档案）、关联文件、活动任务和工作流。

## 我的基因组

### 交付验收

- `GET /files` 和 `GET /files/{id}` 重新检查当前授权和登记文件。`exists=false` 也可能表示路径指向的普通文件发生变化、大小或修改时间与登记不符。此时保留历史摘要，不提供索引路径或卷信息。`POST /files/register` 按文件返回结果。重新登记同一路径时，如果大小或修改时间与登记记录冲突，该项会出现在 HTTP 200 响应的 `errors` 中，`error.code` 为 `CONFLICT`。请同时检查 `registered` 和 `errors`。通过 `POST /jobs` 创建新检查时发现这一版本冲突则返回 HTTP 409。
- 每次确认后逐个调用 `POST /jobs`，例如 `{"kind":"sha256","file_id":"<id>","client_request_id":"<key>"}`。BAM、CRAM 和 SAM 可用 `quickcheck`。同一请求键不可换操作或源文件。不要发送清单、预期摘要或路径。检查任务对外仅保留请求中的类型、文件 ID 和安全格式的请求 ID，事件不返回详情。
- 用 `GET /jobs/{id}` 核对任务、输入和状态。仅 `completed` 且结果有效时读取 `result.sha256` 或 `result.passed`。快速检查的 `false` 表示未通过。SHA-256 与供应方清单在客户端比较。取消、版本冲突或写入失败不会更新文件校验结果。重启时，缺少文件快照的旧版未开始检查会标记为 `interrupted`，确认输入后可显式重试。

### 局部覆盖

1. `GET /genome/coverage-options` 返回 `{files:[{id,display_name,byte_size,created_at,reference_id}],references:[{id,name,created_at}]}`。仅列授权范围内已登记的 BAM/CRAM 和已验证参考。`reference_id` 可为 null。列表不逐项检查磁盘可用性。
2. `GET /files/{id}/coverage-contigs` 返回 `{sample_scope,sequences:[{name,length}]}`。按文件头的 `@RG SM` 标签区分 `single`、`unknown`（未标注或标注不全）和 `multiple`。多样本返回空序列列表，区间请求拒绝并报 `FORMAT_UNSUPPORTED`。其余均按整个文件统计，不验证个人身份。
3. `POST /files/{id}/coverage-gaps` 传 `{"reference_id":"ref-id","chrom":"chr1","start":441,"end":640,"threshold":10}`。要求本地索引可用、参考逐序列 M5 和长度匹配。坐标从 1 开始且包含首尾，最长 20,000 bp，阈值为 1–1,000 的整数。

返回 `{chrom,start,end,threshold,length,min_depth,max_depth,mean_depth,zero_bases,low_bases,longest_gap,gap_count,depths,gaps}`。`depths[0]` 对应 `start`，包括零深度位置。`gaps` 每项为 `{start,end,length,min_depth,mean_depth,zero_bases}`，只合并连续且严格低于阈值的位置。

### 位点、收藏复查与年度回顾

单个位点对比先用 `GET /clinvar` 选同一参考版本的两个本地快照，再分别向 `POST /clinvar/query` 提交 `{sha256,assembly,chrom,pos,reference,alternate}`。快照按完整 SHA-256 区分，同一天也可能有不同快照。单次匹配超过 50 条或 2 MiB 会返回 `INVALID_INPUT`，不截断比较。结果为空、缺少分类或存在冲突时，均不能推断正常。

`POST /profiles` 要求有效授权、单样本 BGZF VCF、索引和已验证参考。以下操作均传 `id` 指定档案。

- `{"action":"locus_info","id":"profile-id"}` 返回 `{sequences:[{chr,length,clinical}],assembly,saved:[{chr,pos}]}`。`{"action":"review_info","id":"profile-id"}` 返回 `{favorite_count,assembly}`。无法确定版本时 `assembly` 为 null。
- `{"action":"review_favorites","id":"profile-id","from":"<sha256-A>","to":"<sha256-B>"}` 复查 1–500 个变异收藏。用两份不同本地 ClinVar 快照的 64 位小写十六进制 SHA-256，均须匹配档案的 GRCh37 或 GRCh38。返回 `{assembly,from,to,rows:[{chr,pos,reference,alt,status,before,after}]}`。
- 仅 `status=ok` 的条目会比较证据，要求参考吻合、当前 GT 含精确 ALT 且 FILTER 为 PASS。`before`、`after` 每项含 `{variation_id,classification,review,conflicts,conflict,condition}`，空数组表示没有可展示的证据。其余状态为 `unverified`、`not_called`、`filtered`、`unsupported`、`too_many`。任一侧超过 50 条或 2 MiB 时两侧均留空，批量结果超出 6 MiB 限制会整体失败。

`POST /genome/year-review` 传 `{}` 默认当前 UTC 年，或从响应的 `years` 中选年传 `{"year":2026}`。返回 `{year,current_year,years,generated_at,months,formats,tasks,verification,excluded_files,excluded_jobs}`。按工作区汇总，`months` 12 行各含 `{month,files,bytes,completed,failed,cancelled,interrupted}`。按登记时间统计仍在库的文件，按结束时间统计任务。`formats` 每项为 `{format,count,bytes}`，`tasks` 每项为 `{kind,count}`，仅计已完成任务。`verification` 含 `{hashed,alignments,passed,failed}`，反映当前哈希和快速检查记录。两项排除计数覆盖整个工作区。

请求体格式错误时，JSON 接口返回固定的 `INVALID_INPUT` 信息，保留解析器区分的 HTTP 状态（如 400、415、422）。不包含原始 JSON 或错误字段值。参考导入返回的 `reference` 含参考管理位置。返回的 `job`、任务列表、首页和实时事件中的参考导入任务仅含受限信息，原始重试参数保存在服务端。正在使用的文件、参考和断点禁止移除，返回 `IN_USE`。

## 归档和备份核验

用 `POST /jobs` 创建异步任务，可传 `client_request_id` 防重复提交。返回任务对象，按 `id` 查询最终状态及 `result`。三种归档都不覆盖已有文件，不支持 `resumable:true`。输出未加密，保留原件及所需参考。以下示例中的 ID 和路径须替换为本机登记值或服务端授权路径。

| kind | 请求体示例 | 输出 |
|---|---|---|
| `reads_zip` | `{"kind":"reads_zip","file_id":"R1","second_file_id":"R2","output_dir":"/backup"}` | 默认 `<stem>.reads.zip`，逐字节保留 FASTQ |
| `reads_cram` | `{"kind":"reads_cram","file_id":"R1","reference_id":"ref-id","threads":4,"output_dir":"/backup"}` | 默认 `<stem>.reads.cram` 和相邻 `.cram.crai`，用 minimap2 和 samtools 新建比对，无法还原原始 FASTQ 字节 |
| `instrument_zip` | `{"kind":"instrument_zip","instrument":{"directory":"/data/run","fingerprint":"<预览值>","confirmed":true},"output_dir":"/backup"}` | 默认 `instrument.zip`，在 `data/` 下保留入选文件的相对路径 |

三种任务均可传 `output_name` 指定带小写 `.zip` 或 `.cram` 后缀的文件名。CRAM 必须传已验证的 `reference_id`，参考总长限定为 1–4,000,000,000 bp。两种 ZIP 可选参考，无该长度限制。`reference` 结果为 null 或 `{sha256,sequence_count,bases,assembly}`，归档不附带参考原件。

### 预估目标卷空间

单组 FASTQ 页面在首份文件选定后通过 `GET /settings/storage` 核对默认目录。界面以手选、全局输出、首份文件所在目录为优先顺序，将确定的 `output_dir` 同时传给空间预检及提交接口。读取失败须重试或手选。可选的桌面粘贴路径仅提供一种输入方式，沿用原有登记和参考导入接口。

鉴权只读接口 `POST /archive/space` 接受 `{"items":[{"kind":"reads_zip","file_id":"R1","output_dir":"/backup"}]}`。一次 1–12 项，多项时仅限 `reads_zip`。不传文件名、线程或请求编号。

- 读段任务的 `file_id` 必填，`second_file_id` 可选，参考要求同创建任务。省略 `output_dir` 时先用存储设置中的输出目录，再回退到 R1 所在目录。ZIP 按登记字节总数加 2%（向上取整）及 16 MiB 估算。CRAM 将普通输入乘 4、gzip 输入乘 16 后相加，再加未压缩 FASTA 文件大小和 128 MiB。
- 仪器任务仅传 `kind`、明确的 `output_dir` 及刚预览得到的正整数 `estimated_output_bytes`，不重新扫描源目录。目录须已存在且已授权。Windows 归档输出使用本地盘符下的实际目录，拒绝 UNC、映射网络盘和目录重解析点。查询不校验文件内容、引擎或最终名称，不创建文件或保留空间。
- 返回 `{low_water_bytes,groups:[{rows,available_bytes,needed_bytes,shortfall_bytes,grouped}]}`。`rows` 为从 0 开始的请求项索引。`grouped=true` 表示已识别卷，同卷估算相加、可用量取最小值、低水位仅计一次。缺口为 `max(0, needed_bytes + low_water_bytes - available_bytes)`。无法确定可用量时，可用量与缺口均为 null。无法识别卷的行单列，`grouped=false`，不能当作独立空间相加。页面底部应用数据卷的余量不一定适用于目标目录。

### 多组 FASTQ 与目录归档

批量是前端逐行创建独立任务。最多 12 组 ZIP，用户手动指定单端或 R1/R2、参考和输出。批量界面未选输出目录时明确提交各组 R1 所在目录。每组使用不同的 `client_request_id`，依次提交，无需等上一组完成。停止后续提交不会取消已入队的任务。相同请求号变更输入、输出或参数会返回 `CONFLICT`。

若提交结果不明，先用 `POST /jobs/lookup` 传 `{"client_request_id":"mp17jf10-abc129xy-1"}` 核对原请求，仅支持网页生成的请求号及 `reads_zip`。返回脱敏任务，不创建或重发。404 表示暂未查到匹配任务，不能据此认定先前提交失败。

- **读段**。`file_id` 指定 FASTQ，可为 gzip。单端省略 `second_file_id`，双端按 R1、R2 提交并核对读段配对。ZIP 内为 `R1.fastq` 和可选 `R2.fastq`（压缩输入另加 `.gz`）及 `manifest.json`，清单含 `{schema:1,layout,files,reference}`。`layout` 为 `single` 或 `paired`，`files` 每项含 `{entry,sha256,reads,bases,bytes}`。两种读段任务都返回 `{reads,bases,paired,reference,files,input_bytes,sha256,bytes}`，双端一对计两条。CRAM 另含 `mapped_reads,resources,minimap2,samtools,index_bytes,index_sha256`。另查 `output_file_id` 和 `reference_bound` 判断登记、关联是否成功。
- **仪器目录**。先向 `POST /instrument/preview` 传 `{"directory":"/data/run"}`，返回 `{files,bytes,skipped,skip_reasons,formats,fingerprint,estimated_output_bytes}`。`skip_reasons` 包含隐藏项 `hidden`、链接或特殊项 `links_or_special`、不支持的文件 `unsupported`、策略排除项 `excluded`。每项按首次命中的原因计一次，合计为 `skipped`。跳过的目录不遍历其内容。指纹只纳入跳过总数，不区分跳过原因，也不校验文件内容。确认非空清单后提交同目录和指纹，变化时重新预览。`output_dir` 必须在输入目录树外。
- **仪器 ZIP**。只收录 BCL、BCL.GZ、CBCL、FAST5、POD5、BLOW5、SLOW5，不能代替整目录备份。包内 `manifest.json` 的 `layout` 为 `instrument`，`files` 每项含 `{index,bytes,sha256}`，按 ZIP 条目从 0 编号。任务返回 `{file_count,formats,skipped,input_bytes,bytes,sha256,inventory_sha256,reference}`。跳过原因仅在预览中提供。
- **查看路径**。归档和核验任务的常规响应隐藏输入、输出路径、命令及敏感参数。仅对已完成的三种归档任务按需调用 `POST /jobs/{id}/archive-path`，返回 `{path}`。此操作复查目录权限，不保证产物还在或内容完整。
- **核验**。向 `POST /jobs` 传 `{"kind":"pack_verify","verification":{"source_job_id":"archive-job-id","copy_path":"/backup/copy.zip"}}`。省略 `copy_path` 核验原产物。副本可独立核验，需授权范围内相同扩展名的绝对文件路径，拒绝符号链接。CRAM 须附同名 `.cram.crai`。依照已完成归档任务记录比对字节数和 SHA-256，不解包、不登记。大小不符报 `CONFLICT`，摘要不符报 `CHECKSUM_FAILED`。成功结果含 `{verified:true,source_job_id,source_kind,bytes,index_bytes,copy}`，ZIP 的 `index_bytes` 为 0。

- **副本识别**。原件仍可访问时，若所选副本指向原输出或其索引，返回 `SAME_FILE`。无法通过复查证明文件位于独立设备。
- **解包后复核**。传 `{"kind":"pack_verify","recovered":{"source_job_id":"archive-job-id","directory":"/restored/data"}}` 至 `POST /jobs`。只能选择一种复核模式。同时复查解包目录及原输入位置的授权。FASTQ 核对目录不得与任一端的原目录相同，仪器核对目录还不得与原目录相互包含。仅接受已完成的 `reads_zip` 或带 `inventory_sha256` 的 `instrument_zip`。原 ZIP 无须在场，不读取解出来的清单。按原记录核对已解包内容，成功结果为 `{verified:true,recovered:true,source_job_id,source_kind,files,bytes,skipped}`。FASTQ 只检查指定条目，此时 `skipped` 固定为 0。仪器任务还返回原归档的 `source_skipped`，和复核目录的 `skipped` 分开计数。跳过目录按一项计算。复核路径仅留在私有记录。
- **仪器内容摘要**。版本 1 以 `GenomeDock`、`instrument-inventory`、`v1` 三个依次以零字节结尾的 ASCII 字符串开始，接文件数。按 `data/` 下相对路径的 UTF-8 字节顺序排序，分隔符为 `/`。每项依次附路径字节数、路径字节、原始文件字节数和 32 字节的 SHA-256 原值。整数统一为无符号 64 位大端序，对上述字节流取 SHA-256，保存小写十六进制值。此值保存在任务中，不改变 ZIP 布局。目录预览的元数据指纹不参与解包核验。
- **失败后检查**。`POST /jobs/{id}/archive-inspection` 传 `{}`，仅适用于三种已失败、已取消、已中断的归档任务。响应为 `{directory,output_name,output_status,index_status}`。状态为 `present`、`absent` 或 `unknown`，ZIP 的索引状态为 null。按当前授权检查原定位置的指定文件，目录不可安全访问返回 403。结果不证明归属或完整性，不遍历目录。

### 从可信清单复查

无需旧任务。客户端本机读取最多 2 KiB 的 UTF-8 `SHA256SUMS.txt`，按用户选定的已授权绝对路径发送请求。ZIP 请求示例如下，示例哈希需替换为真实的 64 位十六进制 SHA-256。

```json
{
  "kind": "pack_verify",
  "portable": {
    "path": "/backup/sample.zip",
    "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
  }
}
```

- CRAM 另传 `portable.index_sha256`，读取 `<路径>.crai`。ZIP 应省略索引或传 null。两种模式都拒绝链接、多硬链接和未经授权的位置。不得与 `verification`、归档输入、输出或断点参数混用。相同 `client_request_id` 改变清单目标或摘要会返回冲突。
- 可选的 `GenomeDock-reference.json` 包含 `{schema:1,kind,sha256,index_sha256,reference}`，其中 `reference` 为任务记录中的四个字段。浏览器核对成品和索引摘要后，向服务端同时提交顶层 `reference_id` 及 `portable.reference_sha256`。服务端对已登记参考重新核对序列摘要及未压缩 FASTA 的文件 SHA-256。参考不一致可返回 `REFERENCE_MISMATCH`。
- 此类任务公开参数仅含 `{portable:true}`。成功时返回 `{portable:true,verified:true,bytes,index_bytes}`，实际核验参考成功才增加 `reference_verified:true`。摘要不匹配时任务以 `CHECKSUM_FAILED` 结束。该模式不打开 ZIP 内容或解码 CRAM，不登记、关联或覆盖文件。

### 换机后复核解包文件

先在新机用可信的 `SHA256SUMS.txt` 成功完成上述 ZIP 复查。自行将 ZIP 解到新的私有目录，再向 `POST /jobs` 提交以下结构。示例字节数和摘要仅为占位值。

```json
{
  "kind": "pack_verify",
  "recovered": {
    "source_job_id": "local-portable-zip-check-id",
    "directory": "/restored",
    "receipt": {
      "format": "GenomeDock-extracted-v1",
      "kind": "reads_zip",
      "archive_sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "archive_bytes": 512,
      "input_bytes": 128,
      "files": [
        {"entry":"R1.fastq","bytes":128,"sha256":"abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789"}
      ]
    }
  }
}
```

- 网页读取原机导出的 `GenomeDock-extracted.json`（规范 v1 格式，最多 4 KiB）。`receipt` 是严格的 JSON 对象，摘要均为 64 位小写十六进制。只允许规定字段，整数不超过 2⁵³−1。`archive_bytes` 必须为正。省略 `receipt` 才走原机任务复核，显式 null 无效。
- `reads_zip` 选择解包文件所在目录。`files` 按顺序为 R1 和可选 R2，各用固定名 `R1.fastq`、`R2.fastq`，保留输入的 `.gz` 后缀。各项 `bytes` 为正且总和等于 `input_bytes`。只核对指定条目。
- `instrument_zip` 选择解包后的 `data/` 目录。用 `inventory_sha256,file_count,formats,skipped` 替换 `files`。`input_bytes` 允许 0–8 TiB，文件数为 1–40,000。`formats` 的键为上述七类小写扩展名（如 `bcl.gz`），各值为正且合计等于文件数。`skipped` 非负，与文件数之和不得超过 100,000。
- 来源必须是同库已成功的 `portable` ZIP 复查任务。原归档、普通副本复查、CRAM 或已解包复核任务均不可用。必须匹配原复查的 ZIP 文件 SHA-256 和实测字节数，错配返回 `CONFLICT`。参考摘要不能替代成品摘要。任务不重新打开 ZIP，也不从其中的清单取路径。
- 公开参数为 `{recovered:true,from_receipt:true,source_job_id,source_kind}`。成功结果在原机解包复核结果上增加 `from_receipt:true`，不带 `portable:true`。两处 `source_job_id` 均指新机的 ZIP 复查任务，`source_kind` 来自清单。目录和清单保存在私有任务记录中供重试。清单没有签名，结果不能证明来源可信、解包完整覆盖原运行目录或备份介质独立。

## 任务列表和会话

- `GET /jobs?group=archive&page=1&page_size=50` 返回 `{items,total}`。默认组 `all`，默认第一页、每页 50 项，最多 200 项。按创建时间倒序，同时间按写入顺序倒序。`archive` 包含三类归档及核验的所有状态，`failed` 包含失败、中断、取消。
- 发布产物阶段禁止取消。仅失败、取消或中断的任务可重试。`DELETE /jobs/{id}/checkpoint` 成功返回 `{"ok":true}`。若仍有活动任务或工作流使用断点则拒绝清理。清理中断且 `params.discard_pending` 为真时可重试。
- `GET /events` 是 SSE，NAS 会话在连接期间持续复核。断线重连后应重新拉取列表和详情。收到 HTTP 401 时清空本次会话中的敏感视图并重新登录。

## 接口速查

| Method | Path | 说明 |
|---|---|---|
| GET | `/health` | 健康状态（无需登录，不含路径） |
| GET | `/about` | 版本、许可、源代码地址、引擎版本 |
| GET | `/auth/status` · POST `/auth/setup` · `/auth/login` · `/auth/logout` | 管理员账号（NAS）。首次 `setup` 须提供 `{username,password,setup_code}`，设置码从服务端数据目录 `.service/setup-code` 读取，登录无需设置码。 |
| POST | `/account/password` · GET `/account/sessions` · DELETE `/account/sessions/{prefix}` | 账号安全 |
| GET | `/dashboard` | 首页统计（全部为真实值） |
| GET | `/assistant/providers` | 模型清单、自定义支持和离线状态 |
| POST | `/assistant/plan` | [复核操作标签或推荐下一步](#对话规划与推荐)，不启动任务 |
| GET | `/files?search=&format=&reference=matched\|unmatched&sort=&page=&page_size=` | 文件列表 |
| POST | `/files/register` `{paths:[…]}` | 登记（零复制） |
| GET | `/files/{id}` | 详情、参考匹配、候选资源 |
| POST | `/files/{id}/vcf/query` `{options,limit?}` | 本地 VCF 预览，最多 200 条，限时 30 秒 |
| POST | `/files/{id}/check` | 创建 quickcheck 任务 |
| DELETE | `/files/{id}/registration` | 仅移除记录 |
| POST | `/files/{id}/match` · PUT `/files/{id}/reference` `{reference_id}` | 自动匹配 / 关联（仅完全匹配可关联） |
| GET | `/fs/browse?path=` · POST `/fs/discover` `{path,max_depth}` | 授权目录浏览（NAS） |
| GET | `/references` · `/references/catalog?live=true` · `/references/{id}/contigs` | 参考库 / 官方资源 / 序列 MD5 |
| POST | `/references/import` `{path,name}` · `/references/download` `{resource_id,allow_reference_bt?,force_http?,client_request_id?}` · `/references/match` | 导入 / 下载 / 匹配，默认 HTTPS |
| DELETE | `/references/{id}` | 删除登记（被引用时 409 IN_USE） |
| POST | `/jobs` | 创建任务，按 `kind` 提交输入和输出参数 |
| POST | `/instrument/preview` · `/archive/space` | 预览仪器目录、查询归档输出卷空间 |
| POST | `/jobs/lookup` · `/jobs/{id}/archive-path` · `/jobs/{id}/archive-inspection` | 按请求号核对读段 ZIP、查看成品位置、检查未成功任务的原定输出 |
| GET | `/jobs?group=all\|running\|waiting\|completed\|failed\|archive&page=1&page_size=50` · `/jobs/{id}` · `/jobs/{id}/events` | 任务分页、详情和事件记录 |
| POST | `/jobs/{id}/cancel` · `/jobs/{id}/retry` | 取消 / 重试 |
| GET/POST | `/downloads` `{uri \| torrent_base64 \| resource_id}` | 列表含当前引擎的 `engine.dht_enabled`。新建目录任务时，两个下载接口均需当次 `allow_reference_bt: true`、设置 `prefer_bt`、额度允许和有效种子才能使用 BT，`force_http: true` 优先 |
| POST | `/downloads/{id}/pause` · `/resume` · DELETE `/downloads/{id}?delete_files=` | 控制 |
| GET | `/downloads/upload-quota/today` | 今日 BT 上传、配额、重置时间、`bt_blocked` 与 `effective_upload_bps`（字节/秒）。判断能否传输请读取布尔字段，详见[额度规则](DOWNLOAD_LIMITS.md) |
| POST | `/downloads/thunder-link` `{url}` | 生成 `thunder://` 链接 |
| GET/PUT | `/settings/{general\|performance\|downloads\|storage}` | 设置 |
| GET | `/engines` · POST `/engines/reprobe` | 引擎检测 |
| GET | `/monitor` | 资源监控历史 |
| GET/PUT | `/usage-stats` `{enabled}` · POST `/usage-stats/refresh` | NKN 匿名统计 |
| GET/POST | `/onboarding` | 首次启动向导 |
| GET | `/events` | SSE：`job_updated`、`files_changed`、`references_changed`、`downloads_updated`、`monitor`、`monitor_idle`、`usage_stats` |

常用任务 `kind` 包括 `quickcheck, index, faidx, cram_to_bam, bam_to_cram, to_fastq, bam_to_sam, sam_to_bam, vcf_bgzip, flagstat, stats, coverage, sha256, reads_zip, reads_cram, instrument_zip, pack_verify`（`reference_import` 由参考导入/下载自动创建）。

错误码：`REFERENCE_MISMATCH, REFERENCE_MISSING, DISK_SPACE_LOW, PATH_FORBIDDEN, FORMAT_UNSUPPORTED, INDEX_REQUIRED, ENGINE_NOT_FOUND, ENGINE_FAILED, DOWNLOAD_QUOTA_REACHED, CHECKSUM_FAILED, JOB_INTERRUPTED, OUTPUT_EXISTS, SAME_FILE, NOT_FOUND, INVALID_INPUT, CONFLICT, IN_USE, UNAUTHORIZED, FORBIDDEN, RATE_LIMITED, INTERNAL`。

## VCF workbench

`options` / `vcf_options`: `{region:"chr1:10-100", variant_id:"rs123", variant_type:"all"|"snps"|"indels", pass_only:false, min_qual:null}`. All fields optional. Regions use exact contig names, 1-based inclusive coordinates and streaming targets (no input index required). IDs match the input ID column; no online lookup. Filters combine with AND. Arbitrary BCFtools expressions and file-list arguments are not accepted.

`POST /files/{id}/vcf/query` returns `{rows,has_more,limit,tool_version}`; each row contains `chromosome,position,id,reference,alternate,qual,filter,info_depth`. Missing QUAL/INFO DP are null; INFO/DP is site-level. Preview default is 100 rows, maximum 200, 4 MiB and 30 seconds, with two concurrent previews. No sample genotypes are returned.

`POST /jobs` with `kind:"vcf_stats"` computes whole-file SN/TiTv statistics, storing `stats_json.vcf` on the input. `kind:"vcf_filter"` accepts `vcf_options`, `output_dir`, `output_name` (must end `.vcf.gz`) and `create_index` (default true). The full filtered VCF retains all samples, is verified before publication, and is registered as a new file. CSI indexing requires sorted input. Both operations use the cancellable job queue and never overwrite source or existing outputs.

## Chip review (research preview)

Use authenticated JSON POSTs under `/api/v1/kinship/chip`. Preview, comparison and marker requests require `research_only:true` and `minor:"none"` or `minor:"authorized"` after the required guardian review. Do not log requests or cache responses. The file must already be in an authorized local directory on the machine running GenomeDock.

For BAM/CRAM, pass a fresh random UUID as `run_id` to `/compare` and keep that request open. Set `checkpoint:true` only with both participants’ permission. Repeat with a new UUID and the same reviewed inputs to resume. After service restart obtain a new preview token. A pause returns `paused:true`, `completed` and `chromosomes` only. A completed scan includes `resumed` and per-chromosome `coverage` rows with `chrom`, `targets`, `eligible`, `comparable` and `uncovered`.

POST `{"action":"status","run_id":"…"}` to `/control` for `phase`, `chrom`, `checked_bytes` / `check_bytes`, `processed` / `total`, `completed` / `chromosomes`, `resumed`, `elapsed_seconds` and nullable `eta_seconds`. An unknown valid handle returns idle. Use the comparison response for completion. Other actions with a handle are `pause` during a checkpointed scan, `cancel` during a run and `discard` for a paused run. After explicit confirmation, `{"action":"purge"}` without a handle deletes all chip checkpoints on the service while idle.

- `/preview` accepts `consent:true` and a `chip` object with `path`, `format` (`wegene`, `23andme`, `ancestry`), `forward:true`, `assembly` (`GRCh37` or `GRCh38`) and `measured` (true only for a verified direct-only export). Returns counts, provenance, build evidence and a process-local `token`. A preview with no eligible calls cannot be used for analysis.
- `/compare` accepts `left` and exactly one of `right` (chip), `vcf_id` or `alignment_id`. Both sequencing modes require `reference_id` and a directly measured, registered single-sample input. Each chip object must include its preview token. Set `consent_left`, `consent_right` and `distinct` only after both samples have been authorized and their distinct provenance confirmed. The response contains source counts, incompatibilities, comparable sites and IBS0/1/2 totals overall and by autosome. No relationship label, likelihood or genotype list is returned.
- With `alignment_id`, the service checks the indexed BAM/CRAM and reference before and after the scan. The response adds `alignment.format` (`bam` or `cram`) and `alignment.uncovered` (target positions without a caller record, included in `wgs.missing`). The denominator `wgs.records` is the number of eligible chip targets. `wgs.unpaired` counts eligible alignment calls minus comparable calls. Allow up to two hours for this request. Partial results are never returned.
- `/markers` accepts the previewed `chip` with its token, `consent:true` and `show_genotypes:true` after separate permission. Returns sensitive calls from a fixed catalog, with unknown, unsupported and mismatched entries distinguished. Exclude this response from comparison exports.

Input is read again and checked against the preview. On a changed source or service restart, repeat the preview. See [file and provenance requirements](USER_GUIDE.md#微基因与全基因组比对).

## Local frequency library and research reports

Authenticated POST routes under `/api/v1`. Treat requests and responses as sensitive. Do not log bodies or cache results.

- `/frequencies` accepts `{"action":"list"}`, `{"action":"import","licensed":true,"panel":Input}` or `{"action":"delete","id":digest}`. List returns Panel[], import returns Panel, delete is restricted to imported entries. See the [source and input schema](FREQUENCIES.md).
- `/kinship` accepts file IDs `left_id` (A), `right_id` (B), optional `third_id` (C), `reference_id`, corresponding `consent_left`, `consent_right`, `consent_third`, `minor` (none or authorized) and `research_only:true`. Optional `panel_id` requires `confirm_model:true`. With this option all counts refer to the selected panel. Status `ok` provides per-site `rows` and `log10_cpi`. Panels with `multiple_per_chromosome:true` return `individual_only` on success, rows and null log value. Other failure statuses return empty rows and null log value. Do not interpret these as zero.
- `/kinship` and `/kinship/chip/compare` with `vcf_id` default to FILTER PASS. Explicit `allow_unfiltered: true` also accepts `.` with all other checks intact. It is rejected for the parentage index panel and non-VCF chip comparisons. Explicit filter failures remain excluded. `filter.mode` is `strict` or `compatibility`. `pair_candidates` and `trio_candidates` count otherwise comparable sites with at least one `.` once per comparison. `pair_used` and `trio_used` count such sites used, zero in strict mode.
- `/kinship` also returns `calls`, one `{reference, unfiltered, unfiltered_candidates}` object per sample in A, B, C order. `reference` counts eligible 0/0 calls, `unfiltered` counts included calls whose FILTER is `.`, and `unfiltered_candidates` counts otherwise eligible `.` calls even in strict mode. Reference records with ALT `.` count as `unsupported` instead. If `reference` is close to zero the VCF has almost no usable reference calls, and `ibs0`, `known_ibs0` and `mendel_errors` are understated. `/kinship/chip/compare` with `vcf_id` returns the same object as `wgs_calls`.
- `/profiles` accepts `{"action":"traits","id":"<profile ID>","topic":"blood","consent":true}`. Supported topics are blood, hair, eyes, texture, earwax, lactose, height, skin and alcohol. Request fresh consent per analysis. Missing or rejected calls do not imply a reference genotype. Omitting `predict` or setting it to false preserves edition 1. Explicit `predict:true` with separate permission returns a `prediction` object with edition 3 for eyes (six markers) or edition 2 for blood (three), hair (six), texture, skin and alcohol (two each), earwax, height and lactose (one each). Blood returns candidate and reason. Eye scores are ordered blue, intermediate, brown. Hair returns pigment and red cohort counts or a reason. Null means unavailable. See [limitations](TRAIT_MODELS.md).

- On successful built-in GD110 comparisons, `model.log10_cpi` stays null. A separate optional `model.subset` supplies GD22 `release`, `sha256`, `rsids`, `excluded` (88) and `log10_cpi`. If only the subset cannot distinguish a pair, `subset_status` is `identical` and no subset statistic is returned.
- `/profiles` accepts `{"action":"trait_report","id":"<profile ID>","consent":true,"predict":true}` for a separately authorized six-topic export. Both flags are required. Returns six single-topic results for the same profile with model editions as above. With fresh permission covering all nine topics, send `extended:true` to include height, skin and alcohol. Omission or false retains the legacy six. The six association topics supply `summary_zh`, `summary_en` and a nullable `reason`. Generate the PDF locally after checking shared calls.

- Optional `/kinship` parameters `confirm_linkage:true` and `linkage` must appear together with a confirmed eligible GD110 panel. See [input requirements](FREQUENCIES.md#双位点连锁研究). If full and subset checks pass, `model.linkage` contains `rsids`, `sha256`, `n` (haplotypes), `d`, signed `d_prime`, `r2`, `recombination`, `numerator`, `denominator`, and `pi`. No joint product is computed. Treat absence as unavailable.
- The web client derives an optional EUREYE top-score band locally. Edition 3 iris scores are unchanged. Do not interpret the band as three calibrated class probabilities.

## GD110 and polygenic research options

- `POST /recombination` accepts `{"action":"status","assembly":"GRCh38"}` or explicit `download`, for GRCh37 or GRCh38. Returns ready, supported, offline, source, release and ZIP sha256. Status performs no network access. Offline mode forbids a cache miss from downloading.
- With matching GD110 consent, add `confirm_joint:true` and `joint` to `/kinship` using the [aggregate schema](FREQUENCIES.md#gd110-全面板联合模型). Mutually exclusive with linkage. On success, `model.joint` includes markers, chromosomes, pairs, n, min_count, max_r2, min_theta, max_theta, log10_cpi, by_chromosome (22 log contributions), sha256 (normalized input) and map_sha256 (serialized cM vector). The top-level model.log10_cpi remains null. Absence means unavailable.
- `/profiles` action traits with consent, predict and polygenic true requests edition 4 for height or skin. For trait_report also require extended true. Omitting polygenic preserves legacy scope. See [weights](POLYGENIC.md) for model IDs, score, min and max. A rejected score is null with a reason. Chinese cohort aggregates stay in the browser and never enter these requests.

## Local research data

- POST `/frequencies` with a GD110 `panel_sha256` and action `phased_status` or `phased_table` for cohort diagnostics and raw counts. Action `phased_linkage` requires an ordered `rsids` pair, four positive cells and a verified local map. Action `phased` requires every pair to pass. Neither downloads anything. See [checks and builtin flags](PHASED.md).
- POST `/height-models` with `{"action":"status","model":"PGS002803"}` for local readiness. To download, change action to `download` and explicitly include `"accept_terms":true`. The only other model is PGS002748. No profile is accepted here.
- POST `/profiles` with `{"action":"height_pgs","id":"<profile>","model":"PGS002803","consent":true,"research_only":true}` for a local [weighted score](HEIGHT_PGS.md). Inspect called, total, weight_coverage, min_score and max_score. A null score is unavailable. This action never downloads or updates a profile.

For the optional [GD110 sensitivity analysis](PHASED.md#零计数敏感性分析), send the exact phased_table object as joint with one extra field `regularize:true`, plus top-level `confirm_regularization:true` and all existing authorizations including `confirm_joint:true`. The strict phased_status.available flag may still be false. The primary log10_cpi and by_chromosome use k=1. model.joint.regularization contains k, zero_pairs, log10_cpi_k05 and log10_cpi_k2. sha256 refers to the original table. No change to the top-level CPI. Adult height calibration runs entirely in the browser.
