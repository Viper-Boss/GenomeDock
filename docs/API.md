# API（v1）

基础路径 `/api/v1`。所有响应为 JSON。错误格式：

```json
{ "code": "REFERENCE_MISMATCH", "message_zh": "…", "message_en": "…", "retryable": false, "job_id": null, "detail": "…" }
```

认证：桌面版 `Authorization: Bearer <token>`；NAS 版 Cookie `gd_session`。所有非 GET 请求必须带
`X-GenomeDock: 1`。创建型请求支持 `client_request_id` 防重复提交。

| Method | Path | 说明 |
|---|---|---|
| GET | `/health` | 健康状态（无需登录，不含路径） |
| GET | `/about` | 版本、许可、源代码地址、引擎版本 |
| GET | `/auth/status` · POST `/auth/setup` · `/auth/login` · `/auth/logout` | 管理员账号（NAS） |
| POST | `/account/password` · GET `/account/sessions` · DELETE `/account/sessions/{prefix}` | 账号安全 |
| GET | `/dashboard` | 首页统计（全部为真实值） |
| GET | `/files?search=&format=&reference=matched\|unmatched&sort=&page=&page_size=` | 文件列表 |
| POST | `/files/register` `{paths:[…]}` | 登记（零复制） |
| GET | `/files/{id}` | 详情、参考匹配、候选资源 |
| POST | `/files/{id}/vcf/query` `{options,limit?}` | 本地 VCF 预览，最多 200 条，限时 30 秒 |
| POST | `/files/{id}/check` | 创建 quickcheck 任务 |
| DELETE | `/files/{id}/registration` | 仅移除记录 |
| POST | `/files/{id}/match` · PUT `/files/{id}/reference` `{reference_id}` | 自动匹配 / 关联（仅完全匹配可关联） |
| GET | `/fs/browse?path=` · POST `/fs/discover` `{path,max_depth}` | 授权目录浏览（NAS） |
| GET | `/references` · `/references/catalog?live=true` · `/references/{id}/contigs` | 参考库 / 官方资源 / 序列 MD5 |
| POST | `/references/import` `{path,name}` · `/references/download` `{resource_id}` · `/references/match` | 导入 / 下载 / 匹配 |
| DELETE | `/references/{id}` | 删除登记（被引用时 409 IN_USE） |
| POST | `/jobs` | 创建任务：`{kind, file_id, reference_id?, output_dir?, output_name?, threads?, create_index?, quickcheck_after?, csi?, client_request_id?}` |
| GET | `/jobs?group=all\|running\|waiting\|completed\|failed` · `/jobs/{id}` · `/jobs/{id}/events` | 任务 |
| POST | `/jobs/{id}/cancel` · `/jobs/{id}/retry` | 取消 / 重试 |
| GET/POST | `/downloads` `{uri \| torrent_base64 \| resource_id}` | 下载列表 / 新建 |
| POST | `/downloads/{id}/pause` · `/resume` · DELETE `/downloads/{id}?delete_files=` | 控制 |
| GET | `/downloads/upload-quota/today` | 今日 BT 上传、配额、重置时间 |
| POST | `/downloads/thunder-link` `{url}` | 生成 `thunder://` 链接 |
| GET/PUT | `/settings/{general\|performance\|downloads\|storage}` | 设置 |
| GET | `/engines` · POST `/engines/reprobe` | 引擎检测 |
| GET | `/monitor` | 资源监控历史 |
| GET/PUT | `/usage-stats` `{enabled}` · POST `/usage-stats/refresh` | NKN 匿名统计 |
| GET/POST | `/onboarding` | 首次启动向导 |
| GET | `/events` | SSE：`job_updated`、`files_changed`、`references_changed`、`downloads_updated`、`monitor`、`monitor_idle`、`usage_stats` |

任务 `kind`：`quickcheck, index, faidx, cram_to_bam, bam_to_cram, to_fastq, bam_to_sam, sam_to_bam, vcf_bgzip, flagstat, stats, coverage, sha256`（`reference_import` 由参考导入/下载自动创建）。

错误码：`REFERENCE_MISMATCH, REFERENCE_MISSING, DISK_SPACE_LOW, PATH_FORBIDDEN, FORMAT_UNSUPPORTED, INDEX_REQUIRED, ENGINE_NOT_FOUND, ENGINE_FAILED, DOWNLOAD_QUOTA_REACHED, CHECKSUM_FAILED, JOB_INTERRUPTED, OUTPUT_EXISTS, SAME_FILE, NOT_FOUND, INVALID_INPUT, CONFLICT, IN_USE, UNAUTHORIZED, FORBIDDEN, RATE_LIMITED, INTERNAL`。

## VCF workbench

`options` / `vcf_options`: `{region:"chr1:10-100", variant_id:"rs123", variant_type:"all"|"snps"|"indels", pass_only:false, min_qual:null}`. All fields optional. Regions use exact contig names, 1-based inclusive coordinates and streaming targets (no input index required). IDs match the input ID column; no online lookup. Filters combine with AND. Arbitrary BCFtools expressions and file-list arguments are not accepted.

`POST /files/{id}/vcf/query` returns `{rows,has_more,limit,tool_version}`; each row contains `chromosome,position,id,reference,alternate,qual,filter,info_depth`. Missing QUAL/INFO DP are null; INFO/DP is site-level. Preview default is 100 rows, maximum 200, 4 MiB and 30 seconds, with two concurrent previews. No sample genotypes are returned.

`POST /jobs` with `kind:"vcf_stats"` computes whole-file SN/TiTv statistics, storing `stats_json.vcf` on the input. `kind:"vcf_filter"` accepts `vcf_options`, `output_dir`, `output_name` (must end `.vcf.gz`) and `create_index` (default true). The full filtered VCF retains all samples, is verified before publication, and is registered as a new file. CSI indexing requires sorted input. Both operations use the cancellable job queue and never overwrite source or existing outputs.

## Local frequency library and research reports

Authenticated POST routes under `/api/v1`. Treat requests and responses as sensitive. Do not log bodies or cache results.

- `/frequencies` accepts `{"action":"list"}`, `{"action":"import","licensed":true,"panel":Input}` or `{"action":"delete","id":digest}`. List returns Panel[], import returns Panel, delete is restricted to imported entries. See the [source and input schema](FREQUENCIES.md).
- `/kinship` accepts file IDs `left_id` (A), `right_id` (B), optional `third_id` (C), `reference_id`, corresponding `consent_left`, `consent_right`, `consent_third`, `minor` (none or authorized) and `research_only:true`. Optional `panel_id` requires `confirm_model:true`. With this option all counts refer to the selected panel. Status `ok` provides per-site `rows` and `log10_cpi`. Panels with `multiple_per_chromosome:true` return `individual_only` on success, rows and null log value. Other failure statuses return empty rows and null log value. Do not interpret these as zero.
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
