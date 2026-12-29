# 下载限速与 BT 上传额度 / Download and BT upload limits

## 在下载管理中设置

1. 在「下载管理 → 下载设置」指定全局下载和 BT 上传速度。速度的 `0` 表示不限速。**每日上传额度的 0 B 则禁止 BT 传输**，普通 HTTPS / FTP 下载可继续。只希望从发布方下载时，保留默认的“优先 BT”关闭状态并选择 HTTPS。
2. 仅当参考资源有通过校验的种子、设置允许、这次请求明确许可、未指定强制 HTTP 且当日预算可用时，参考下载才走 BT。其余情况走官方 HTTPS。用户直接添加的磁力链接和 .torrent 仍单独受每日额度约束。普通 HTTP 响应包含种子或 Metalink 时不会自动加入分发。若旧版将普通链接关联到 BT 子任务，恢复时将保持暂停。请保留原文件，移除旧记录后重新选择下载方式。
3. 查看「今日上传统计」中的采样用量、剩余、引擎限速、服务端本地时区和下次重置。有限额度下，上传速度上限取用户设置与可用字节除以 8 秒的较小值，用户未设置速度时只按预算计算。保留最后 16 KiB，余量不足则暂停整个 BT 任务。这段保护余量不会算作已用。上传速度与每日额度均明确不限时才允许 aria2 不限速。
4. 提高额度后可手动继续。只有开启次日自动恢复才会在服务端本地日期向前变化时尝试恢复因额度暂停的任务。手动暂停的任务、已移除任务、未知会话条目不自动继续。重新上线前先核对设置、目录和原件。
5. DHT 节点发现和“优先 BT”在新安装中均默认关闭。升级时保留已保存的开关，若当前引擎允许 DHT，下载页会提醒。DHT 和端口在下次启动下载引擎时生效。关闭前先保存设置，需要立即停止联网时启用完全离线。LPD 局域网广播与 IPv6 DHT 始终关闭。

在 [aria2 1.37.0 的 BT 初始化流程](https://github.com/aria2/aria2/blob/release-1.37.0/src/RequestGroup.cc#L333-L355)中，启用 DHT 的 BT 任务可以初始化节点发现，普通 HTTPS 下载不会自行初始化它。[DHT 开关仅在启动时配置](https://github.com/aria2/aria2/blob/release-1.37.0/src/OptionHandlerFactory.cc#L1766-L1780)。若先前同一引擎内已有 BT 任务，DHT 仍可能运行。没有 tracker 和已知节点的磁力链接在 DHT 关闭时可能无法取得元数据，建议优先使用 HTTPS。

### 边界

- 引擎按 GID 读取 `uploadLength`，约每 2 秒采样，SQLite 在同一事务保存任务计数和当天增量。回退的累计计数作为新一轮处理。启动先读取当天用量，恢复会话时所有条目先暂停，再按登记与额度放行。无法确认速率或无法控制活跃 BT 任务时，停止本服务管理的 aria2 子进程，其他下载也会中断。修复配置后重新启动下载服务。
- 正常退出会尝试最后一次采样。强制中止、断电、引擎响应延迟、在途数据及跨日采样都可能造成差异。上传统计只反映受管 BT 任务的采样数据，协议开销、其他进程及迅雷等外部应用不在范围内。系统级速率整形也不能保证每日计费上限。按流量计费且不能接受误差时将每日额度设为 0 B，改用 HTTPS，并在网关另设可验证的流量配额。
- `GET /api/v1/downloads/upload-quota/today` 返回 `reached`（实测达到额度）、`bt_blocked`（含余量保护）和 `effective_upload_bps`（按设置和余量计算的全局上限，B/s）。判断能否传输时优先看 `bt_blocked`，并检查引擎在线。保留状态下的 1 B/s 是防止 aria2 把 0 解释为不限速的兜底值。详见 [aria2 1.37.0 手册](https://aria2.github.io/manual/en/html/aria2c.html)。

## 管理员可选的操作系统限速

以下示例仅供管理员在**已隔离的测试环境**核验。应用不会运行命令、提权或修改宿主机网络。使用前保留原配置，确认管理通道不经过待限速的接口，先用本地合成流量验证启用、限速效果和撤销。没有相应权限、网络隔离或回退条件时只使用应用内设置。

### Windows / NetQos

限定本次开机和专用 aria2c 可执行文件的完整路径。示例上限为 8,000,000 bit/s，约合 1,000,000 B/s。先在任务管理器中确认进程映像位置。仅在系统提供 NetQos 模块、支持应用路径匹配且不与现有组策略冲突时使用。匹配同一路径的其他实例也会受到影响。不同系统的 QoS 策略可能按连接执行，不能据此推断多连接汇总上限。

从仓库根目录使用 [Windows 限速脚本及说明](../scripts/windows/README.md)。将示例路径改为实际路径。默认预览不读取或更改系统策略。

```powershell
$params = @{
    AriaPath = 'C:\Example\GenomeDock\resources\engines\aria2c.exe'
    BitsPerSecond = 8000000
}
./scripts/windows/Set-GenomeDockAria2Limit.ps1 @params
```

确认路径和预览后才在管理员 PowerShell 中应用。保留同一窗口与返回的回执。

```powershell
$receipt = ./scripts/windows/Set-GenomeDockAria2Limit.ps1 @params -Apply -Confirm
if ($receipt.Name) {
    Get-NetQosPolicy -PolicyStore ActiveStore -Name $receipt.Name |
        Format-List Name,Owner,InstanceID,AppPathNameMatchCondition,ThrottleRateAction
}
```

先预览再撤销。回执丢失时交由管理员核查，或等待重启后临时策略失效。切勿按通配名称批量删除策略。

```powershell
./scripts/windows/Remove-GenomeDockAria2Limit.ps1 -Receipt $receipt
./scripts/windows/Remove-GenomeDockAria2Limit.ps1 -Receipt $receipt -Apply -Confirm
```

参考 Microsoft Learn 的 [New-NetQosPolicy](https://learn.microsoft.com/en-us/powershell/module/netqos/new-netqospolicy) 和 [Remove-NetQosPolicy](https://learn.microsoft.com/en-us/powershell/module/netqos/remove-netqospolicy)。

### Linux / fnOS / Docker

示例仅适用于管理员**预先建立的独立网络命名空间** `gd-transfer`，且 GenomeDock 已在其中运行，专用出口为 `eth0`。默认 Docker 配置通常没有这个名称。不要改成宿主默认网卡，不要使用 host 网络，不给应用容器增加 NET_ADMIN 或特权模式。没有独立出口、缺少 iproute2 或内核 TBF 支持时停止。该命名空间内所有出口流量（包括 HTTP 响应、确认包及 Web 服务）都会受限。

先核验该空间、接口、路由和已有队列。存在自定义根队列时保留原状。确认后由管理员单独执行添加操作，用 `add` 防止覆盖现有策略。示例为 8 Mbit/s 且允许短时突发。

```sh
ip netns exec gd-transfer ip route show
ip netns exec gd-transfer tc qdisc show dev eth0
```

```sh
ip netns exec gd-transfer tc qdisc add dev eth0 root handle 7d01: tbf rate 8mbit burst 64kbit latency 100ms
ip netns exec gd-transfer tc -s qdisc show dev eth0
```

仅在上一步确实成功，且复查输出仍为本次建立的 `tbf 7d01:` 时才撤销。若标识或配置已变，交由系统管理员核实。

```sh
ip netns exec gd-transfer tc qdisc del dev eth0 root handle 7d01:
```

参考 [Linux tc-tbf 手册](https://man7.org/linux/man-pages/man8/tc-tbf.8.html)。外部网关、宿主、虚拟交换机和容器之间的多层限制可能叠加，需以实测为准。

## 验证范围 / Verification

下载引擎测试用真实 aria2 和回环 HTTP 验证启动暂停、选项读回及本地下载。服务测试用临时数据库、回环任务和无 tracker、DHT 或 Web Seed 的合成种子核对边界、次日恢复与手动暂停。使用 `GENOMEDOCK_ARIA2C` 指定本机可执行文件，然后执行以下命令。缺少该程序时，测试会报告无法执行真实引擎部分。

```sh
cargo test -p genome-download -- --nocapture
cargo test -p genome-storage --lib downloads::
cargo test -p genome-service --lib -- downloads:: settings::tests::defaults_are_safe --nocapture
```

No administrator policies were applied during QA. Windows QoS, Linux traffic shaping, real peer throughput and ISP billing remain unverified. A daily limit of zero blocks BT transfers. A rate of zero means unlimited speed. Near the daily cap, GenomeDock reduces the aggregate aria2 upload rate and pauses BT with 16 KiB reserved. HTTP downloads remain available. Automatic next-day resume applies only to quota-paused transfers. Do not rely on the sampled counter as a guaranteed network billing cap.
