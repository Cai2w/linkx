# 构建 LinkX

[项目首页](../README.md) · [使用指南](guide.md) · [来源说明](../NOTICE.md)

首版目标是 macOS 14 及以上的 Apple Silicon 和 Windows 10/11 x64。版本号由根 [Cargo.toml](../Cargo.toml) 中的 `workspace.package.version` 统一管理。

## 源码结构

| 路径 | 用途 |
| --- | --- |
| [client](../client/) | 桌面入口、Windows 原生控制端与被控端、macOS 桥接 |
| [crates/ui](../crates/ui/) | 两端共用的 GPUI 主窗口、托盘、更新逻辑和图标 |
| [crates/core](../crates/core/) 与 [host-core](../crates/host-core/) | 协议、会话、传输与被控端策略 |
| [host](../host/) 与 [mobile-ffi](../crates/mobile-ffi/) | Mac 原生实现、Swift 和 Rust 之间的 C 接口 |
| [web](../crates/web/) 与 [web-viewer](../crates/web-viewer/) | 网页控制服务与浏览器端 WebAssembly |
| [installer](../installer/) 与 [tools](../tools/) | 桌面打包与开发检查工具 |

工作区保留部分原模块名。`crates/mobile-ffi` 参与桌面构建，即使不编译手机应用也需要它。`crates/web-viewer/src/test.h264` 是编译时嵌入的解码测试图像。

## 编译

使用 Rust stable。在目标平台安装相应工具。网页控制端需要 WebAssembly 编译目标。

```sh
rustup target add wasm32-unknown-unknown
```

### macOS

使用 Apple Command Line Tools 或 Xcode，确保能调用 Swift、Clang 和 macOS SDK。以下命令仅编译主程序。

```sh
MACOSX_DEPLOYMENT_TARGET=14.0 cargo build --locked --release -p linkx
```

若要制作应用包和安装包，请先检查 [应用封装](../tools/package-mac.sh) 和 [PKG 打包](../tools/package-mac-pkg.sh) 脚本的文件替换、签名及钥匙串操作。应用标识为 `wang.cai2.linkx`。`LINKX_SIGN_ID` 指定应用签名身份，`LINKX_PKG_SIGN_ID` 指定安装包签名身份。开发时的临时签名不能作为发布签名依据。

```sh
tools/package-mac.sh --no-build
tools/package-mac-pkg.sh
```

产物为 `dist/LinkX.app` 与 `dist/linkx-macos-arm64.pkg`。打包不等于安装。运行安装包可能中断远控，签名要求发生变化时权限可能需要重新授予。

### Windows

在 Visual Studio 开发者终端使用 Rust MSVC 工具链。需要 C++ 桌面开发工具和带 `fxc.exe`、`rc.exe` 的 Windows SDK。如需指定资源编译器，用环境变量 `RC` 提供路径。

```powershell
cargo build --locked --release -p linkx
```

[Windows 打包脚本](../tools/package-windows.ps1) 还需要 NSIS 3。它会下载并核对[固定版本的虚拟显示器驱动](../installer/vdd.env)，再生成 `dist\linkx-windows-x64-setup.exe`。

```powershell
.\tools\package-windows.ps1
```

## 自动构建与测试

[Desktop CI](https://github.com/Cai2w/linkx/actions/workflows/desktop.yml) 在推送到 `main` 或向 `main` 提交拉取请求时运行。仅改动 `docs/`、各级 `README.md`、根目录的 `PROTOCOL.md` 或 `UI_SPEC.md` 时跳过。随产物分发的 `NOTICE.md` 仍触发构建。也可以在 Actions 页面选择 **Run workflow** 手动运行，不受路径过滤影响。

Windows x64 和 macOS arm64 分别缓存 Rust 依赖及其编译产物，仅在 `main` 上写入缓存。无论是否命中缓存，两端都执行产品身份检查、Release 编译与工作区测试。

```sh
cargo build --locked --release -p linkx
cargo test --locked --workspace --release --no-fail-fast
```

常规构建在各平台通过测试后打包并静态检查，将下表中的文件上传到该次运行的 **Artifacts**，保留 7 天。解压后查看 `COMMIT`，按 `SHA256SUMS` 核对文件。

| 平台 | 编译产物 | 测试安装包 |
| --- | --- | --- |
| Windows x64 | `linkx.exe` | `linkx-windows-x64-setup.exe` |
| macOS arm64 | `linkx.tar.gz`（保留可执行权限） | `linkx-macos-arm64.pkg` |

Windows 运行器按需安装 NSIS，校验固定版本驱动，使用 7-Zip 解包核对程序、图标、许可和驱动。macOS 运行器对应用使用临时签名，展开 PKG 核对应用身份、签名、版本、架构和安装脚本。CI 不运行安装器。

**仅供隔离测试。** Windows 安装程序和 macOS PKG 均未做发布签名，macOS 未公证。系统可能阻止打开，Mac 更新后可能需要重新授权。工作流只申请仓库读取权限，不创建标签或 Release，应用更新器不会分发这些产物。

### 长期签名测试包

仅在 `main` 上手动运行 Desktop CI 并勾选 `sign_macos` 才会请求长期签名。普通推送、拉取请求和默认手动运行仍使用临时签名。签名构建的 macOS 编译任务只上传 `signing-input-` 开头的中间文件，不提供临时签名安装包。Windows 流程不变。

两端均成功后，独立的 macOS 任务取回本次运行已测试的程序，核对提交与摘要，在临时钥匙串中签署 `LinkX.app`。密钥仅供签名步骤使用，清理后再封装 PKG，检查包内应用的证书指纹与签名。请下载 `linkx-macos-arm64-signed-` 开头的产物。这里签名的是应用，外层 PKG 未签名，未做 Apple 公证。不要用临时签名包覆盖长期签名版本，以免重新授权。

维护者需把 `macos-signing` 环境限制到受信任的 `main` 分支。该环境的 Secrets 为 `LINKX_MAC_CERTIFICATE`（Base64 编码的加密 P12）和 `LINKX_MAC_CERTIFICATE_PASSWORD`，变量 `LINKX_MAC_CERTIFICATE_SHA256` 为预期证书 DER 的小写 SHA-256。签名失败时停止，绝不回退到临时签名。构建不发布版本。

## 检查

在仓库根目录用 Python 3 检查产品身份、安装目标及资源。下一行命令仅执行更新模块的单元测试，使用模拟发布信息。

```sh
python3 tools/check-identity.py
cargo test --locked -p uulan-ui --lib -- update::tests:: --test-threads=1
```

macOS 离屏检查使用模拟设备和独立配置。在空目录中运行生成的 `identity-check`，避免测试文件写入源码目录。

```sh
cargo build --locked -p uulan-ui --features preview --bin identity-check
checker="$PWD/target/debug/identity-check"
out="$(mktemp -d)"
(cd "$out" && "$checker")
```

实际安装、系统授权、虚拟显示器、断开与重连仍需在测试设备上验收。请勿在唯一可用的远控连接上试装。

## 发布约定

桌面标签遵循 `vX.Y.Z`，例如 `v0.1.0`。更新器读取 [LinkX Releases](https://github.com/Cai2w/linkx/releases) 的普通发布，跳过草稿、预发布与 Nightly。发布前检查版本、签名及两端安装行为，并核对以下文件。

- `linkx-macos-arm64.pkg`
- `linkx-windows-x64-setup.exe`
- `SHA256SUMS`，每行一份文件，格式为 64 位十六进制摘要、两个空格和文件名

摘要校验用于确认下载内容一致，不能替代平台代码签名。签名凭据和个人配置不得提交。首次源码公开不包含自动发版工作流。
