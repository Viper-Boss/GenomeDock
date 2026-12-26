# 安全与隐私 / Security & privacy

## 数据流

- GTF 导入限授权文件，压缩输入按流读取。限制单行、展开总量和 SQLite 页数，检查摘要（如提供）和区间后从临时文件无覆盖发布。取消在读行和索引语句间检查。大规模排序期间可能延迟响应。只导入来源可信的注释，保护应用私有目录。
- 基因及 ClinVar 查询使用绑定参数、受限区间或前缀、结果数量限制与禁止缓存响应。PDF 和 HTML 仅用固定文案、数值及格式受限的版本与时间，HTML 禁用脚本、外部资源和表单。

- 个人基因数据（CRAM/BAM/VCF/FASTQ）**只登记路径**，由本机/NAS 上的 samtools 读取；GenomeDock 不复制、
  不修改、不删除源文件。“从列表移除”只删除数据库记录。
- IGV.js 仅通过鉴权 POST 接收区间数据。服务端限制并发、区间、输出和时长，使用已登记的文件标识及授权路径。前端使用独立沙箱，禁止外部连接和表单，关闭默认参考列表、在线搜索和菜单。升级后复测坐标范围与断网行为。
- 主数据库保存文件头摘要、路径及任务记录。可选转换分段包含原始读段，保存于应用数据目录 local-analysis，与本地 ClinVar 索引一起排除在文件浏览授权范围外。请保护本地存储及备份。
- [GHSA-wrw7-89jp-8q8g](https://github.com/advisories/GHSA-wrw7-89jp-8q8g) 仍影响 Linux 桌面编译依赖 glib 0.18.5。Windows 桌面及 Linux 服务端的目标依赖树未引入它，应用未发现 VariantStrIter 调用。保留告警并跟踪 Tauri / GTK 升级。
- 日志与错误详情对路径脱敏（只保留上级目录名 + 文件名），样本名（`@RG SM`）与命令行（`@PG CL`）
  不写入日志。
- 网络行为：下载公开参考数据（用户触发）、官方资源大小查询（用户点击“实时获取大小”）、
  NKN 匿名使用统计（首次启动可选择是否启用，发送内容见隐私政策）。除此之外默认不联网上传任何东西。
  完整列表见 [PRIVACY.md](PRIVACY.md)。

## 进程与文件安全

- 外部工具以参数数组启动，不经 shell；用户输入不会被当作命令文本。
- 每个子进程在独立进程组（Unix），取消时先 SIGTERM，5 秒后 SIGKILL，只作用于本任务启动的进程。
- 输出写 `.<名称>.<任务>.part`，退出码为 0 且 `samtools quickcheck` 通过后才 no-clobber 改名；
  默认从不覆盖已有文件；失败/取消仅删除本任务的 `.part` 文件。
- HTSlib 的 `REF_PATH/REF_CACHE` 指向本地目录，避免 CRAM 解码时静默联网下载参考序列。
- NAS 模式路径白名单：所有路径 canonicalize（解析符号链接）后必须位于授权目录内；目录浏览与批量发现
  有数量/深度上限。输出文件名禁止路径分隔符、保留名与控制字符。
- 种子文件解析时拒绝 `..`、绝对路径与反斜杠（防 zip-slip/tar 穿越）；下载目录每个任务独立子目录。
- 用户输入的 URL 做 SSRF 检查（拒绝回环、私网、链路本地、CGNAT、ULA 等），可通过
  `--allow-private-downloads` 显式放开。

## 认证

- 桌面版：API 仅监听 `127.0.0.1`，随机 256 位 Bearer 令牌只注入到自己的 WebView；CORS 只允许 Tauri 源。
- NAS/Docker：首次访问创建管理员（或在 fnOS 安装向导中设置）；Argon2id 哈希；Session 令牌只存 SHA-256；
  Cookie `HttpOnly; SameSite=Strict`；所有非 GET 请求需要 `X-GenomeDock: 1` 头并校验 Origin；
  登录失败每 IP 10 分钟 5 次限制；修改密码使所有会话失效；可查看/注销会话。
- 暴露到公网时请在前面放 HTTPS 反向代理（Caddy/Nginx/fnOS 反代），不要直接端口映射。

## aria2

RPC 只绑定 127.0.0.1、随机端口、随机密钥（前端不可见），`--stop-with-process` 保证主程序退出时 aria2 退出。
BT 仅下载/做种公开资源目录中的文件；每日上传配额达到后暂停 BT 任务并停止做种。

## NKN 统计

公开内容：本机 NKN 公钥、主题名、订阅时长。私钥保存在应用数据目录 `nkn_identity.json`（Unix 权限 0600），
不含资金。完成首次启动向导前、或用户关闭统计后，不会发送任何交易。

## 报告漏洞

请通过 GitHub Security Advisories（仓库 → Security → Report a vulnerability）私下报告，不要公开提 issue。
