# 身高多基因研究评分 · 第 1 版

两套模型分别使用各自研究的等位基因和权重。结果是未标准化的加权和，没有厘米或百分位含义，不可比较两个模型的数值。研究人群中的统计关联不能确定某个人的身高、儿童未来生长或健康状况。即使全部位点都通过，年龄、营养、环境、遗传背景和测量方式等差异仍影响适用性。

## 如何使用

1. 在本机或 NAS 登记已建索引的单样本 BGZF VCF，绑定已验证的参考基因组，为有权使用的样本建立个人档案。
2. 按档案参考版本选择下表中的模型，阅读使用条件，主动下载对应的官方权重。已缓存且校验一致时可离线重用。没有匹配的模型时，不自动换参考或改坐标。
3. 另行确认本次研究授权。查看有效位点数、绝对权重覆盖和未通过原因。只记录变异的 VCF 通常缺少大量参考纯合记录，预期会显示无法完整评分。不要将未记录位点补成参考纯合。
4. 本功能与[四位点研究评分](POLYGENIC.md)互相独立。普通特征浏览和原有批量报告均不会触发此功能。

| PGS Catalog | 原始参考 | 原始行数 | 零权重 | 需要合格的位点 | 研究证据 |
| --- | --- | ---: | ---: | ---: | --- |
| [PGS002803](https://www.pgscatalog.org/score/PGS002803/) · GIANT SBayesC | hg19，按 GRCh37 主染色体核对 | 990,792 | 34,986 | 955,806 | [Yengo 等，Nature，2022](https://doi.org/10.1038/s41586-022-05275-y)。23 个东亚队列共 472,730 人的关联数据。PSS009972 记录东亚评估样本 2,246 人，R² 为 0.157，列出的协变量为年龄、性别和 10 个遗传主成分。 |
| [PGS002748](https://www.pgscatalog.org/score/PGS002748/) · PRS_251 | GRCh38 | 251 | 0 | 251 | [Chiou 等，BMC Medicine，2022](https://doi.org/10.1186/s12916-022-02450-w)。台湾生物样本库汉族人群 67,452 人用于关联分析。测试集选择模型时 R² 为 0.0712。PSS009934 记录 28,909 人，按性别标准化的斜率为男性 0.257、女性 0.274。论文另一个独立队列仅有 237 个位点。 |

R² 衡量研究群体中的变异解释比例。上述评估没有验证本软件、个人身高误差或其他人群的表现，测试集选模和独立复核需区分。这里使用显式硬分型，未复现研究中的填补、标准化及协变量拟合。

## 来源、下载和许可

- 采用 PGS Catalog 原始格式 2.0，保持文件的行序和精度，不随源码、测试样本、安装包或报告分发原版权重。[PGS Catalog 引用说明](https://www.pgscatalog.org/about/)请参见 Lambert 等发表于 Nature Genetics 的 [2021 年论文](https://doi.org/10.1038/s41588-021-00783-5)与 [2024 年论文](https://doi.org/10.1038/s41588-024-01937-x)。研究使用还应引用对应原作者。
- 两个条目的 Terms and Licenses 均要求适当引用并遵循作者限制。[EMBL-EBI 使用条款](https://www.ebi.ac.uk/about/terms-of-use/)保留第三方权利。仓库的 AGPL 许可仅涉及代码，不能据此推定外部数据可自由再分发。
- PGS002748 表缺少另一等位基因。以 [Chiou 等原文](https://pmc.ncbi.nlm.nih.gov/articles/PMC9281111/) 表 1 的 168 行与表 2 的 83 行按 rsID 连接，逐行核对染色体、坐标、风险等位基因和训练集 β。仅将每对中的另一个碱基按文件顺序整理为 `PARTNERS`。论文采用 [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)，文中数据适用 [CC0](https://creativecommons.org/publicdomain/zero/1.0/) 声明，除非另有标注。此处未内置效应系数。PGS002803 则直接使用表中的两列等位基因。
- [PGS002803.txt.gz](https://ftp.ebi.ac.uk/pub/databases/spot/pgs/scores/PGS002803/ScoringFiles/PGS002803.txt.gz) 为 23,972,101 字节，SHA-256 为 `7f058628b955c385d37bad89eb3531233e6d257cdfe282970d01a69676b56cb7`。
- [PGS002748.txt.gz](https://ftp.ebi.ac.uk/pub/databases/spot/pgs/scores/PGS002748/ScoringFiles/PGS002748.txt.gz) 为 3,696 字节，SHA-256 为 `25dae89b414a1854aa726def5eb05c9e99ecf9a6b3524ae1a1239a19d189aa91`。

下载仅访问指定的模型文件。提供方可看到通常的网络请求信息，如 IP 和模型编号。评分请求不下载模型，不传出基因型或档案。校验固定文件 SHA-256 后从同一份字节解析位点，遇到摘要、版本、数量或顺序异常即停止。

## 计算与拒绝条件

- 只处理对应参考主染色体，以长度和序列 MD5 识别。逐批使用 SAMtools faidx 核对正链参考碱基，BCFtools 读取目标位点的所有重叠记录。临时目标文件仅保存公开位置，读取后自动清理。不会写回样本、保存分型或将评分写入档案。
- 要求单条明确的双等位 SNP 记录。REF 必须匹配本地 FASTA，ALT 必须是模型中另一等位基因。双方提供 rsID 时不得冲突。没有 rsID 的记录仍须满足位置和双等位基因条件。拒绝猜测链方向、等位基因、重复记录及跨位点的重叠歧义。
- 样本必须有二倍体 GT、DP ≥ 10、GQ ≥ 30，若有 FT 则须 PASS。位点 FILTER 须 PASS，QUAL 有限且 ≥ 30。拒绝 gVCF、部分分型、缺失必要质量字段及更换参考版本的直接套用。
- 按 β × 效应等位基因拷贝数累加。效应等位基因为 REF 时使用 2 减 ALT 拷贝数。零权重行对任何分型都没有贡献，单独列出并从必需位点中扣除。绝对权重覆盖率为通过位点的 |β| 之和除以全部 |β| 之和，不能用作准确率。
- **全部非零位点合格才给出完整分数。** 任一未知项的增量只能约束在 `min(0, 2β)` 与 `max(0, 2β)` 之间，逐项累加得到纯数学上下界。没有假定缺失值的概率分布或位点独立性，也无法保证边界组合在生物学上可实现。此范围没有统计置信度或身高含义。

## 本地接口与复核

通过受保护的 `POST /api/v1/height-models` 查询状态或主动下载。请求体分别为 `{"action":"status","model":"PGS002803"}` 和 `{"action":"download","model":"PGS002803","accept_terms":true}`。评分须另行调用 `POST /api/v1/profiles`。

```json
{"action":"height_pgs","id":"<已授权档案 ID>","model":"PGS002803","consent":true,"research_only":true}
```

返回模型编号、参考版本、SHA-256、原始行数 `variants`、零权重数 `zero`、必需位点数 `total`、合格数 `called`、绝对权重覆盖比例 `weight_coverage`、上下界 `min_score` 与 `max_score`。不完整时 `score` 为 `null`。分类计数包括无记录 `missing`、分型不完整 `genotype`、质量不合格 `quality`、重复或重叠 `duplicate`、参考或等位基因不匹配 `mismatch`、染色体缺失或无法精确匹配 `contig`。返回前复查档案的文件指纹与授权状态。

开发时另行以 [Broad assembly19](https://storage.googleapis.com/gcp-public-data--broad-references/hg19/v0/Homo_sapiens_assembly19.fasta) 逐一复核 PGS002803 的 955,806 个非零位点，以 [Ensembl GRCh38 正链参考序列](https://rest.ensembl.org/documentation/info/sequence_region_post) 复核 PGS002748 的 251 个公开坐标。两组均确认参考碱基属于各自的等位基因对。仅用于公开模型核验，评分时只读取本地已验证参考。

开发验证使用合成样本。在安装了 SAMtools 与 BCFtools 的环境执行 `cargo test -p genome-service --lib genome::traits::height_pgs`。若要附加复核真实权重，在运行前将 `GD_TEST_PGS` 指向单独存放这两份官方原名文件的目录。默认测试不联网。两表的全杂合合成输入理论和分别为 PGS002803 的约 −0.5534470050315 和 PGS002748 的 14.296，仅作为实现回归基线。

## 本地成年身高校准

仅适用于完整原始加权和。PGS002803 的东亚评估提供含协变量的 R²，PGS002748 的[原研究图 4](https://doi.org/10.1186/s12916-022-02450-w)按性别标准化了评分与身高。这些统计量不足以把本软件原始和直接换算为厘米。软件未内置推测的常数，不从姓名、语言或基因型猜测人群、年龄和性别。

在完整评分下展开「成年身高估计」，下载不含个人信息的空白 JSON。使用者需核实研究来源和使用权限。仅在当前页面读入 ≤ 16 KiB 的匿名汇总，禁止添加逐人数据。模板保留 format、model、assembly、sha256、edition、score 和 population，后者限定 EAS。填写 source、cohort、release，sex 取 male 或 female，min_age 和 max_age 取 18–120 的整数。仅在确为独立验证、实测站立身高时将 independent 和 measured 设为 true。

fit、test 两组分别填写同一人群及年龄性别层的 n、mean_score、sd_score、min_score、max_score、mean_cm、sd_cm、r。标准差使用 n−1 分母，r 是评分和身高的 Pearson 相关系数。要求分型规则与本版一致，拟合与验证组事先分开且无重复、无近亲。汇总不能证明这些条件，使用者须另外确认。每组至少 100 人、正相关、身高均值 100–230 cm、标准差 1–30 cm 等条件仅用于拦截不适用或明显异常的输入，不代表足够的统计效力。

按拟合组的样本矩做一元线性回归，斜率 b = r × sd_cm / sd_score。对分数 x 的条件均值为 mean_cm + b × (x − mean_score)。设 D 为代入验证组评分均值后的预测与验证组身高均值之差。使用验证组的 n、标准差和相关系数计算均方误差 `D² + (n−1)/n × (sd_cm² + b² sd_score² − 2 b r sd_cm sd_score)`。其平方根 RMSE 必须优于仅用拟合组身高均值以及仅用验证组身高均值的误差，且绝对平均偏差不超过 RMSE 的一半。该筛选为项目保护条件，无法保证个体准确性。

仅在两组评分范围交集内、年龄和性别分组匹配、估计在实现保护范围内时允许单独确认。输出组内拟合均值与独立验证误差。年龄只用于匹配，不做生长建模。RMSE 不能当作个体预测区间。影响个人身高的环境、营养、队列和测量因素仍存在。禁止用于儿童生长预测或医疗决策。未完成真实人群外部验证。
