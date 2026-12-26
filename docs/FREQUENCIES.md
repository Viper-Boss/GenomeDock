# GD21、GD22 和 GD110 人群频率库

在「亲子比对」中按参考版本、内置版本、样本范围筛选，再手动选择人群。选定前先确认研究对象、参考和频率来源的适用性，不依赖姓名、国籍或地址判断。自定义导入沿用每条常染色体最多一个位点的限制。

| 版本 | 预选标记 | 质控全部通过后 |
| --- | --- | --- |
| GD21 v1 | 保留原来的 21 个 SNP 和原有 52 份内容指纹 | 逐位点 PI，简化模型 CPI |
| GD22 v1 | GD21 加上 17 号染色体 rs2291395，每条常染色体各一处 | 逐位点 PI，简化模型 CPI |
| GD110 v1 | 22 条常染色体上共 110 个 SNP | 110 项逐位点 PI，单列 GD22 固定子集 CPI，另外 88 项不计入累计值 |

三个组合互相重叠，不能叠加证据。仅按染色体分开也不能证明人群独立、频率适用或法医效能。每个参与者都需在预选位置有明确分型，任一缺失或冲突均不出指数，不用已通过位点拼接不完整的报告。

[扩展计数](../crates/genome-service/src/genome/frequencies/phase3.json)沿用 1000 Genomes Phase 3 的样本。按 codes 顺序读取每个位点的 ac 和全表的 an，频率为 ac/an。26 个具体队列有 2860 个位点频率，另提供 5 个合并组。汇总和具体队列、两个坐标版本不可重复计入样本量。三套组合 × 两版坐标 × 31 个队列或汇总组，共 186 个可选项。汇总可能掩盖群体间差异。

| 汇总组 | 具体队列 |
| --- | --- |
| AFR | ACB ASW ESN GWD LWK MSL YRI |
| AMR | CLM MXL PEL PUR |
| EAS | CDX CHB CHS JPT KHV |
| EUR | CEU FIN GBR IBS TSI |
| SAS | BEB GIH ITU PJL STU |

扩展候选来自下列原始名单及[公开编号列表，表 1](https://patentimages.storage.googleapis.com/66/27/0f/09391864ecfd19/US20170253922A1.pdf#page=25)。合并去重共 116 个。按下文第 1、2 步筛选，未纳入 rs2255301、rs10495407、rs2269355、rs740910、rs938283 和 rs740598。对保留的 110 个位点分别核对两种参考碱基和两版合并组计数。每个合并组的 AC、AN 必须等于其成员队列之和。GD22 的新增位点沿用第 3 步的优先顺序。没有获取个人分型或复制商业检验流程。

## 原始 GD21 v1 快照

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

## 连锁与固定子集

参考 [ISFG 关于乘法规则的建议，第 3 页](https://www.isfg.org/files/7e61d5197d8894216dfc00b97350196021a56484.fsigen_2007_isfg_pat_recomm.pdf#page=3)。同一染色体上多个标记可能共同传递，简单累乘会误计证据。这里采取保守选点，不对连锁不平衡、重组率或单倍型建模。**没有全套 GD110 CPI**。

服务在查看样本结果前选定同参考、同人群的内置 GD22，核对标记身份、染色体、坐标、碱基和 AC/AN。只有全部 110 项通过原有检查，才考虑这 22 项。若子集内任意两份样本分型完全相同，保留适用的逐位点统计并省略子集 CPI。不得替换位点或重复累加独立运行的 GD22。网页复核两个版本指纹、子集成员和未取整 PI 的对数和。报告保留两份指纹、计入与排除数量。

## 双位点连锁研究

根据 [Kling 等的似然模型研究](https://pubmed.ncbi.nlm.nih.gov/25425094/)区分人群中的连锁不平衡（LD）和家庭传递过程中的连锁。这里仅实现两个双等位常染色体标记、双人或三人、相同重组率的简化模型，不含突变、近亲替代、分型误差、人群分层或性别特异图谱。不得用于身份认定。

**输入**　在打开结果前固定 GD110 的一个具体队列、版本和位点对，不用五个合并人群。下载的模板含占位值，不能直接计算。仅导入已获许可的汇总 JSON，网页上限 16 KiB。

| 字段 | 核对方法 |
| --- | --- |
| `panel_sha256`, `population` | 与所选内置面板一致，不接受自定义面板 |
| `rsids` | 同一条染色体上的两个标记，按所选参考的物理位置升序 |
| `counts` | 四个正整数，顺序为 00、01、10、11，0 表示 REF，1 表示 ALT。总数等于两者 AN，10 与 11 之和等于第一标记 AC，01 与 11 之和等于第二标记 AC |
| `recombination` | 这两个位置之间的重组分数 θ，0 至 0.5。不能直接填百分数、物理距离、cM 或 cM/Mb |
| `source`, `release`, `map_source` | 同队列单倍型汇总出处、版本与图谱出处。每项 1–160 UTF-8 字节。来源、许可和图谱适用性需自行核实 |

两处单独的 AC、AN 无法确定四种单倍型计数。应用不据此补造频率，不以物理距离推算重组分数。某一类为零时整个联合模型不运行。摘要指纹基于服务端重新序列化的输入，不能证明来源真实。

**计算**　设两个 ALT 的频率为 p、q，11 的频率为 f。按 [LD 定义](https://pmc.ncbi.nlm.nih.gov/articles/PMC3326652/)计算 D = f − pq、r² = D² / [p(1−p)q(1−q)]。带符号的 D′ 在 D ≥ 0 时以 min(p(1−q),(1−p)q) 为分母，D < 0 时以 min(pq,(1−p)(1−q)) 为分母。

在随机婚配假设下，按单倍型频率的乘积为 16 个有序组合赋权。给定亲本分型时只保留兼容组合并归一化，未分相时对可能相位求和。两条非重组配子各取权重 (1−θ)/2，两条重组配子各取 θ/2。H1 使用 B，H2 使用随机无亲缘者，另一方为已知的 C 或同群随机个体。两种假设均按同样的传递模型计算子代双位点分型概率。分子除以分母得到联合 PI。

GD110 全部通过且 GD22 子集可用才显示。结果仅用于观察一对位点，不提供覆盖 110 个标记的连锁校正 CPI。联合 PI 不得与任何其他 PI、CPI 相乘。
