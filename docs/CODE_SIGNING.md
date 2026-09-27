# 代码签名 / Code signing

目标：Windows 安装包（`.exe` / `.msi`）以及安装后的 `GenomeDock.exe`、内置引擎都带有可信的 Authenticode 签名，
减少 SmartScreen “已保护你的电脑”提示，并让用户能确认安装包来自本项目、未被篡改。

## 需要知道的几件事

- 自 2023 年 6 月起，公开 CA 签发的代码签名证书的私钥必须保存在硬件（USB 令牌/HSM）或云 HSM 中，
  不能再导出 `.pfx` 放进 GitHub Secrets。要在 CI 里自动签名，需要选**云签名服务**。
- EV 证书现在也**不会**立刻消除 SmartScreen 提示（微软 2024 年取消了 EV 的“即时信誉”）。OV 和 EV 都要靠
  下载量慢慢积累信誉，所以个人开源项目一般用 OV 或免费开源签名即可。
- 签名前后都应先发布 `.sha256` 校验值（CI 已为 fpk 生成）；签名不能替代开源透明度。
- 飞牛 fpk 目前无需代码签名；上架飞牛官方应用中心需要在 fnOS 开发者平台提交审核（手动安装 fpk 不需要）。

## 可选方案（推荐顺序）

| 方案 | 费用 | 适合 | CI 自动签名 | 说明 |
|---|---|---|---|---|
| **SignPath Foundation**（signpath.org） | 开源项目免费 | 公开的 OSI 许可项目（AGPL 符合） | ✅ 官方 GitHub Action | 需申请并通过审核；证书主体是 SignPath Foundation，签名说明中注明项目。签名在其云 HSM 中完成，要求构建来自公开的 GitHub Actions。 |
| **Certum 开源代码签名证书**（certum.eu） | 较低（每年几十欧元量级） | 个人开源开发者 | ⚠️ 通过 SimplySign 云签名，可在 CI 中使用但配置较繁琐 | 证书主体为你的名字，需要身份验证。 |
| **Azure Trusted Signing**（微软托管签名） | 约每月 10 美元 | 有资格的组织/个人 | ✅ `azure/trusted-signing-action` | 发布时仅对部分国家/地区的组织和个人开放，中国大陆个人开发者通常无法申请——申请前请确认最新的资格要求。 |
| 商业 OV 证书 + 云 HSM（DigiCert KeyLocker、SSL.com eSigner、GlobalSign 等） | 每年约数百美元 | 公司或个人 | ✅ | 国内代理商也能购买，注意选择支持云签名的产品。 |

**建议**：先申请 SignPath Foundation（免费、与 GitHub Actions 集成好）；如果不通过，再考虑 Certum 开源证书。

## 接入步骤（拿到签名服务后）

1. 在仓库 **Settings → Secrets and variables → Actions** 中保存签名服务给出的凭据（切勿提交到代码里）。
2. 在 `.github/workflows/packages.yml` 的 Windows 任务中增加签名：
   - **SignPath**：先上传未签名的构建产物，再用 `signpath/github-action-submit-signing-request` 提交签名请求并下载签名后的安装包。
   - **Azure Trusted Signing / 其他云 HSM**：在 `apps/desktop/src-tauri/tauri.conf.json` 设置
     `bundle.windows.signCommand`（Tauri 2 会对应用 exe、引擎和安装包逐个调用，`%1` 为文件路径），
     或在 `tauri build` 之后用 `signtool` / 服务商提供的命令行工具签名。
3. 需要签名的文件：`GenomeDock.exe`、`resources/engines/*.exe`（samtools、bgzip、tabix、aria2c）、NSIS 安装包和 MSI。
4. 签名后用 `signtool verify /pa /v <文件>` 或右键 → 属性 → 数字签名 检查。

确定方案并拿到凭据后，把服务名称告诉维护者（或 Claude），即可在 CI 中接入对应的签名步骤。
