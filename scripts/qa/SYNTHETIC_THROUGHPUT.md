# 本地合成吞吐基准

用同一份合成 CRAM 比较两条本地服务路径。第一条解压为 BAM 并建立 BAI 索引，第二条提取双端压缩 FASTQ。适合检查转换是否仍然可用，以及同一台机器、相同构建和工具版本下的明显退化。

**不能据此估算真实 30× WGS 的时间、空间或内存。** 只有一条 4,096 bp 的人工参考序列，32,768 对 150 bp 读段集中于两个固定位置，质量值由固定种子生成。真实测序的复杂度、覆盖分布、磁盘压力与缓存行为均未模拟。小文件计时很容易受进程启动和服务轮询影响。

## 运行

从仓库根目录运行。按 [本地检查说明](README.md) 准备 Node.js 22+、已编译的 GenomeDock 服务端、samtools、Chromium 和 Playwright。使用本机已经安装的工具，脚本不会下载依赖。临时卷需至少有 6 GiB 可用空间，保留服务的默认 5 GiB 安全余量。

Windows PowerShell 示例，按本地安装位置设置工具路径。

```powershell
$env:GD_QA_SERVER = (Resolve-Path -LiteralPath '.\target\debug\genomedock-server.exe').Path
$env:GD_QA_SAMTOOLS = (Get-Command samtools.exe).Source
$env:GD_QA_CHROMIUM = 'C:\Program Files\Google\Chrome\Application\chrome.exe'
$env:GD_QA_PLAYWRIGHT = (Resolve-Path -LiteralPath '.\node_modules\playwright').Path
node scripts/qa/synthetic-throughput.mjs
```

Linux Bash 示例，按本地安装位置调整 Chromium 与 Playwright。

```bash
export GD_QA_SERVER="$PWD/target/debug/genomedock-server"
export GD_QA_SAMTOOLS="$(command -v samtools)"
export GD_QA_CHROMIUM="$(command -v chromium)"
export GD_QA_PLAYWRIGHT="$PWD/node_modules/playwright"
node scripts/qa/synthetic-throughput.mjs
```

不接受命令行参数、样本路径或现有服务地址。复用 `local-session.mjs` 的独立临时库、随机口令和回环端口，禁用统计并在任务前开启离线模式。使用 Playwright 的本地 API 请求上下文，无需登录日常使用的账号。进程退出时由公共脚本清理临时服务、浏览器和测试目录。成功后仅向标准输出打印 JSON。失败时返回非零退出码，只提示失败阶段。

## 如何读结果

| 字段 | 解释 |
| --- | --- |
| `elapsed_ms` | 从提交任务前到第一次查到完成状态的单调时钟耗时。含任务排队、服务处理和轮询延迟，不含造数、导入参考、登记或脚本额外复核。每次查询后等待约 50 ms。 |
| `input_mib_per_second` | 合成 CRAM 逻辑字节数除以 1,048,576，再除以未取整的经过秒数。包含上述额外开销。 |
| `estimated_output_bytes` | 任务创建时服务实际返回的空间估算，未加磁盘预留。 |
| `final_bytes` | 独立输出目录中所有成品的逻辑字节之和，含 BAM 索引或四个 FASTQ 压缩文件。 |
| `observed_peak_bytes` | 每约 25 ms 累加输出目录里的普通文件大小，包含可见的暂存文件和排序临时文件，再与最终体积取最大值。临时目录使用服务默认值。 |
| `sample_count`、`missed_samples` | 成功的定时采样数和因文件被移动或清理而跳过的次数，不计最后一次成品检查。 |
| `estimate_minus_final_bytes`、`estimate_minus_observed_peak_bytes` | 服务估算减去实际成品或观察峰值。负数表示该次估算低于观测值。 |
| `memory_peak_bytes` | 固定为 `null`。不获取含进程标识的监视接口，不采集主机级内存。 |

目录扫描并非原子快照，可能漏掉短时峰值。逻辑字节未计入输入、参考库、数据库、文件系统分配单元或目录之外的缓存。不同工具版本、临时参考 URI 及压缩元数据可能引起少量字节差异。采样上限检查为 256 MiB，属于异常检测，不会替代操作系统磁盘配额。每个任务使用 1 个工具线程参数，两个任务依次执行，FASTQ 流水线仍可同时运行多个子进程。

BAM 通过 samtools quickcheck 和带索引的区域计数复核。FASTQ 检查四个压缩流、双端记录编号全集和长度，并确认没有意外的未配对记录。每个任务后重新计算合成 SAM、参考和 CRAM 的 SHA-256，要求全部不变。报告中不写路径、任务编号、进程标识、日志或摘要。

## 一次 Windows 合成实测

使用调试服务端 0.1.5 与 samtools 1.24，输入 4,920,643 B，共 65,536 条读段。两项复核和输入不变检查均通过。下表只记录一次运行，不能作为性能门槛。Linux 命令尚未实测。

| 任务 | 耗时 | 输入吞吐 | 程序估算 | 成品 | 观察峰值 | 成功 / 跳过采样 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| CRAM → BAM + BAI | 563 ms | 8.337 MiB/s | 14,761,929 B | 6,339,661 B | 6,339,661 B | 22 / 0 |
| CRAM → FASTQ.gz | 527 ms | 8.901 MiB/s | 24,603,215 B | 6,778,384 B | 7,091,316 B | 18 / 2 |
