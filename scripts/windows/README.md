# Windows 上的临时 aria2 出站限速

这两个 PowerShell 脚本供管理员在隔离测试机上单独审查和运行。GenomeDock 不会调用它们，也不会自动申请提权。默认预览仅读取指定的本地文件并计算 SHA-256，不查询或更改系统网络策略。适用于 Windows PowerShell 5.1 或更新版本，实际应用要求系统自带 NetQos 模块和可用的本地 CIM 提供程序。系统禁止运行脚本时，请遵守现有管理策略。

**仅针对指定完整路径的 aria2c.exe 出站流量。** 同一路径下的所有实例都可能受影响，包括非 BT 流量。无法保证多个连接合计的速率，也无法限制入站下载、每日用量或运营商计费。常规设置和流量边界见[下载限速说明](../../docs/DOWNLOAD_LIMITS.md)。

## 第一步，普通权限预览

从仓库根目录运行。把示例路径替换为任务管理器显示的、管理员确认可信的专用程序位置。不要选择共享目录、用户可替换的程序或由链接指向的位置。

```powershell
$params = @{
    AriaPath = 'C:\Example\GenomeDock\resources\engines\aria2c.exe'
    BitsPerSecond = 8000000
}
./scripts/windows/Set-GenomeDockAria2Limit.ps1 @params
```

- `BitsPerSecond` 接受正整数，默认 8,000,000 bit/s，约 1,000,000 B/s。实际系统可能拒绝部分数值。不要用 `0` 表示取消。
- 只接受本地固定盘上的完整路径。拒绝相对路径、UNC、通配符、环境变量、重解析点、空文件等。脚本从不运行传入的文件。摘要用于核对文件是否发生变化，不证明文件来自官方。
- 检查 `Preview = True`、`SystemPoliciesChecked = False`、`AriaPath`、`FileSHA256` 和 `BitsPerSecond`。预览中的随机策略名只用于本次预览。正式操作会生成新的随机名称。即使同时传入 `-Apply -WhatIf`，仍只预览。
- 预览和回执包含本机路径及摘要，请留在本机，不要粘贴到公开问题或诊断报告。

## 第二步，仅限管理员明确应用

先检查本机和域策略、确认管理连接不受影响并准备恢复办法。使用可信的管理员 PowerShell 会话，重新定义上面的 `$params`。先复核预览，再逐条执行以下命令。一次只运行一个管理操作。不要在其他进程同时修改策略，也不要在受限期间替换或移动程序。

```powershell
$receipt = ./scripts/windows/Set-GenomeDockAria2Limit.ps1 @params -Apply -Confirm
if ($receipt.Name) {
    Get-NetQosPolicy -PolicyStore ActiveStore -Name $receipt.Name |
        Format-List Name,Owner,InstanceID,AppPathNameMatchCondition,ThrottleRateAction
}
```

默认仅创建一条临时规则，名称为 `GenomeDock-Aria2-Temporary-` 加随机标记。应用前检查管理员身份、文件摘要、本地存储和 ActiveStore。同名策略、已有该前缀规则、明确匹配同一路径或 `aria2c.exe` 的策略都会阻止操作。检查无法穷尽按协议、端口、接口、环境变量或其他条件匹配的策略。脚本不会覆盖、更新已有规则，也不会修改永久存储。

只有创建返回值和 ActiveStore 回读均符合预期，脚本才返回回执。核对名称和实例编号、所有者 `PowerShell / WMI`、完整路径及数值型 `ThrottleRateAction`。该值单位为 bit/s。检查通过只能说明规则已登记，限速效果还需管理员用隔离的合成流量确认。

## 第三步，在同一 PowerShell 会话撤销

保留原窗口及原始 `$receipt` 对象。脚本在当前 PowerShell 运行空间的全局变量中保留该次操作的独立快照，成功移除后清理。关闭窗口会丢失回执和快照，**不会随之移除策略**。ActiveStore 临时规则在系统重启后失效。

```powershell
./scripts/windows/Remove-GenomeDockAria2Limit.ps1 -Receipt $receipt
./scripts/windows/Remove-GenomeDockAria2Limit.ps1 -Receipt $receipt -Apply -Confirm
```

预览不查询操作系统。显式撤销时重新检查本地存储和 ActiveStore 中的策略、原始回执、程序文件、实例编号、所有者、路径、限速和创建时的 CIM 属性。仅将核验后的单个活动对象传给 `Remove-NetQosPolicy -InputObject`，再回读确认移除。没有按名称批量删除的入口。

如果创建或移除后复核失败，变更可能已经发生。遇到回执遗失、规则被更改、路径失效、模块不兼容或结果不明确，请停止并由管理员检查，必要时等待计划内重启。不要删除未知规则。检查和操作之间没有跨进程事务保护，回执也不能防御同一管理员会话中的恶意代码。

## 验证范围与依据

本地验证覆盖 PowerShell 7 普通预览和 `-WhatIf`，另在内存中模拟管理员权限、模块不可用、拒绝确认、路径与限速错误、策略冲突、创建失败、回读不匹配、回执篡改、重复移除及正常撤销。Windows PowerShell 5.1 已做语法解析，受本机脚本执行策略限制未直接运行。未提权、未调用实际策略增删命令，未验证本机或域策略下的生效、速率和重启结果。两个脚本使用 ASCII 源码以兼容 Windows PowerShell 5.1 默认编码，路径参数可使用中文。

Microsoft Learn 说明了 [QoS 出站方向和程序路径限制](https://learn.microsoft.com/en-us/windows-server/networking/technologies/qos/qos-policy-manage)、[临时策略的生存期](https://learn.microsoft.com/en-us/powershell/module/netqos/new-netqospolicy)、[ActiveStore 查询范围](https://learn.microsoft.com/en-us/powershell/module/netqos/get-netqospolicy)以及[按单个对象移除策略](https://learn.microsoft.com/en-us/powershell/module/netqos/remove-netqospolicy)。
