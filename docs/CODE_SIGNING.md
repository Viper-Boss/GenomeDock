# 代码签名 / Code signing

GenomeDock 的 Windows 版本通过 **SignPath Foundation 免费开源代码签名**进行 Authenticode 签名
（Free code signing provided by SignPath.io, certificate by SignPath Foundation）。
CI 已经接好，申请通过并填好凭据后，打 `v*` 标签发布时会自动提交签名请求。

- 申请与配置的完整步骤（含英文申请表可直接填写的内容）：[SIGNPATH_APPLICATION.md](SIGNPATH_APPLICATION.md)
- 签名策略（对外公开的 Code signing policy）：见 [README](../README.md#code-signing-policy)
- 隐私政策（SignPath 要求安装时展示并可关闭）：[PRIVACY.md](PRIVACY.md)

## 签什么、不签什么

| 文件 | 是否签名 | 说明 |
|---|---|---|
| `GenomeDock.exe`（桌面程序） | ✅ | 先签名，再打进安装包 |
| `GenomeDock_<版本>_x64-setup.exe`（NSIS 安装包） | ✅ | 安装包本身再签一次 |
| `samtools.exe`、`bgzip.exe`、`tabix.exe`、`aria2c.exe` | ❌ | 上游开源程序，SignPath Foundation 规定不得以本项目名义签名；版本与 SHA-256 固定在 `packaging/engines/versions.env` |
| `uninstall.exe` | ❌ | 由安装程序在安装时生成 |
| 飞牛 `.fpk`、Docker 镜像 | — | 不需要 Authenticode；发布时附 `.sha256` |

MSI 包已停止提供：SignPath Foundation 要求默认开启的联网功能在**安装时展示隐私说明并提供关闭选项**，
这在 NSIS 安装程序中实现（`apps/desktop/src-tauri/windows/installer-hooks.nsh`）。

## CI 流程（`.github/workflows/packages.yml` → `windows` 任务）

```
tauri build --no-bundle                 → target/release/GenomeDock.exe
检查版本信息（ProductName/CompanyName/ProductVersion）
[标签 + 已配置] 上传 → SignPath 签名（等待人工批准）→ 替换为已签名的 exe
tauri bundle --bundles nsis --no-binary-patching → GenomeDock_<ver>_x64-setup.exe（不改动已签名的 exe）
检查版本信息
[标签 + 已配置] 上传 → SignPath 签名 → 替换 → Get-AuthenticodeSignature 必须为 Valid
生成 .sha256 并上传产物；标签构建会创建草稿 Release
```

- 只有**推送 `v*` 标签**且配置了 `SIGNPATH_API_TOKEN` 与 `SIGNPATH_ORGANIZATION_ID` 时才签名；
  其他构建（main 分支、手动运行、Fork）照常产出未签名安装包，不会失败。
- 每次签名请求都需要维护者在 SignPath 网页上**人工批准**（SignPath Foundation 的要求），CI 最多等待 60 分钟。

需要在仓库 **Settings → Secrets and variables → Actions** 中添加：

| 类型 | 名称 | 值 |
|---|---|---|
| Secret | `SIGNPATH_API_TOKEN` | SignPath 中 CI 提交用户（Submitter）的 API Token |
| Variable | `SIGNPATH_ORGANIZATION_ID` | SignPath 组织 ID（Organization settings 中可见） |
| Variable（可选） | `SIGNPATH_PROJECT_SLUG` | 默认 `genomedock` |
| Variable（可选） | `SIGNPATH_SIGNING_POLICY_SLUG` | 默认 `release-signing` |
| Variable（可选） | `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` | 默认 `windows` |

## 须知

- 签名后安装包的“发布者”显示为 **SignPath Foundation**（证书主体），不是个人名字；程序的版本信息里仍是
  `GenomeDock` / `Viper-Boss`。
- 新证书也需要积累下载量后 SmartScreen 提示才会消失（EV 证书自 2024 年起同样如此）。
- 签名后可用 `signtool verify /pa /v <文件>` 或 右键 → 属性 → 数字签名 检查。

## 其它方案（SignPath 未通过时）

| 方案 | 费用 | 说明 |
|---|---|---|
| Certum 开源代码签名证书 | 每年几十欧元量级 | 证书主体为个人姓名；通过 SimplySign 云签名，可在 CI 中使用但配置较繁琐 |
| Azure Trusted Signing | 约每月 10 美元 | 资格限于部分国家/地区，中国大陆个人开发者通常无法申请 |
| 商业 OV 证书 + 云 HSM（DigiCert KeyLocker、SSL.com eSigner 等） | 每年数百美元 | 可在 `tauri.conf.json` 设置 `bundle.windows.signCommand` 接入 |

自 2023 年 6 月起证书私钥必须保存在硬件或云 HSM 中，不能再把 `.pfx` 放进 GitHub Secrets。
