<p align="center">
  <img src="crates/web/page/icon.png" alt="LinkX" width="88">
</p>

<h1 align="center">LinkX</h1>

<p align="center">
  Windows 与 macOS 之间的局域网远程桌面<br>
  <em>Remote desktop for Windows and macOS on a trusted LAN.</em>
</p>

<p align="center">
  <a href="https://github.com/Cai2w/linkx/releases/latest">最新公开测试版</a> ·
  <a href="docs/guide.md">使用指南</a> ·
  <a href="docs/development.md">从源码构建</a> ·
  <a href="PROTOCOL.md">通信协议</a> ·
  <a href="LICENSE">MIT 许可</a>
</p>

LinkX 让同一局域网中的两台电脑直接连接，无需注册账号或部署中转服务器。你可以在 Windows 上用一个小窗口操作 Mac、阅读代码，也可以从 Mac 连接 Windows。

> [!WARNING]
> **仅在可信局域网内使用。** 桌面远控协议以明文传输密码、画面、键鼠输入、剪贴板和文件。连接成功后，对方可以操作电脑并访问当前用户可读的文件。请使用独立密码，不要把远控端口映射到公网。

## 下载公开测试版

| 平台 | 安装包 | 安装提示 |
| --- | --- | --- |
| Windows 10 / 11 · x64 | [下载 EXE](https://github.com/Cai2w/linkx/releases/latest/download/linkx-windows-x64-setup.exe) | 安装程序未签名。仅用来控制 Mac 时，可不选系统服务。 |
| macOS 14 及以上 · Apple Silicon | [下载 PKG](https://github.com/Cai2w/linkx/releases/latest/download/linkx-macos-arm64.pkg) | 应用使用项目自签名，PKG 未签名，未经过 Apple 公证。 |

已安装 LinkX 的用户可在「关于」中检查更新。安装会中断远控，请先保存工作。首次安装前请核对 [SHA256SUMS](https://github.com/Cai2w/linkx/releases/latest/download/SHA256SUMS)。系统可能提示无法验证开发者，请先阅读[安装与校验说明](docs/guide.md#安装与校验)。远程维护无显示器的电脑时，请先准备好其他可用的控制方式。

## 第一次连接

1. 在**被控电脑**上打开「本机」，开启「允许其他设备控制这台电脑」，查看连接密码。Mac 还需允许屏幕录制和辅助功能，按提示重新打开 LinkX。
2. 在**控制电脑**上打开「设备」，选择发现的电脑，或手动输入其局域网 IP 地址。
3. 输入被控电脑显示的密码，点击「连接」。用控制中心切换全屏、查看传输统计或断开连接。

## 小窗口里看清代码

Windows 控制端缩小画面时默认使用「轻度增强」。在远程窗口打开「画质 → 画面清晰度增强」，可以即时对比关闭、轻度增强和自适应增强。也可以在主窗口「设置 → 远程会话」里设置下次连接的档位。按原尺寸显示或放大时自动跳过增强。

缩小远程窗口时，默认策略会按窗口大小调整传输分辨率。如果你想在小窗口里保留更多文字细节，在**被控 Mac** 上打开「本机 → 画面传输 → **保持原始分辨率传输**」。开关默认关闭，可以在连接中切换。

例如，在一次 Windows 控制 Mac 的实测中，同一个小窗口收到的画面从 2006 × 1128 恢复到了源屏的 2560 × 1440。Windows 负责缩放显示。你可以在 Windows 会话中按 `Ctrl + Alt + Shift + S` 查看实际传输尺寸。

![LinkX 的 Mac 本机页，画面传输下的保持原始分辨率传输已开启](docs/images/host.png)

*图为使用模拟设备生成的界面预览。* 保持高分辨率可能增加带宽和编解码负载。网络拥塞时仍可降级，副屏模式不受此开关影响。

## 常用功能

| 场景 | 操作 |
| --- | --- |
| 看彩色代码 | 在「画质」中尝试「4:4:4 清晰文字（办公/代码）」，通过串流统计确认实际模式。 |
| 滚动长文档 | 按硬件和网络条件选择帧率，支持 H.264、HEVC 和局部更新。 |
| 跨设备工作 | 在「工具」中同步剪贴板、发送文件或从对方下载，也可以单独切换声音。 |
| 多屏与网页控制 | 切换显示器、使用副屏，或在被控端按需开启网页控制。 |

## 测试范围与反馈

首版已在 Windows 控制无头 Mac 的场景下试用，覆盖小窗缩放、主动重连、键鼠、双向剪贴板、文件传输、音频及后台运行。反向控制、长期稳定性和跨版本升级后的授权延续仍待进一步验证。已知限制见[版本说明](https://github.com/Cai2w/linkx/releases/latest)。

更新请使用「关于」页或 [LinkX Releases](https://github.com/Cai2w/linkx/releases)。开发者可查看[构建与测试指南](docs/development.md)和 [Desktop CI](https://github.com/Cai2w/linkx/actions/workflows/desktop.yml)。

遇到问题时，欢迎在 [Issues](https://github.com/Cai2w/linkx/issues) 提供两端的系统版本、LinkX 版本、复现步骤及实际结果。请先遮挡密码、设备地址和个人路径，不要上传完整配置或原始日志。

## 来源与致谢

LinkX 基于 [UULAN v1.1.0](https://github.com/jizizr/uulan/tree/v1.1.0) 独立维护，沿用其远控引擎与 v2 协议。0.1.1 源码还纳入了 [NVIDIA 被控端切换编码档位时的花屏修复](https://github.com/jizizr/uulan/commit/db3cb60cce4647b17350ebe60dff524c5ebb1176)。感谢 [jizizr](https://github.com/jizizr) 和上游贡献者，特别感谢 [EdwinHu-OvO](https://github.com/EdwinHu-OvO) 在局部更新方面的工作（[上游 #22](https://github.com/jizizr/uulan/pull/22)、[上游 #26](https://github.com/jizizr/uulan/pull/26)）。

源码按 [MIT License](LICENSE) 提供。上游版权声明、代码来源与第三方组件见[来源说明](NOTICE.md)。
