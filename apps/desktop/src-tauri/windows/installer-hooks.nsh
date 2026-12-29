; SPDX-License-Identifier: AGPL-3.0-only
; Copyright (C) 2026 Viper-Boss and GenomeDock contributors
;
; NSIS installer hooks for the GenomeDock Windows setup (tauri.conf.json →
; bundle.windows.nsis.installerHooks). Saved as UTF-8 with BOM so NSIS reads
; the Chinese text correctly.

; Tauri's template does not set CompanyName on the installer itself; set it so
; the installer and GenomeDock.exe carry the same version metadata.
VIAddVersionKey "CompanyName" "Viper-Boss"

; Statistics remain off until explicitly enabled in the app.
; On upgrades, keep the existing setting unless the user asks to turn it off.
; A new usage-stats.off marker is honored once at startup.
; Silent installations never change the existing preference.
; The first-run wizard and Settings are the only opt-in controls.
!macro NSIS_HOOK_POSTINSTALL
  IfSilent gd_stats_done 0
  ${If} $LANGUAGE == 2052
    MessageBox MB_YESNO|MB_ICONQUESTION "匿名使用统计（NKN）$\r$\n$\r$\n新安装默认关闭。你可以在首次启动向导或“设置 → 隐私与统计”中自行开启或关闭。$\r$\n$\r$\n开启后，程序会用本机随机生成的 NKN 身份约每 24 小时签到，按公开订阅地址数估算近 24 小时、30 天和 90 天的使用情况。公钥和固定主题名会公开上链，接收节点能看到公网 IP。统计不会发送基因数据、文件名或路径。$\r$\n$\r$\n隐私政策 https://github.com/Viper-Boss/GenomeDock/blob/main/docs/PRIVACY.md$\r$\n$\r$\n是否保留原有统计设置？选“否”可关闭已开启的统计。新安装无论选择哪项都不会自动开启。" /SD IDYES IDYES gd_stats_done
  ${Else}
    MessageBox MB_YESNO|MB_ICONQUESTION "Anonymous usage statistics (NKN)$\r$\n$\r$\nStatistics are off on new installations. You can opt in during first-run setup or change your choice in Settings → Privacy.$\r$\n$\r$\nWhen enabled, GenomeDock checks in about once every 24 hours using a random local NKN identity. Public subscription addresses estimate usage over 24 hours, 30 days and 90 days. The public key and fixed topic names appear on the public blockchain. Nodes see your public IP. Statistics never send genome data, file names or paths.$\r$\n$\r$\nPrivacy policy https://github.com/Viper-Boss/GenomeDock/blob/main/docs/PRIVACY.md$\r$\n$\r$\nKeep your existing statistics setting? Choose No to turn it off. Neither choice enables statistics on a new installation." /SD IDYES IDYES gd_stats_done
  ${EndIf}
  FileOpen $0 "$INSTDIR\usage-stats.off" w
  FileWrite $0 "declined in the Windows installer$\r$\n"
  FileClose $0
  gd_stats_done:
!macroend

; The marker is an installer file; remove it with the program.
!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$INSTDIR\usage-stats.off"
!macroend
