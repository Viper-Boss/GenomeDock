# Changelog

## 0.1.8 — 2026-12-30

- 格式转换不再向结果文件新增本机路径。BAM / SAM / CRAM 互转不记录命令行（`@PG CL`），新生成的 CRAM 按已验证的 MD5 标识参考，不含参考文件路径（`@SQ UR`）。源文件头里原有的 `@PG` 内容会保留。旧版生成的文件不会自动改写，分享前请用新版从原始文件重新转换。把旧版的结果再转一次，里面已有的路径不会消失。在其他软件里打开新的 CRAM 时，可能需要手动指定参考 FASTA。
- 亲子比对和芯片比对会识别仅记录变异的 VCF。缺少写明 ALT 的 0/0 记录时提示 IBS0 偏低，IBS0 为 0 则显示为无法判断。
- VCF 亲缘和芯片比对默认只接受 PASS。显式兼容模式可纳入未过滤的 `.`，仍要求 GQ ≥ 20、DP ≥ 10。界面和 PDF 区分候选与实际使用数。计算亲权指数时禁用兼容模式。
- BAM / CRAM 转换或提取 FASTQ 前强制检查输入。比对格式互转会在发布前额外扫描输入和输出，核对读段数、顺序及 11 个必填字段。大文件转换耗时会增加。
- NAS 新建管理员需要一次性设置码。支持 HTTPS 安全 Cookie、指定反向代理和网页 CSP。新安装默认关闭匿名统计。更新 Rust 依赖并加入 RustSec 检查。
- VCF 文件头缺少序列 MD5 时仍会拒绝，但会说明原因，并提示先运行「变异归一化」。
- 质控报告的深度分布与平均深度改用相同的读段，不计重复、质控失败和次要比对。注明平均深度的分母，另列已覆盖位置的平均深度。旧结果会标明口径不同，重新运行即可更新。测序统计摘要同样不再计入这些读段，总量请看 Flagstat。

- Conversions no longer add local paths to the output. SAM, BAM and CRAM conversions skip the `@PG` command line, and a new CRAM identifies its reference by verified MD5 without `@SQ UR`. Existing `@PG` lines from the source are kept, and files made by older versions are not rewritten. To share such data, convert the original file again. Converting an older result keeps the paths it already has. Other programs may need to be told which reference FASTA to use for a new CRAM.
- Kinship and chip comparisons detect variant-only VCFs. Without 0/0 records that name an ALT allele the report warns that IBS0 is understated and shows a dash instead of zero.
- VCF kinship and chip comparisons default to PASS. Explicit compatibility mode accepts unfiltered `.` records with GQ ≥ 20 and DP ≥ 10. Reports and PDFs distinguish candidates from used sites. The parentage index requires strict mode.
- BAM and CRAM input checks are mandatory before conversion or FASTQ extraction. Alignment conversions scan both files to verify read counts, order and the eleven required fields before publishing. Large jobs take longer.
- First administrator setup now requires a local code. Added HTTPS cookie and trusted proxy options, a web CSP, opt-in statistics defaults, Rust dependency updates and RustSec checks.
- A VCF header without sequence MD5s is still refused, with an explanation and a pointer to Normalize variants.
- The QC depth distribution and mean depth now use the same reads, without duplicates, QC failures and secondary alignments. Reports state the denominator and add the mean over covered positions. Older results are labelled. The stats summary follows the same filter, see Flagstat for totals.

## 0.1.7 — 2026-12-29

- 支持微基因基础版格式、23andMe 和 AncestryDNA 的原始分型表预检。可将实测位点与同参考版本的单样本 VCF、BAM、CRAM 或另一份芯片在本地比对。
- 直接扫描 BAM / CRAM 时显示进度和预计剩余时间。双方授权后可启用加密断点，重启后复用已完成的染色体。默认不保存断点。
- 按染色体展示可比位点及缺失、低质量等原因，支持本地导出 PDF。仅用合成样本验证，实际批次兼容性和完整 30× 数据性能待验证。研究预览，不能据此确认或排除亲子关系。

- Added live chip + BAM/CRAM scan progress, an estimated time remaining, optional encrypted chromosome checkpoints and pause/resume across restarts. The results view now shows how many direct chip targets were comparable and where coverage was lost.

- Compare a raw WeGene-style chip directly with a registered BAM or CRAM. The local service uses bcftools at eligible target positions, including supported reference calls. Missing and low-quality sites remain unknown. Added direct-read quality controls, summary PDF and an offline GRCh38 chr21 browser test.

- Added local review of WeGene Basic-style raw genotype tables, 23andMe and AncestryDNA. Compare confirmed direct chip calls with an indexed single-sample WGS VCF or another chip on the same assembly. Includes quality exclusions, chromosome summaries, an opt-in marker viewer and a local summary PDF. Research preview with synthetic fixtures only. No parentage decision or probability.

## 0.1.6 — 2026-12-29

- 修复服务停止后立即重启偶尔误报数据目录仍在使用的问题。仍在运行的实例继续独占目录。
- Fixed intermittent directory lock conflicts on immediate restart. Active instances keep exclusive access.

- 质控报告增加覆盖图表，IGV.js 支持会话内标记、BED3/4 导入和长区间分页。修复部分窗口宽度下区间末端舍入触发的误报。
- 四份公开参考新增固定校验值及可复现种子。默认 HTTPS，参考 BT 逐次确认。加强额度保护和旧下载恢复检查，提供可选的系统限速说明和 Windows 预览脚本。
- 系统设置支持预览和保存两档本地诊断 JSON。新增离线回归和合成数据转换基准。
- Explore depth charts and session-only BED intervals, review two levels of local diagnostics and verify four public references. Reference torrents now require per-download consent. Upload guards cover restarts and prevent implicit peer transfers on legacy web downloads.

- 文件库增加只读体检、跨页双文件对比、按需依次复算 SHA-256 和按输入或输出查任务履历。修复末页移除登记后误报空库、切换详情残留旧操作和校验冲突后仍沿用旧摘要的问题。
- Check the library, compare two registrations across pages, recompute their checksums on request and trace input or output jobs. Fixed empty last pages, stale drawer actions and reuse of disputed checksums.

- 交付验收支持记录当前状态，按文件编号对照更正后的清单。原先一致但现在需要复核的文件排在前面。记录只保留在本页。
- Compare a corrected delivery list with results kept in this view. Files that lost a verified match appear first for review.
- 交付清单可按原因筛选问题，输入原始行号直接定位。空行也计入行号。与手填值一致的行单独统计。
- Filter manifest issues by reason or jump to an original line number, including across pages. Matching manual entries are counted separately.
- 在交付验收页预览并下载可离线打印的中英文核对单。按编号区分一致、不一致、待核对和需补充的项目，可筛选、翻页并从问题行定位到对应文件。下载包含全部所选记录，省略文件名、路径、任务 ID 和摘要值。
- Preview and print a local delivery summary after comparing checksums. Filter the preview, locate a file and return to the same row. The download includes the entire selection and unresolved list entries. Confirmation rechecks the measured files’ registrations without reading their contents again.

## 0.1.5 — 2026-12-28

### AI 接管模式 / Local task chat

- Keep the manual workspace as the default. Use a reversible, reduced-motion-aware transition to open a separate Chinese and English task chat. Review archive jobs and whole-genome QC, inspect the same report and explicitly save a PDF.
- Add optional OpenAI, DeepSeek, Ollama and user-specified Chat Completions configurations. No API key is bundled or persisted. Test the connection on demand, preview fixed action labels and ask for suggested next steps without sending prompts or genome data. Full offline mode blocks all model calls.

### 测序归档与副本核验 / Sequencing archives and verification

- Add byte-preserving ZIP archives for FASTQ and selected instrument files, optional reference fingerprints, and short-read CRAM with a required verified FASTA and CRAI index. Check original outputs or moved copies against saved SHA-256 values.
- Preview skipped instrument entries by reason and check space on each output volume. Review the actual single-job destination, or group up to 24 FASTQ files into 12 separate ZIP jobs.
- Import and check local FASTA files directly during packing. Validate existing index offsets, avoid overwriting verified references and redact import task paths.
- Review a local SHA-256 manifest, confirm up to 24 full reads at a time and stop on the first discrepancy. Open a checked FASTQ pair together for ZIP or reference-based CRAM packing.
- Protect previous checksums on file changes, commit check results with task status, and distinguish quick check failures from completed calculations. Hide check filenames by default.
- Export a checksum list and optional reference record. Verify ZIP or CRAM with its index in a fresh workspace, with an optional byte-for-byte check of the original FASTA.
- Check manually extracted files against the original ZIP job or an independent record bound to a ZIP verified on the new device. Ignore extracted manifests and show the scope of each check.
- Inspect expected output locations after an interrupted archive and recheck volume space during ZIP writes. Hide private input in JSON rejection messages.

### 个人工作台与任务 / Personal workspace and jobs

- Inspect local coverage gaps, review individual calls and favorite variants across local ClinVar snapshots, and export an annual workspace summary.
- Offer a first-run shortcut to packing, desktop path entry alongside the system picker and a dedicated reconnect screen that never resubmits a job.
- Page through task history, protect in-use files and references, recover queued work on restart, and stop live updates after session revocation.
- Protect active archive jobs and offline settings by checking exclusive access to the data directory before restart recovery. Close older versions before upgrading.

### 基因组影室 / Genome studio

- Add a local genome studio with rotatable schematic chromosomes, depth and VCF record density, gene search, favorites, regional coverage, IGV navigation and PNG/SVG export.
- Compare two QC reports on the same verified reference. Explore weighted depth or breadth changes, jump to a chromosome and export the selected metric as CSV after confirmation.
- Add six synthetic DNA art themes with 4K/8K PNG and looping WebP export. Optional local statistics only set a coarse visual density.
- Scrub, undo, redo and reopen local JSON artwork drafts. Keep manual artwork settings when switching studio tabs and exclude statistics presets from drafts.

### 构建 / Build

- Update the desktop packaging CLI, the separate promo project and GitHub Actions for checkout, Node, pnpm and artifact transfers. Include the verified aria2 license in fnOS and Docker packages and its OpenSSL notice on Windows.

## 0.1.4 — 2026-12-27

- Backport the upstream GLib string iterator fix (RUSTSEC-2024-0429) for Linux desktop builds. Add an optimized regression test.
- Validate NKN account sequence ranges before submitting subscriptions. Extend the offline interoperability and signature checks.

- Refresh the workspace, navigation, local search, login, onboarding and trait views. Add keyboard access and a direct VCF entry. Fix stale filters, job selections and disk usage labels.
- Add an opt-in GD110 joint estimate for pinned sparse tables, three shrinkage strengths and a four-page local PDF. Fix perfect-LD rounding at r² = 1.
- Estimate mean adult height in cm only with a complete score and compatible, authorized local calibration summaries that pass independent holdout checks. No population coefficients are bundled.

- Browse phased 1000 Genomes counts across 26 cohorts. Use eligible pairs with a verified map and inspect zero cells that block full-panel research.
- Compare Chinese iris photo studies and validate authorized local aggregates with held-out error bounds. No Chinese calibration curve is assumed.
- Add separate opt-in height scores for PGS002803 (GRCh37) and PGS002748 (GRCh38). Incomplete genotypes show coverage and bounds only.

- Add an opt-in GD110 joint research estimate with 88 cohort-matched adjacent pair counts, one-click GRCh37/38 recombination maps and a separate PDF section.
- Support browser-only evaluation of authorized Chinese iris cohort aggregates. No Chinese calibration curve is bundled.
- Add a four-site height contrast and three-site skin lightness model. The expanded nine-topic PDF checks 24 unique sites with separate consent.

- Model one preselected linked marker pair in a GD110 cohort using authorized aggregate haplotypes and a recombination fraction. Keep joint PI separate from GD22 CPI, including in the PDF.
- Add a grouped EUREYE calibration reference for iris scores. Keep raw scores unchanged after a small external check failed to show improvement.
- Add height, skin pigmentation and alcohol metabolism marker associations. Extend the opt-in report to nine topics and 20 distinct sites. Legacy requests retain their six-topic scope.

- Keep GD110 site-level evidence and report a separate, preselected GD22 subset CPI after full checks. Verify both panel fingerprints and show excluded counts in the UI and PDF.
- Update IrisPlex coefficients and document the 40-example comparison and outstanding discrepancies. Add local hair texture, earwax and adult lactase persistence associations and a separately authorized bilingual six-trait PDF.

- Add GD22 and GD110, five pooled frequency groups, panel filters and single-marker reporting for panels with repeated chromosomes. Preserve GD21 identifiers.
- Add separate opt-in research models for common ABO patterns, hair pigmentation and iris colour. Document input requirements and the observed discrepancy with published iris examples.

- Add a local 26-population SNP frequency library, licensed aggregate imports and optional duo/trio PI and CPI with complete-panel checks and a summary PDF. Research only, without parentage calls.
- Inspect seven ABO, hair and eye colour markers in consenting profiles. Report genotype quality, unknown calls and sources without clinical typing or appearance predictions.

- Separate local sample profiles with consent controls, bounded genotype and ClinVar filters, gene bookmarks and private research notes.
- Add an interactive chromosome ring and offline educational views of blood groups, hair colour, eye colour and hair texture.
- Compare consenting pairs or trios locally and export aggregate quality, IBS and Mendelian consistency counts to PDF. Research only. No parentage determinations or phenotype predictions.

- Install pinned GENCODE chromosome annotations on demand for matching GRCh37 and GRCh38 dictionaries. Verify SHA-256, retain older indexes and resume interrupted transfers within the active task.
- Inspect gene and transcript spans, then summarize PASS non-reference calls from an indexed single-sample VCF across a gene.
- Explore chromosome depth, breadth and VCF index record density. Scan local windows for low mean depth and open them in IGV.js.

- Index local GTF and GTF.gz exon records per reference. Search gene symbols and IDs and view transcript tracks in the local browser.
- Export aggregate QC as bilingual PDF or self-contained HTML in the selected language. Keep full sequence summaries in JSON.
- Browse local ClinVar releases by interval or exact allele with review status, missing evidence and conflicts. No medical interpretation.

- Add an experimental genome workspace for one-click local BAM/CRAM analysis. Run structural checks, create missing indexes and assemble a depth, coverage and flag summary from the same workflow. Optionally realign to another verified reference before QC.
- Browse bounded, indexed regions in an isolated local IGV.js viewer with optional MD5-checked BGZF VCF features. Export aggregate JSON without names or paths.

- Add optional verified BAM checkpoints for large realignments. Resume after cancellation or failure by re-extracting reads and reusing intact batches. Clear local checkpoints in Jobs.
- Queue realignments one at a time, size workers and buffers from available CPU and memory, and show before/after mapping metrics with local JSON export.
- Accept intact unmapped reads without a CIGAR and decode CRAM with the selected reference before computing flagstat.

- Preview local BAM/CRAM short-read realignment with Minimap2 2.31 and samtools. Verify source M5 and primary counts, sort and validate a new BAM, and publish its CSI alongside it.
- Add explicit GRCh37 ↔ GRCh38 Ensembl chain downloads for VCF liftover. Check fixed SHA-256 digests, direction and primary sequence identities. Reuse verified files offline.

- Normalize sequence VCFs with BCFtools. Optionally split multiallelic sites or atomize complex substitutions. Verify reference digests, REF, sorting and CSI.
- Add local Picard 3.5.0 VCF liftover with source and target FASTA checks, an explicit chain, rejected records and count reconciliation. Both workflows are experimental.

- Annotate a local VCF or VCF.gz copy per ALT using a selected ClinVar snapshot. Preserve sample columns and show match, conflict, missing and unsupported counts.
- Download dated GRCh37 or GRCh38 ClinVar releases from NCBI on request, verify before indexing and retain older versions. Offline mode blocks update requests.

- Show complete and partial M5 evidence for pinned Broad assembly19 and assembly38 dictionaries.
- Add optional verified checkpoints for coordinate-sorted BAM/CRAM conversion with explicit discard, retry and record count validation.
- Build versioned local ClinVar indexes from checksum-verified sites-only VCF files and show exact allele evidence, conflicts and missing values.

- Update zip and cookie, reject undecodable ZIP entry names, and require Rust 1.89 or newer for the locked ZIP dependency.

- Add the local tools catalog, staged workflows, verified HTTPS packages and static report previews.
- Guide local imports and conversion, require complete M5 evidence for automatic matching and roll back conflicting batches.
- Present measured QC and export summary metrics. Add an isolated manual figure and research checklist without genetic prediction.
- Add application-level offline controls, opt-in NKN check-ins for new users and usage cards with update status.

## 0.1.3 — 2026-10-08

### Added
- Local VCF workbench powered by BCFtools: whole-file variant statistics, bounded site previews by chromosome/region or existing variant ID, SNP/indel, PASS and minimum QUAL filters, and full filtered BGZF VCF exports with optional CSI indexes.
- Bundle pinned, checksum-verified BCFtools 1.24 in Windows, fnOS and Docker packages. Original files stay read-only; exports are verified before publication and run as cancellable jobs.

## 0.1.2 — 2026-09-28

- Download actions now show a reliable in-app confirmation. Active tasks can be cancelled; completed
  downloads show a delete button. Downloaded files are kept unless explicitly selected for deletion.
- Unexpected non-JSON server errors are shown as readable errors instead of a JSON parsing exception.
- Cancelling an active aria2 transfer now reports engine failures instead of silently hiding a running task.

## 0.1.1 — 2026-09-27

- Sponsor page and README: crypto addresses for USDT (TRC20), BTC, ETH and SOL, with QR codes and a
  wrong-network warning.

## 0.1.0 — 2026-09-27

First public preview.

- File registry (zero copy) with format detection and SAM header parsing.
- Reference genomes: import, faidx, per-sequence MD5, fail-closed matching, official catalogue.
- Jobs: CRAM↔BAM, FASTQ extraction, BAM↔SAM, VCF→BGZF, indexes, quickcheck, flagstat, stats,
  coverage, SHA-256; atomic outputs, cancel/retry, restart recovery.
- Downloads via aria2: HTTPS/FTP/magnet/torrent, BT with official web seeds, daily upload quota.
- Task-manager style resource monitor shown only while jobs run.
- Anonymous usage counts (24 h / 30 d / 90 d) via NKN (on by default, can be turned off). Check-ins are
  confirmed on chain before counts are re-read; NKN nodes are discovered automatically and cached, and
  custom nodes can be added in Settings.
- Light/dark themes, Chinese/English UI.
- Packages: Windows NSIS installer, fnOS x86/ARM64 fpk, Docker. Installers show the privacy notice for the
  anonymous statistics and let you decline them (`docs/PRIVACY.md`).
- Windows installer is not code-signed yet; downloads come with `.sha256` checksums.
- Sponsor page (sidebar → Sponsor): the story, the roadmap, Alipay / WeChat QR codes, reserved crypto addresses.
- Promotional film (`docs/media/genomedock-film.mp4`, source in `promo/`): 66 s, bilingual subtitles, original score.
