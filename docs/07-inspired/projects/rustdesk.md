# RustDesk 来源与版本

> **状态** — CURRENT<br>
> **对应代码** — [原始便携格式](../../../libs/portable/src/bin_reader.rs)、[配置解析](../../../src/custom_server.rs)、[光渡构建脚本](../../../tools/lumapier-windows/build.ps1)<br>
> **维护提示** — 变更上游源码、子模块、便携文件和运行目录指纹时，核对精确版本差异和回退方式。<br>
> **最后验证** — 2026-12-12

## 一、两个版本分别用于什么

| 来源 | 用途 |
|---|---|
| [RustDesk 源码基线 f8c0e7424](https://github.com/rustdesk/rustdesk/tree/f8c0e7424c33d368f6ebae2a379c55099064316f) | 本仓保留的上游历史。包含 Rust、Flutter、原生平台和工程配置 |
| [官方 1.5.5 发行](https://github.com/rustdesk/rustdesk/releases/tag/1.5.5) | Windows 分发包使用的原版 x64 便携文件，源码标签对应 [c8fcee54f](https://github.com/rustdesk/rustdesk/tree/c8fcee54fa301850cbe22190e0c2dc38ba4f67bf) |
| [hbb_common 4aa4ed265](https://github.com/rustdesk/hbb_common/tree/4aa4ed26519b15ede45ca3fa5b955c687b4cd3ae) | 基线和运行版共用的上游子模块版本，本轮未改动 |

便携文件名为 `rustdesk-1.5.5-x86_64.exe`。该文件的 SHA-256 为 `24102101febd3cecd44a31b015c36221bb21bd5369a580435252b43353888cd9`。光渡构建脚本按原版格式读取经核验的文件，运行前通过整套文件指纹复核。原版签名、更新验证、Rust 引擎与 Flutter 桥保持不变。

## 二、维护与回退

更换原版时，先比较 [便携打包格式](https://github.com/rustdesk/rustdesk/blob/1.5.5/libs/portable/src/bin_reader.rs)、[Windows 启动参数](https://github.com/rustdesk/rustdesk/blob/1.5.5/src/platform/windows.rs) 和 [Flutter 配置串](https://github.com/rustdesk/rustdesk/blob/1.5.5/flutter/lib/common.dart)。逐项确认官方文件摘要、签名、载荷边界、文件数和[运行目录指纹](../../../tools/lumapier-windows/Client.cs)。用独立目录复建并重跑[验收清单](../../08-progress/01-changelog.md)。

若验证失败，保留原工作目录和用户配置，重新解压此前核验通过的完整包。不要混用不同版本的单个 DLL 或直接放宽指纹检查。

## 三、上游资料

[原版英文首页](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md)和[原版中文首页](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/docs/README-ZH.md)保留原工程构建步骤、多语言入口和截图。仓内保留 [AGPL v3 许可](../../../LICENCE)、[上游贡献说明](../../CONTRIBUTING.md)和[上游安全说明](../../SECURITY.md)。

[返回文档中心](../../README.md)
