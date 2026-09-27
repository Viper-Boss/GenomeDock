# 用 BT 分发参考基因组（维护者指南）

目标：参考基因组（每个 1–3 GB）不需要都从 NCBI/EBI 或 GitHub 下载——**用的人越多越快**，
同时没有任何人做种时仍然能从官方源下载。

## 原理：确定性 Web Seed 种子
- `genomedock-server make-torrent` 为**官方文件**生成单文件种子：info 字典只包含
  `length / name / piece length / pieces`，分片大小由文件大小决定（≤256 MiB: 256 KiB；≤2 GiB: 1 MiB；
  ≤8 GiB: 4 MiB；更大: 16 MiB），不含时间戳或注释。任何人对同一文件生成的 info-hash 都相同。
- `url-list`（BEP 19 Web Seed）指向官方 HTTPS 地址，位于 info 字典之外，不影响 info-hash。
  aria2 在 0 个 peer 时直接从官方源下载，有 peer 时同时从 peer 下载。
- 下载完成后 GenomeDock 按用户设置做种（受每日上传配额限制），加入 DHT/LPD/PEX 发现更多节点。

## 发布步骤
1. 从官方源下载文件，并与发布方的 `md5checksums.txt`/`md5sum.txt` 核对（若有）。
2. 生成种子：
   ```bash
   genomedock-server make-torrent \
     --file GCA_000001405.15_GRCh38_no_alt_analysis_set.fna.gz \
     --webseed https://ftp.ncbi.nlm.nih.gov/genomes/all/GCA/000/001/405/GCA_000001405.15_GRCh38/seqs_for_alignment_pipelines.ucsc_ids/GCA_000001405.15_GRCh38_no_alt_analysis_set.fna.gz \
     --out crates/genome-download/resources/torrents/grch38-no-alt.torrent
   ```
   输出 JSON 含 `info_hash`、`magnet`。可选 `--tracker udp://…`（不影响 info-hash）。
3. 在 `crates/genome-download/resources/manifest.json` 对应资源填写：
   ```json
   "bt": { "info_hash": "<输出的 info_hash>", "torrent_file": "grch38-no-alt.torrent", "trackers": [] }
   ```
4. `cargo test -p genome-download`（会检查种子文件已嵌入），提交 PR。种子只有几十 KB，随程序一起分发。

## 安全边界
- 只允许为公开资源目录中的文件做种；私人 CRAM/BAM/VCF/FASTQ 永远不会加入 BT。
- 用户添加的第三方种子会检查文件路径（拒绝 `..`、绝对路径），并下载到独立子目录。
