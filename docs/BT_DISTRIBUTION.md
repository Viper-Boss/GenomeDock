# 用 BT 分发参考基因组（维护者指南）

目录默认使用官方 HTTPS。只有下载设置和当次选择都允许、额度充足、内置种子通过检查时，才会为该任务使用 BT。没有可用节点时仍可从官方源下载。未配置校验值的条目不自动导入。

## 已核验的公开资源

2026-12-29 按官方 HTTPS 清单核对下载文件，另计算固定 SHA-256 供客户端导入前核对。下表对应目录的压缩文件。仓库仅包含种子元数据。其他资源没有沿用这些校验值。

| 文件与发布方清单 | 字节 | 发布方 MD5 | 本地复核 SHA-256 |
|---|---:|---|---|
| [GCA_000001405.15_GRCh38_no_alt_analysis_set.fna.gz](https://ftp.ncbi.nlm.nih.gov/genomes/all/GCA/000/001/405/GCA_000001405.15_GRCh38/seqs_for_alignment_pipelines.ucsc_ids/md5checksums.txt) | 872949833 | `a08035b6a6e31780e96a34008ff21bd6` | `fb4243ebb014caf27111f24dd62b7ce42160f28581da6f8fcd6cba5977778d02` |
| [GCA_000001405.15_GRCh38_full_analysis_set.fna.gz](https://ftp.ncbi.nlm.nih.gov/genomes/all/GCA/000/001/405/GCA_000001405.15_GRCh38/seqs_for_alignment_pipelines.ucsc_ids/md5checksums.txt) | 903026760 | `92d3088bc1c97478c37c2e13b620d50c` | `f9b3c6dcbf49223490b25e0005b869a266fb3f247feddd2e1f176fea9c2522a3` |
| [hg19.fa.gz](https://hgdownload.soe.ucsc.edu/goldenPath/hg19/bigZips/md5sum.txt) | 948731419 | `806c02398f5ac5da8ffd6da2d1d5d1a9` | `ac73947d38df63ccb00724520a5c31d880c1ca423702ca7ccb7e6c2182a362d9` |
| [hg38.fa.gz](https://hgdownload.soe.ucsc.edu/goldenPath/hg38/bigZips/md5sum.txt) | 983659424 | `1c9dcaddfa41027f17cd8f7a82c7293b` | `c1dd87068c254eb53d944f71e51d1311964fce8de24d6fc0effc9c61c01527d4` |

## 原理：确定性 Web Seed 种子
- `genomedock-server make-torrent` 为**官方文件**生成单文件种子：info 字典只包含
  `length / name / piece length / pieces`，分片大小由文件大小决定（≤256 MiB: 256 KiB；≤2 GiB: 1 MiB；
  ≤8 GiB: 4 MiB；更大: 16 MiB），不含时间戳或注释。任何人对同一文件生成的 info-hash 都相同。
- `url-list`（BEP 19 Web Seed）指向官方 HTTPS 地址，位于 info 字典之外，不影响 info-hash。
  aria2 在 0 个 peer 时直接从官方源下载，有 peer 时同时从 peer 下载。
- 下载过程中和完成后可能按设置上传公开分片。内置种子不含 Tracker。新安装默认关闭 DHT，关闭时可能仅有官方源。DHT 和端口设置在引擎重启后生效。LPD 与 IPv6 DHT 关闭。参见[限速与额度](DOWNLOAD_LIMITS.md)。

## 发布步骤
1. 从官方源下载文件，逐个核对发布方的校验清单，再计算完整压缩文件的 SHA-256。缺少可靠来源或不一致时暂停发布。
2. 生成种子：
   ```bash
   genomedock-server make-torrent \
     --file GCA_000001405.15_GRCh38_no_alt_analysis_set.fna.gz \
     --webseed https://ftp.ncbi.nlm.nih.gov/genomes/all/GCA/000/001/405/GCA_000001405.15_GRCh38/seqs_for_alignment_pipelines.ucsc_ids/GCA_000001405.15_GRCh38_no_alt_analysis_set.fna.gz \
     --out crates/genome-download/resources/torrents/grch38-no-alt.torrent
   ```
   输出 JSON 含 `info_hash`、`magnet`。内置种子不得添加 Tracker 或额外 Web Seed。
3. 在 `crates/genome-download/resources/manifest.json` 对应资源填写：
   ```json
   {
     "checksum": { "algo": "sha256", "value": "<完整压缩文件的 SHA-256>" },
     "bt": { "info_hash": "<输出的 info_hash>", "torrent_file": "grch38-no-alt.torrent", "trackers": [] }
   }
   ```
4. `cargo test -p genome-download`（会检查种子文件已嵌入），提交 PR。种子只有几十 KB，随程序一起分发。

## 安全边界
- 只允许为公开资源目录中的文件做种；私人 CRAM/BAM/VCF/FASTQ 永远不会加入 BT。
- 用户添加的第三方种子会检查文件路径（拒绝 `..`、绝对路径），并下载到独立子目录。
