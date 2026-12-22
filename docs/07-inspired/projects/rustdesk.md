# RustDesk 来源与版本

> **状态** — CURRENT · 现行上游版本记录<br>
> **对应代码** — [原始便携格式](../../../libs/portable/src/bin_reader.rs)、[配置解析](../../../src/custom_server.rs)、[LumaPier 构建脚本](../../../tools/lumapier-windows/build.ps1)<br>
> **维护提示** — 变更上游源码、子模块、便携文件和运行目录指纹时，核对精确版本差异和回退方式。<br>
> **最后验证** — 2026-12-22（补充本仓视频质量控制源码对照，历史分发信息沿用原验证）

## 一、各版本分别用于什么

LumaPier 发行标签、独立启动器版本和 RustDesk 原版版本分别维护。[预发布批次 `v0.1.0-beta.9`](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.9)对应的启动器在诊断中显示 `0.1.0`。原生客户端的实际构建提交请以发行附件中的 `BUILDINFO.json` 或构建制品中的 `build.json` 为准。

| 来源 | 用途 |
|---|---|
| [RustDesk 源码基线 f8c0e7424](https://github.com/rustdesk/rustdesk/tree/f8c0e7424c33d368f6ebae2a379c55099064316f) | 本仓保留的上游历史。包含 Rust、Flutter、原生平台和工程配置 |
| [官方 1.5.5 发行](https://github.com/rustdesk/rustdesk/releases/tag/1.5.5) | Windows 分发包使用的原版 x64 便携文件，源码标签对应 [c8fcee54f](https://github.com/rustdesk/rustdesk/tree/c8fcee54fa301850cbe22190e0c2dc38ba4f67bf) |
| [hbb_common 4aa4ed265](https://github.com/rustdesk/hbb_common/tree/4aa4ed26519b15ede45ca3fa5b955c687b4cd3ae) | 基线和运行版共用的上游子模块版本，本轮未改动 |

便携文件名为 `rustdesk-1.5.5-x86_64.exe`。该文件的 SHA-256 为 `24102101febd3cecd44a31b015c36221bb21bd5369a580435252b43353888cd9`。LumaPier 构建脚本按原版格式读取经核验的文件，运行前通过整套文件指纹复核。原版签名、更新验证、Rust 引擎与 Flutter 桥保持不变。

上述摘要和原版发布者签名仅适用于该官方文件。LumaPier 重新打包的 `LumaPier-Windows-x64.zip` 另有对应的 `.zip.sha256`，请按[Windows 核对步骤](../../06-build/01-windows.md)检查。

## 二、维护与回退

更换原版时，先比较 [便携打包格式](https://github.com/rustdesk/rustdesk/blob/1.5.5/libs/portable/src/bin_reader.rs)、[Windows 启动参数](https://github.com/rustdesk/rustdesk/blob/1.5.5/src/platform/windows.rs) 和 [Flutter 配置串](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/common.dart)。逐项确认官方文件摘要、签名、载荷边界、文件数和[运行目录指纹](../../../tools/lumapier-windows/Client.cs)。用独立目录复建并重跑[验收清单](../../08-progress/01-changelog.md)。

若验证失败，保留原工作目录和用户配置，重新解压此前核验通过的完整包。不要混用不同版本的单个 DLL 或直接放宽指纹检查。

## 三、上游资料

[原版英文首页](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md)和[原版中文首页](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/docs/README-ZH.md)保留原工程构建步骤、多语言入口和截图。仓内可查阅 [AGPL v3 许可](../../../LICENCE)、[上游中文贡献说明](../../CONTRIBUTING-ZH.md)、[上游中文行为准则](../../CODE_OF_CONDUCT-ZH.md)和[LumaPier 与上游的安全报告渠道](../../SECURITY.md)。

## 四、视频质量控制参考

本仓保留的 [RustDesk 画质控制](../../../src/server/video_qos.rs)会比较测得的延迟和当前连接的基线，根据连续反馈调整帧率与码率，并在压力减轻后逐步恢复。相关测试覆盖[低带宽](../../../src/server/video_qos/tests/low_bandwidth.rs)及[恢复过程](../../../src/server/video_qos/tests/recovery.rs)。此处核对本仓文件，不推断原版便携程序具有相同行为。

LumaPier 桌面工作区使用独立的 [JPEG 编码流程](../../../desktop-gpui/src/live/host/encoder.rs)。本地开发版结合持续的队列积压、实际入队字节数及带宽目标调整采集间隔与压缩质量。一次大画面后仍为小幅变化保留响应机会，持续变化后再检查静止文字的清晰度恢复。控制中心的往返延迟用于观察连接，当前调节策略没有沿用上述 RustDesk 延迟基线算法。参见[回归步骤](../../08-progress/04-current.md)。

[返回文档中心](../../README.md)
