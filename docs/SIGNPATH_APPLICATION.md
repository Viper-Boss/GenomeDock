# 申请 SignPath Foundation 免费代码签名 / Applying to SignPath Foundation

SignPath Foundation 为开源项目免费提供 Windows 代码签名证书（证书主体为 “SignPath Foundation”），
签名在其云 HSM 中完成，构建必须来自公开的 GitHub Actions。本仓库的 CI、隐私政策、签名策略都已按其条款准备好，
**剩下的步骤只能由维护者本人完成**（需要你的账号、邮箱和同意条款）。

## 顺序（不能颠倒）

| # | 步骤 | 何时 |
|---|---|---|
| 1 | 开启 GitHub 两步验证（2FA） | 现在 |
| 2 | 把本分支合并到 `main`，发布一个**未签名**的 `v0.1.0` Release | 申请之前 |
| 3 | 确认 README 中的 [Code signing policy](../README.md#code-signing-policy) 与 [隐私政策](PRIVACY.md) 已在 `main` 上 | 与申请同时 |
| 4 | 在 <https://signpath.org/apply> 提交申请 | v0.1.0 发布后 |
| 5 | 获批后在 SignPath 中建项目、制品配置、签名策略、CI 用户 | 获批后 |
| 6 | 在 GitHub 仓库添加 1 个 Secret + 1~4 个 Variables | 第 5 步之后 |
| 7 | 推送 `v0.1.1` 等标签，在 SignPath 中批准签名请求 | 第 6 步之后 |

SignPath Foundation 只接受“已经以待签名形式发布过”的项目，所以第 2 步必须在申请前完成。

### 第 1 步：两步验证

条款要求所有有提交权限的成员在 GitHub 和 SignPath 上都启用多因素认证：
GitHub → Settings → Password and authentication → Two-factor authentication。

### 第 2 步：发布未签名的 v0.1.0

```bash
git checkout main && git merge claude/genome-decompression-tool-nftith && git push
git tag v0.1.0 && git push origin v0.1.0
```

`Packages` 工作流会构建全部安装包并创建**草稿** Release；在 GitHub Releases 页面检查附件后点 “Publish release”。
顺便在仓库首页右侧 “About” 里填写简介（Description）和主题标签，申请表的 Homepage 就是仓库首页。

### 第 3 步：签名策略与隐私政策

已写好，无需改动：

- README 的 `## Code signing policy`（SignPath 要求放在主页和下载页；发布 Release 时在说明里附上
  `Code signing policy: https://github.com/Viper-Boss/GenomeDock#code-signing-policy`）。
- [docs/PRIVACY.md](PRIVACY.md)。NKN 匿名统计默认开启，属于“向用户未指定的系统传输数据”，条款要求：
  写进隐私政策 ✅、**安装时展示** ✅（Windows 安装程序弹窗 / fnOS 安装向导）、**安装时可关闭** ✅（选“否”/关闭开关 /
  Docker `GENOMEDOCK_USAGE_STATS=off`）。

获批并完成首次签名后，把 README 中“已提交申请；获批前发布的安装包未签名”这句删掉即可。

## 第 4 步：申请表（可直接复制）

打开 <https://signpath.org/apply>（若页面变化，也可下载其 OSS 申请表 Excel 填好后发到 `oss-support@signpath.org`）。

| 字段 | 填写 |
|---|---|
| Name | `GenomeDock` |
| Handle | `genomedock` |
| Type | `Program` |
| License | `GNU Affero General Public License v3.0 only (AGPL-3.0-only)` — `https://www.gnu.org/licenses/agpl-3.0.html` |
| Repository URL | `https://github.com/Viper-Boss/GenomeDock` |
| Homepage URL | `https://github.com/Viper-Boss/GenomeDock` |
| Download URL | `https://github.com/Viper-Boss/GenomeDock/releases` |
| Privacy Policy URL | `https://github.com/Viper-Boss/GenomeDock/blob/main/docs/PRIVACY.md` |
| Wikipedia URL | （留空） |
| Tagline | `Privacy-first desktop and NAS app for managing and converting your own genome data (CRAM/BAM/VCF)` |
| User Full Name | 你的真实姓名（拼音即可） |
| User Email | 你的邮箱（与 GitHub 账号一致更好） |
| Build System | `GitHub Actions` |
| Accept terms of use | 勾选（先阅读 <https://signpath.org/terms.html>） |

**Description**（英文，一段即可）：

> GenomeDock is an open-source (AGPL-3.0) graphical tool for people who received their own whole-genome
> sequencing data (typically 30× CRAM/BAM/VCF files) and want to use it without the command line. It wraps
> Samtools/HTSlib: it registers files without copying them, reads their headers, finds and downloads the
> matching reference genome and verifies it sequence-by-sequence by MD5, converts CRAM to BAM or FASTQ, builds
> indexes and computes statistics, with a task-manager-style resource monitor while jobs run. All genome data is
> processed locally and never uploaded. It ships as a Windows desktop app (Tauri, NSIS installer) and as a
> web app for fnOS NAS devices and Docker. Public reference data can be downloaded over HTTPS or BitTorrent with
> official web seeds. The Windows build is produced from source by the public GitHub Actions workflow
> `.github/workflows/packages.yml`; bundled upstream tools (samtools, bgzip, tabix, aria2c) are pinned by
> version and SHA-256 and are not signed by this project.

**Reputation**（如实填写；新项目这一项较弱，这是被拒的最大风险）：

> GenomeDock is a new project (first release v0.1.0, 2026). It is developed in the open on GitHub with CI
> (tests against real samtools/aria2 builds), documentation in Chinese and English, a published privacy policy
> and security policy. Its target users are Chinese consumers of direct-to-consumer genome sequencing services,
> for whom unsigned installers trigger SmartScreen warnings that are a major barrier. We do not yet have
> download statistics or third-party coverage; we are happy to provide more information.

（发布后若有下载量、Star、用户反馈、媒体/论坛介绍，可补充在这里，会明显提高通过率。）

## 第 5 步：获批后在 SignPath 中配置

1. **项目**：为本仓库创建项目，slug 用 `genomedock`。在组织页面记下 **Organization ID**（GUID）。
   在项目中关联预置的 **Trusted Build System “GitHub.com”**。
2. **制品配置（Artifact configuration）**：slug 用 `windows`，内容复制
   [`packaging/signpath/artifact-configuration.xml`](../packaging/signpath/artifact-configuration.xml)。
   它要求被签文件的版本信息为 `ProductName=GenomeDock`、`CompanyName=Viper-Boss`、`ProductVersion=<版本>`，
   CI 在提交前已检查这三项（`GenomeDock.exe` 由 Tauri 从 `tauri.conf.json` 的 `productName`/`publisher`/`version` 生成；
   安装包由 NSIS 模板 + `installer-hooks.nsh` 中的 `VIAddVersionKey "CompanyName"` 生成）。
   **因此以后不要修改 `productName`、`publisher`，版本号保持 `x.y.z` 形式。**
3. **签名策略（Signing policy）**：slug 用 `release-signing`（SignPath Foundation 通常会预置），把自己设为 **Approver**。
4. **CI 用户**：创建一个 CI 用户，设为该签名策略的 **Submitter**，生成 **API Token**。

## 第 6 步：GitHub 仓库设置

仓库 → Settings → Secrets and variables → Actions：

| 类型 | 名称 | 值 |
|---|---|---|
| **Secret** | `SIGNPATH_API_TOKEN` | 第 5.4 步的 API Token（唯一的机密） |
| Variable | `SIGNPATH_ORGANIZATION_ID` | 组织 ID |
| Variable（仅当不同于默认值） | `SIGNPATH_PROJECT_SLUG` | 默认 `genomedock` |
| Variable（仅当不同于默认值） | `SIGNPATH_SIGNING_POLICY_SLUG` | 默认 `release-signing` |
| Variable（仅当不同于默认值） | `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` | 默认 `windows` |

未设置时（包括 Fork）CI 照常构建未签名安装包，不会失败。

## 第 7 步：第一次签名发布

1. 推送标签，例如 `git tag v0.1.1 && git push origin v0.1.1`。
2. SignPath 中会先后出现**两个**签名请求（先 `GenomeDock.exe`，再安装包），逐个 **Approve**；每个最多等待 60 分钟，
   超时会让任务失败（不会发布错误的包，重跑即可）。
3. CI 会用 `Get-AuthenticodeSignature` 确认两个文件签名有效后才上传；草稿 Release 检查后发布。
4. 在 Windows 上右键安装包 → 属性 → 数字签名，签名者应为 **SignPath Foundation**。

## 条款对照

| 条款 | 状态 |
|---|---|
| OSI 认可的许可证，无商业双授权 | ✅ AGPL-3.0-only，单一许可 |
| 无专有组件 | ✅ 全部依赖为开源（见 THIRD_PARTY_NOTICES.md） |
| 无恶意软件/PUP，可正常卸载 | ✅ NSIS 卸载程序，注册“应用和功能” |
| 已以待签名形式发布 | ⏳ 第 2 步 |
| 下载页说明功能 | ✅ README / Release 说明 |
| 主页与下载页有 Code signing policy | ✅ README（Release 说明中附链接） |
| 签名文件带产品名称与版本元数据，并由制品配置强制校验 | ✅ 见第 5.2 步，CI 检查 |
| 不签上游程序 | ✅ samtools/bgzip/tabix/aria2c 不签 |
| 向非用户指定系统传数据须写隐私政策、安装时展示并可关闭 | ✅ NKN 统计，见 PRIVACY.md 与安装程序 |
| 所有成员启用 MFA | ⏳ 第 1 步 |
| 每次发布人工批准 | ✅ 签名策略 Approver |
