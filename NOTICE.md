# 来源与许可

LinkX 是基于 [UULAN v1.1.0](https://github.com/jizizr/uulan/tree/v1.1.0) 维护的独立桌面项目。首版基线为 [9cd187274386c6fc6c2feba7b744414a77f9aec7](https://github.com/jizizr/uulan/commit/9cd187274386c6fc6c2feba7b744414a77f9aec7)。

**UULAN · Copyright (c) 2026 jizizr**
本仓库保留原始 [MIT 许可全文](LICENSE)。感谢所有上游贡献者。LinkX 的主要改动包括 Mac 传输分辨率选项、独立的桌面与网页产品身份以及 LinkX 发布源。

## 组件

- [Intel Media SDK](https://github.com/Intel-Media-SDK/MediaSDK) 的 API 绑定见 [qsv_sys.rs](client/src/host/qsv_sys.rs)，源文件保留 Intel Corporation 的版权与 MIT 许可标注。
- Windows 打包脚本从 [Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver) 获取固定版本并校验摘要，见 [驱动版本与校验记录](installer/vdd.env)。仓库未包含驱动安装包。
- Rust 组件的名称、版本和来源见 [Cargo.lock](Cargo.lock)。各第三方组件适用其各自的许可。

为兼容上游，部分内部 crate、Swift 模块、接口和协议文档保留 UULAN 名称。LinkX 的安装包、版本号与更新发布独立管理。
