; SPDX-License-Identifier: AGPL-3.0-only
; Copyright (C) 2026 Viper-Boss and GenomeDock contributors
;
; NSIS installer hooks for the GenomeDock Windows setup (tauri.conf.json →
; bundle.windows.nsis.installerHooks). Saved as UTF-8 with BOM so NSIS reads
; the Chinese text correctly.

; Tauri's template does not set CompanyName on the installer itself; set it so
; the installer and GenomeDock.exe carry the same version metadata.
VIAddVersionKey "CompanyName" "Viper-Boss"

; Anonymous usage statistics are on by default. The privacy policy summary is
; shown during installation and the user can decline. "No" writes
; $INSTDIR\usage-stats.off; the app reads it at start-up and switches the
; statistics off before anything is sent (it can be re-enabled in Settings).
; Silent installs (/S) keep the default; a later "No" is honoured again.
!macro NSIS_HOOK_POSTINSTALL
  ${If} $LANGUAGE == 2052
    MessageBox MB_YESNO|MB_ICONQUESTION "隐私说明：匿名使用人数统计$\r$\n$\r$\nGenomeDock 默认参与匿名使用人数统计，用于在界面右上角显示最近 24 小时 / 30 天 / 90 天有多少人使用过本软件：$\r$\n$\r$\n  • 首次启动时在本机生成一个随机 NKN 地址；$\r$\n  • 完成首次启动向导后，每 24 小时向 NKN 公共节点发送一次该地址的公钥和固定主题名；$\r$\n  • 不发送基因数据、文件名、路径、账号或设备信息（与任何联网请求一样，节点能看到你的公网 IP）；$\r$\n  • 随时可在“设置 → 隐私与统计”中关闭。$\r$\n$\r$\n你的基因数据只在本机处理，不会上传。完整隐私政策：$\r$\nhttps://github.com/Viper-Boss/GenomeDock/blob/main/docs/PRIVACY.md$\r$\n$\r$\n是否参与匿名使用人数统计？（选“否”则关闭统计）" /SD IDYES IDYES gd_stats_yes
  ${Else}
    MessageBox MB_YESNO|MB_ICONQUESTION "Privacy notice: anonymous usage statistics$\r$\n$\r$\nBy default GenomeDock takes part in anonymous user counting, used to show in the top-right corner how many people used it in the last 24 hours / 30 days / 90 days:$\r$\n$\r$\n  • a random NKN address is generated on this computer at first start;$\r$\n  • after the first-run wizard, its public key and fixed topic names are sent to public NKN nodes once every 24 hours;$\r$\n  • no genome data, file names, paths, account or device information is sent (as with any network request, the nodes see your public IP);$\r$\n  • you can turn it off at any time in Settings → Privacy.$\r$\n$\r$\nYour genome data is processed only on this computer and never uploaded. Full privacy policy:$\r$\nhttps://github.com/Viper-Boss/GenomeDock/blob/main/docs/PRIVACY.md$\r$\n$\r$\nTake part in the anonymous usage statistics? (No = turn them off)" /SD IDYES IDYES gd_stats_yes
  ${EndIf}
  FileOpen $0 "$INSTDIR\usage-stats.off" w
  FileWrite $0 "declined in the Windows installer$\r$\n"
  FileClose $0
  Goto gd_stats_done
  gd_stats_yes:
    Delete "$INSTDIR\usage-stats.off"
  gd_stats_done:
!macroend

; The marker is an installer file; remove it with the program.
!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$INSTDIR\usage-stats.off"
!macroend
