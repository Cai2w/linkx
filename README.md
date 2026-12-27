<p align="center">
  <img src="crates/web/page/icon.png" alt="LinkX" width="88">
</p>

<h1 align="center">LinkX</h1>

<p align="center">
  局域网远程桌面 · Windows 与 macOS<br>
  <em>Low-latency remote desktop for Windows and macOS on a trusted LAN.</em>
</p>

<p align="center">
  <a href="docs/guide.md">使用指南</a> ·
  <a href="docs/development.md">从源码构建</a> ·
  <a href="PROTOCOL.md">通信协议</a> ·
  <a href="LICENSE">MIT 许可</a>
</p>

LinkX 让同一局域网中的电脑直接连接。你可以在 Windows 上控制 Mac，也可以从 Mac 连接 Windows。连接时无需注册账号或部署中转服务器。

**0.1.0 开发预览** · Windows x64 与 macOS arm64 的编译、测试和打包结果见 [Desktop CI](https://github.com/Cai2w/linkx/actions/workflows/desktop.yml)。[CI 测试包](docs/development.md#自动构建与测试)未做发布签名，仅供隔离验证。双端连接与真实升级仍待实机验证。正式安装包将在验证后发布到 [LinkX Releases](https://github.com/Cai2w/linkx/releases)。

> [!WARNING]
> **仅限可信局域网。** 桌面远控协议以明文传输密码、画面、输入、剪贴板和文件。连接后，对方可以操作电脑并访问当前用户可读的文件。不要把远控端口映射到公网。

## 小窗口也能保留源画面的分辨率

用小窗口看代码时，控制端缩小窗口可能让被控端先降低传输分辨率。LinkX 在 Mac 的「本机 → 画面传输」中增加了 **保持原始分辨率传输** 开关。

例如，在没有网络拥塞或额外分辨率限制的情况下，Mac 的源画面为 2560 × 1440，Windows 的显示区域缩小到 1280 × 720。开启后，Mac 仍以 2560 × 1440 为编码目标，Windows 负责缩放显示。

![LinkX 本机页，画面传输开关已开启](docs/images/host.png)

*图为使用模拟设备生成的界面预览。开关默认关闭，可在会话中切换。启用可能增加带宽和编解码负载，网络拥塞时仍可降级，副屏模式保持原有策略。*

## 桌面能力

| 场景 | 功能 |
| --- | --- |
| 连接设备 | 局域网自动发现、手动输入地址、键鼠控制、全屏与窗口模式 |
| 查看画面 | HEVC / H.264、硬件编解码、局部更新与 4:4:4 文字显示，受硬件和协商结果影响 |
| 多设备办公 | 音频、剪贴板、文件传输、切换显示器和副屏 |
| 浏览器访问 | 被控端可单独开启网页控制，无需在控制设备上安装桌面客户端 |

## 构建与参与

准备 Rust stable 和 `wasm32-unknown-unknown` 目标，再按[开发指南](docs/development.md)安装对应平台的工具。完整桌面构建包含浏览器控制端。

```sh
rustup target add wasm32-unknown-unknown
cargo build --locked --release -p linkx
```

遇到问题时，欢迎在 [Issues](https://github.com/Cai2w/linkx/issues) 提供两端的系统和应用版本、复现步骤、期望与实际结果。请先移除密码、设备地址、个人路径和其他敏感内容。

## 来源与致谢

LinkX 基于 [UULAN v1.1.0](https://github.com/jizizr/uulan/tree/v1.1.0) 独立维护，沿用其远控引擎与 v2 协议。感谢 [jizizr](https://github.com/jizizr) 和上游贡献者，特别感谢 [EdwinHu-OvO](https://github.com/EdwinHu-OvO) 在局部更新方面的工作（[上游 #22](https://github.com/jizizr/uulan/pull/22)、[上游 #26](https://github.com/jizizr/uulan/pull/26)）。

源码按 [MIT License](LICENSE) 提供。上游版权声明、代码来源与第三方组件见[来源说明](NOTICE.md)。
