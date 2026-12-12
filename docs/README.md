# 光渡客户端文档中心

> **状态** — CURRENT · Windows 接入工具和多平台源码构建<br>
> **维护提示** — 新增、迁移或停用编号文档时，同步更新本索引。<br>
> **最后验证** — 2026-12-13

光渡保留 RustDesk 原仓历史，新增独立的 Windows 接入工具。带启动器的 Windows 分发包使用官方 RustDesk 1.5.5 x64。多平台源码工作流从本仓提交编译 Rust 和 Flutter，保留原版应用界面。

## 一、按需要阅读

| 需要 | 入口 |
|---|---|
| 第一次下载、选择系统版本、启动和卸载 | [从下载到第一次打开](02-getting-started/01-download.md) |
| Windows 启动器、切换服务器或导入已有客户端 | [中文使用指南](README-ZH.md) |
| 确认 Windows 要求与当前支持范围 | [Windows 运行说明](11-hosts/01-windows/01-overview.md) |
| 准备 JSON、配置串或检查接口 | [客户端接入约定](10-developer-api/01-client.md) |
| 编译 Windows 启动器、测试和核验原版分发包 | [Windows 构建和验证](06-build/01-windows.md) |
| 选择操作系统和架构、下载源码构建包和核对摘要 | [多平台源码构建](06-build/02-source.md) |
| 区分已实现、已验证和未覆盖项 | [客户端变更记录](08-progress/01-changelog.md) |
| 维护代码与文档 | [开发约定](../AGENTS.md) · [文档规则](00-doc-rules.md) |
| 核对界面与截图来源 | [图像索引](assets/README.md) |

软件包内另附[简明说明](../tools/lumapier-windows/README.md)。管理 API、权限规则、信令与中继部署由[服务端仓库](https://github.com/xjfyt/lumapier-server)维护。

## 二、来源与历史

- [RustDesk 基线与官方便携程序](07-inspired/projects/rustdesk.md)记录源码、运行版本和上游入口。
- [CrossDesk 体验参考](07-inspired/projects/crossdesk.md)说明请求耗时的含义和适用范围。
- 原版的[贡献指南](CONTRIBUTING-ZH.md)、[行为准则](CODE_OF_CONDUCT.md)与[安全说明](SECURITY.md)保留用于查阅上游流程。光渡客户端问题请在[本仓提交](https://github.com/xjfyt/lumapier/issues)，请先移除个人资料、设备标识和完整配置。

[返回项目首页](../README.md)
