# 打包 / Packaging

所有正式包由 GitHub Actions（`.github/workflows/packages.yml`）构建；推送 `v*` 标签会创建草稿 Release。

## 引擎（固定版本 + SHA-256）
`packaging/engines/versions.env` 固定 samtools/htslib 1.24 与 aria2 1.37.0 及其 SHA-256。

```bash
bash packaging/engines/build-samtools.sh <out-dir>            # 静态编译 samtools/bgzip/tabix
bash packaging/engines/fetch-aria2.sh linux-x86_64 <out-dir>   # 或 linux-aarch64 / windows-x64
```
Linux 在 Alpine 容器中编译为全静态二进制；Windows 在 MSYS2 MINGW64 中编译为静态 `.exe`
（需要 zlib/bzip2/xz/libdeflate/libsystre，`CPPFLAGS=-DLZMA_API_STATIC`）。

两个 Linux 静态 ZIP 仅含 `aria2c`。各平台均从仓库复制与固定版本对应的 [aria2 许可](../packaging/engines/aria2-COPYING.txt)。更新 aria2 时，从[上游对应版本](https://github.com/aria2/aria2/blob/release-1.37.0/COPYING)复核原文，同步更新 `ARIA2_COPYING_SHA256`。Windows 还会核对 ZIP 内的 `COPYING` 并附上 `LICENSE.OpenSSL`。飞牛与 Docker 构建测试会逐字节检查成品中的许可。

## Windows 安装包（NSIS .exe）
```bash
pnpm -C apps/web install && pnpm -C apps/web build
# 把引擎放到 apps/desktop/src-tauri/resources/engines/
pnpm -C apps/desktop install && pnpm -C apps/desktop tauri build
# 产物：target/release/bundle/nsis/GenomeDock_<ver>_x64-setup.exe
```
安装包使用 WebView2 引导安装器；NSIS 安装界面支持简体中文/English；程序数据与安装目录分离。
`src-tauri/windows/installer-hooks.nsh` 在安装结束前说明匿名统计默认关闭，询问是否保留现有设置（选“否”写入 `usage-stats.off`，静默安装保留现有设置），
并给安装包补上 `CompanyName` 版本信息。不再提供 MSI（MSI 无法在安装时展示隐私说明并提供关闭选项）。
CI 在发布标签上通过 SignPath Foundation 对 `GenomeDock.exe` 和安装包签名，见 [CODE_SIGNING.md](CODE_SIGNING.md)。

## fnOS（.fpk，x86 与 ARM64）
```bash
cargo build --release --target x86_64-unknown-linux-musl -p genomedock-server   # ARM: aarch64-unknown-linux-musl
bash packaging/fnos/build-fpk.sh --arch x86 \
  --server target/x86_64-unknown-linux-musl/release/genomedock-server \
  --engines <engines-dir> --version 0.1.0 --out dist-packages
```
- 包结构：`manifest`、`cmd/`（main/install/uninstall/upgrade/config 回调）、`config/privilege`（以专用用户运行，非 root）、
  `config/resource`（创建 `GenomeDock` 共享目录）、`wizard/install`（管理员账号、是否关闭已开启的匿名统计）、`wizard/uninstall`（是否删除应用数据库）、
  `ICON.PNG`/`ICON_256.PNG`、`app.tgz`（`bin/`、`engines/`、`ui/`）。
- 若 PATH 中有官方 `fnpack`，脚本会用 `fnpack build` 打包；否则按相同结构用 tar 打包。
- **注意**：清单字段与向导格式依据公开资料编写，开发环境无法访问 fnOS 开发者文档，发布前请在 x86 与 ARM 真机上各验证一次安装、
  启动、目录授权、升级与卸载（CI 中已模拟 `TRIM_*` 环境变量完成安装回调与 start/status/stop）。

## Docker
```bash
docker build -f packaging/docker/Dockerfile -t genomedock .
docker compose -f packaging/docker/compose.yaml up -d
```
