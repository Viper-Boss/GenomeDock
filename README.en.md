<p align="center"><img src="apps/desktop/src-tauri/icons/128x128.png" width="96" alt="GenomeDock"></p>

<h1 align="center">GenomeDock</h1>

<p align="center"><i>Built for love, to redraw the limits of life.</i></p>

<p align="center">
Open-source, privacy-first personal genome toolkit
</p>

<p align="center">
  <a href="https://github.com/Viper-Boss/GenomeDock/actions/workflows/ci.yml"><img src="https://github.com/Viper-Boss/GenomeDock/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/Viper-Boss/GenomeDock/releases"><img src="https://img.shields.io/github/v/release/Viper-Boss/GenomeDock?label=release" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-AGPL--3.0-blue" alt="AGPL-3.0"></a>
  <img src="https://img.shields.io/badge/platform-Windows%20%7C%20fnOS%20%7C%20Docker-555" alt="Platforms">
</p>

<p align="center">
  <a href="README.md">简体中文</a> · <b>English</b><br>
  <a href="https://github.com/Viper-Boss/GenomeDock/releases/tag/v0.1.8">Download v0.1.8</a> · <a href="#installation">Install</a> · <a href="docs/USER_GUIDE.md">User guide (中文)</a> · <a href="docs/media/genomedock-film.mp4">Watch the 66-second film</a>
</p>

Just received your sequencing files? Use **GenomeDock** to check the delivery, find the matching reference genome and see how much of your genome the reads cover. The graphical workspace runs on your computer or NAS and leaves the original files where you put them.

![Preview of a delivery check in the English interface](docs/media/incremental/delivery-review-en-1280-dark.png)

## First steps

1. **Register the originals.** Select files on your computer or in a folder that GenomeDock can access on your NAS. Registration records paths and file details without copying the data. Press `Ctrl+K` to find a file, job or tool.
2. **Check the delivery.** In **My genome → File check**, load the SHA-256 manifest from your sequencing provider. Review the order and total bytes before starting. A batch checks up to 24 files, one at a time. If a checksum differs, the batch stops. Keep the files and check the names, compression and source of the manifest.
3. **Choose a task below.** For a backup, start with ZIP. For alignment or coverage analysis, verify the reference first. Check the destination and available space before confirming a job.

| Files you have | Goal | What to do |
| --- | --- | --- |
| Instrument folder or FASTQ / FQ, including `.gz` | Keep a copy | In **Convert**, [archive an instrument folder](docs/media/incremental/instrument-pack.png) or [pack FASTQ files](docs/media/incremental/fastq-zip.png). Check the skipped items. The unencrypted ZIP preserves the bytes and relative paths of selected files only. |
| Single-end or paired-end short reads in FASTQ | Browse an alignment | Select [CRAM compression](docs/media/incremental/fastq-cram.png) and a verified FASTA. This creates a CRAM and CRAI index. It changes read order and drops header comments. Keep the original FASTQ and reference. |
| CRAM / BAM / SAM | Inspect coverage or convert files | Start with a quick structural check. Convert between CRAM and BAM, extract FASTQ or build an index. BAM stores alignments. Extracted reads may differ from the original FASTQ. |
| VCF / VCF.gz / gVCF | Explore variants | Filter by region, existing rsID, type or quality in the VCF workbench. Export a new BGZF-compressed VCF. Check which assembly the coordinates refer to first. |
| FASTA | Add a reference | Verify the local FASTA. GenomeDock compares the per-sequence M5 values in the CRAM header with the reference MD5 checksums. Names alone cannot establish a match. Ask your provider for the exact reference if they disagree. |

[Batch verification](docs/USER_GUIDE.md#批量核对并打包) · [Archive options](docs/USER_GUIDE.md#测序归档与参考压缩) · [Check a backup on another device](docs/USER_GUIDE.md#换机或重装后用清单复查) · [Check extracted files](docs/USER_GUIDE.md#核对解包文件)

> **New in v0.1.8**
>
> Alignment conversions check BAM and CRAM inputs and verify record counts, order and required fields before saving. VCF kinship comparisons default to PASS. Creating the first administrator through the web UI requires a local setup code. See the [changelog](CHANGELOG.md).

> **New in v0.1.7**
>
> [Compare direct chip calls](docs/USER_GUIDE.md#微基因与全基因组比对) with a BAM, CRAM, VCF or second chip. Track read scans and resume with both participants’ consent. Review target coverage and export a local PDF. This research preview cannot establish or exclude parentage.

> **New in v0.1.6**
>
> [Review coverage and local alignments](docs/USER_GUIDE.md#local-review-tools) one BED interval at a time. Preview either diagnostic export in Settings. Four [public references](docs/BT_DISTRIBUTION.md) have pinned SHA-256 digests after verification against publisher MD5 lists. HTTPS is the default. Check the [upload limits](docs/DOWNLOAD_LIMITS.md) before opting in to BitTorrent.
>
> Run [Library check](docs/USER_GUIDE.md#library-check) to find unavailable files, stored checksum matches and files that only match in size. Pick two across pages to compare, review the read volume before hashing, or open either file's job history.
>
> [PR #51](https://github.com/Viper-Boss/GenomeDock/pull/51) adds [issue filters and lookup by original line](docs/media/incremental/delivery-lookup-en-1280.png), [comparison with a corrected manifest](docs/media/incremental/delivery-compare-en-1280.png) and a [printable HTML summary](docs/media/incremental/delivery-report-en-1280.png). The export identifies files by number. Check the correspondence before saving it.

## Installation

Download the package for your platform and its matching `.sha256` file from the [v0.1.8 release](https://github.com/Viper-Boss/GenomeDock/releases/tag/v0.1.8). **Before upgrading, let active jobs finish and close the old app or stop its service.** Run only one service per application data directory.

| Platform | Package | Setup |
| --- | --- | --- |
| Windows 10 / 11 x64 | `GenomeDock_0.1.8_x64-setup.exe` | [Check the download](#code-signing) and run the installer. It includes samtools, BCFtools, bgzip, tabix, Minimap2 and aria2. No WSL required. |
| fnOS x86 | `genomedock_0.1.8_x86.fpk` | Use manual installation in App Center. Create an administrator account and grant access to the data folder. |
| fnOS ARM64 | `genomedock_0.1.8_arm.fpk` | Follow the same steps. Open the desktop shortcut or visit `http://<NAS-address>:17878`. |

<details>
<summary><b>Build and run with Docker Compose</b></summary>

Replace `/path/to/genomes` in [compose.yaml](packaging/docker/compose.yaml) with a directory on the host. The container sees it as `/genomes`. New installations start with anonymous statistics off. You can opt in during first-run setup or in Settings. Run this command from the repository root.

```bash
docker compose -f packaging/docker/compose.yaml up -d --build
```

To create the first administrator, run `docker compose -f packaging/docker/compose.yaml exec genomedock cat /data/.service/setup-code` on the server and enter the one-time code in the web form. A restart replaces the code. Keep it private. Existing administrators can sign in as usual.

Open `http://<host>:17878` on a trusted network. Consider mounting the originals read-only and providing a separate writable folder for outputs. See [packaging and deployment](docs/PACKAGING.md).

</details>

## Explore your data

| Question | Where to look |
| --- | --- |
| Did I get the advertised 30× coverage? | [Whole-genome QC](docs/USER_GUIDE.md#基因组工作台) shows measured depth and coverage by chromosome. Export a PDF or HTML report. Open an interval in local IGV.js to inspect reads alongside a compatible variant track. |
| What records are available near a gene? | [Find a gene](docs/USER_GUIDE.md#本地基因注释与证据浏览) in local GENCODE annotations and check ClinVar evidence. [Annotate a VCF](docs/USER_GUIDE.md#批量注释个人-vcf), keep bookmarks and notes by profile, or [compare two local snapshots](docs/media/incremental/personal-changes.png). |
| What if two files use different references? | [VCF liftover](docs/USER_GUIDE.md#变异归一化与参考版本转换) uses a matching chain file and saves rejected records separately. BAM and CRAM require [realignment](docs/USER_GUIDE.md#跨参考重新比对). Review the resource estimate and optionally save verified chunks for retries. |
| Can I see the whole genome at once? | [Genome Studio](docs/USER_GUIDE.md#基因组影室) displays depth, variant density and bookmarks. Create a wallpaper offline with synthetic patterns before adding any personal files. |

| [Chromosome overview](docs/media/incremental/chromosomes44.png) | [Synthetic DNA artwork](docs/media/incremental/artwork44.png) |
| --- | --- |
| ![Chromosomes in the 3D viewer](docs/media/incremental/chromosomes44.png) | ![A double helix wallpaper](docs/media/incremental/artwork44.png) |

**Research preview.** See the [validation notes](docs/INCREMENTAL.md) for QC, reference conversion, evidence browsing and visualization. Missing data, uncovered regions and unmatched records do not establish a normal result. Use [kinship comparisons](docs/USER_GUIDE.md#亲子比对与本地-pdf) and [trait models](docs/TRAIT_MODELS.md) only with permission for personal research. Do not use these results for diagnosis, treatment decisions or legal parentage testing.

<details>
<summary>More screenshots, guides and research methods</summary>

- **Interface** · [Dark workspace](docs/media/incremental/night41.png) · [Files](docs/media/screenshot-files.webp) · [Convert](docs/media/screenshot-convert.webp) · [References](docs/media/screenshot-references.webp) · [Downloads](docs/media/screenshot-downloads.webp) · [Jobs](docs/media/screenshot-jobs.webp)
- **Backups** · [Batch archives](docs/media/incremental/batch-plan.png) · [Pick a reference](docs/media/incremental/reference-choice.png) · [Verify a copy](docs/media/incremental/archive-verify.png) · [Offline resources and recovery](docs/USER_GUIDE.md#离线版本与恢复)
- **Personal workspace** · [Profiles and bookmarks](docs/USER_GUIDE.md#个人变异档案与收藏) · [Locus evidence](docs/media/incremental/personal-locus.png) · [Chromosome overview](docs/USER_GUIDE.md#染色体概览与个人变异汇总) · [Year in review](docs/media/incremental/personal-year.png)
- **Methods** · [Parentage indices and frequencies](docs/USER_GUIDE.md#亲权指数与频率库) · [Phasing and zero counts](docs/PHASED.md) · [Polygenic scores](docs/POLYGENIC.md) · [Height calibration](docs/HEIGHT_PGS.md) · [Eye color calibration](docs/IRIS_CN.md)

</details>

### WeGene and 30× WGS comparison (research preview)

Direct chip + BAM/CRAM scans show [live progress and a time estimate](docs/media/incremental/chip-progress.png). With both participants’ permission, enable local checkpoints to resume after a restart. The [coverage chart](docs/media/incremental/chip-coverage.png) shows how many direct chip targets can be compared and explains gaps such as low quality or missing records.

Open **WeGene / other chips → Chip + BAM / CRAM** in the kinship workspace. Review direct calls from a WeGene Basic-style export and confirm the build and forward strand. Select another person's registered, indexed single-sample alignment and verified reference. GenomeDock calls the chip targets locally without creating a VCF. An existing WGS VCF or a second chip can also be used. Review shared sites by chromosome and export a summary PDF. Tested on synthetic samples only. These counts cannot establish or exclude parentage. [Requirements and example](docs/USER_GUIDE.md#微基因与全基因组比对)

## AI autopilot

The manual workspace opens by default. Select **AI autopilot** in the top bar to switch to chat. Try this request.

> Compress paired FASTQ to CRAM, run QC, show a chart and prepare a PDF

A limited set of English and Chinese commands works locally **without an API key**. Choose the files, reference and destination. Confirm compression and QC separately, then review the chart before saving the report. You can still track submitted jobs after switching back to the manual workspace.

| [Chat workspace](docs/media/incremental/assistant-home.png) | [QC chart](docs/media/incremental/assistant-followup.png) |
| --- | --- |
| ![Chat in dark mode](docs/media/incremental/assistant-dark.png) | ![QC results from synthetic data](docs/media/incremental/assistant-followup.png) |

For optional suggestions, [configure your own API](docs/USER_GUIDE.md#设置自己的-api) in Settings. Choose OpenAI, DeepSeek, Ollama or a compatible endpoint. GenomeDock ships without a model account or key. Testing the connection sends a real request and may incur charges. Models receive fixed action labels and required configuration only. They cannot select samples or start tools. Review the labels before sending, or stay with local commands. [Chat privacy](docs/PRIVACY.md#对话与自填-api)

## Privacy and security

- Personal genome files, paths, chat text and analysis results stay on your computer or self-managed NAS. Keep exported reports and manifests private.
- Turn off anonymous statistics in Settings. The 24-hour, 30-day and 90-day figures count NKN subscription addresses. They do not measure concurrent users.
- **Fully offline mode** disables statistics, the download engine and model requests, including Ollama. Prepare references, indexes and tools in advance. BitTorrent is reserved for public reference data.
- The desktop service listens on `127.0.0.1`. NAS access requires sign-in. Use trusted HTTPS for remote access. See [privacy](docs/PRIVACY.md) and [security](docs/SECURITY.md).

## Code signing

The Windows installer is **unsigned**. Download it from the release page. In PowerShell, run the following command in the download folder and compare the entire hash with the matching `.sha256` file. If they differ, stop and check the download.

```powershell
Get-FileHash .\GenomeDock_0.1.8_x64-setup.exe -Algorithm SHA256
```

Windows SmartScreen may display a warning. If you trust the source and have verified the file, choose **More info → Run anyway**. The public [GitHub Actions workflow](.github/workflows/packages.yml) builds the packages from source.

## Build from source

Use stable Rust, Node.js 22 and pnpm 10. Follow the [packaging guide](docs/PACKAGING.md) to prepare the [external tools](packaging/engines/). Replace the example path with a local directory. Run these commands at the repository root to serve the app at `http://127.0.0.1:17878` on this computer.

```bash
pnpm -C apps/web install --frozen-lockfile
pnpm -C apps/web build
cargo test
cargo run -p genomedock-server -- serve --bind 127.0.0.1 --root /path/to/genomes --port 17878
```

[Architecture](docs/ADR-001.md) · [HTTP API](docs/API.md) · [Development plan](docs/PLAN.md) · [Changelog](CHANGELOG.md) · [Film source](promo/)

## Roadmap

See the [development plan](docs/PLAN.md) for near-term engineering work. The longer-term ideas below depend on scientific advances, ethical review and legal approvals. They carry no delivery commitments.

| Stage | Direction | Status |
| --- | --- | --- |
| 01 | A personal genome workspace for conversion, indexing and verification | Available |
| 02 | Exploring links between genetics and facial appearance | Next research direction |
| 03 | Early warning of inherited risks | Planned |
| 04 | Personalized lab-grown blood | Long-term vision |
| 05 | Growing organs from a person's own cells | Long-term vision |
| 06 | Physical rejuvenation | Long-term vision |
| 07 | Exploring the limits of lifespan | Long-term vision |
| 08 | Reaching the stars | Long-term vision |

## Support GenomeDock

GenomeDock is a free, open-source project built in spare time. Small contributions help cover development costs. See [sponsorship options and QR codes](README.md#赞助) for Alipay, WeChat Pay and cryptocurrency. Check the address and network on that page before sending funds.

## License

Copyright (C) 2026 Viper-Boss and GenomeDock contributors.

[GNU AGPL-3.0-only](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
