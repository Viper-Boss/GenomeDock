# GD21 v1 研究频率库

[内置 JSON](../crates/genome-service/src/genome/frequencies/panels.json)只含汇总等位基因计数及来源。数据来自 [1000 Genomes Project Phase 3](https://www.internationalgenome.org/data-portal/data-collection/phase3)，请引用 [The 1000 Genomes Project Consortium, Nature (2015)](https://doi.org/10.1038/nature15393)，参阅 [IGSR 使用说明](https://www.internationalgenome.org/IGSR_disclaimer/)及[人群说明](https://www.internationalgenome.org/category/population/)。26 个队列各 21 个常染色体 SNP，共 546 个频率观测。GRCh38 仅改用对应坐标，与 GRCh37 共用频率。

本组合用于演示软件，未验证鉴别力或具体人群适用性。候选编号参考[公开 SNP 研究](https://pmc.ncbi.nlm.nih.gov/articles/PMC3375134/)。没有采用完整鉴定面板或实验室阈值。不能据此确认、排除亲子关系或推断个体所属人群。

## 快照复核

1. 以候选 rsID 查询 Ensembl REST 的 [GRCh37 示例](https://grch37.rest.ensembl.org/variation/human/rs1490413?pops=1;content-type=application/json)和 [GRCh38 示例](https://rest.ensembl.org/variation/human/rs1490413?pops=1;content-type=application/json)。仅取唯一正链主染色体单碱基映射以及 `1000GENOMES:phase_3` 下的 allele_count。此为开发期公开数据复核步骤，客户端无需联网。
2. 要求两版本染色体及 REF 一致，Phase 3 总体实际观察到两种等位基因，且 ALT 出现在两份映射中。其他资料可能列出更多 ALT。每个人群的两种计数均至少为 5，两版本各人群计数一致。分人群逐等位基因求和应与 ALL 相符，每位点合计 5008 个等位基因。
3. 每条常染色体最多选一个通过项，优先 GRCh38 的 allele_string 较短者，同长按 rsID 字符串升序取首项。最终覆盖 21 条常染色体，未含 17 号。按染色体数字升序，以 ALT 的计数为 AC，REF 与 ALT 计数之和为 AN。
4. 查询结果可能随来源更新。更新时重新核对坐标、碱基、计数和授权，另设版本。保留旧快照以便复现。

候选编号共 49 个。

```text
rs1005533 rs1015250 rs1024116 rs1028528 rs1029047 rs1031825 rs10495407
rs1335873 rs1355366 rs1357617 rs1360288 rs1382387 rs1413212 rs1454361
rs1463729 rs1490413 rs1493232 rs1528460 rs1886510 rs1979255 rs2040411
rs2046361 rs2056277 rs2076848 rs2107612 rs2111980 rs251934 rs2831700
rs354439 rs717302 rs719366 rs722098 rs727811 rs729172 rs733164
rs735155 rs737681 rs740910 rs763869 rs8037429 rs873196 rs876724
rs891700 rs901398 rs907100 rs914165 rs917118 rs938283 rs964681
```

## 自定义表

`Input` 的字段按序为 `assembly, population, release, source, markers`。版本取 GRCh37、GRCh38 或仅供合成练习的 sandbox。人群、发行版本和来源为非空文本，每项最多 160 字节。每个 marker 按序含 `rsid, chromosome, pos, reference, alt, ac, an`。rsID 不重复，染色体取整数 1–22，坐标从 1 开始，REF 和 ALT 为不同的单碱基 A/C/G/T。要求 0 < AC < AN 且 AN 为偶数。单个位点可查看，计算至少需两个。每个服务实例最多 128 份自定义表。

`Panel` 另含 builtin、id、sha256。后两项均为服务按染色体排序后对 Input 的紧凑 UTF-8 JSON 计算的 SHA-256 十六进制值，不含 BOM 或换行。导入模板及手算示例见[用户指南](USER_GUIDE.md#亲权指数与频率库)。请自行核实使用许可、研究目的和数据质量。
