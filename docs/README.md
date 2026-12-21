# LumaPier 客户端文档中心

> **状态** — CURRENT · 现行 Windows 接入工具和多平台源码构建<br>
> **维护提示** — 新增、迁移或停用编号文档时，同步更新本索引。<br>
> **最后验证** — 2026-12-21

LumaPier 保留 RustDesk 原仓历史。Windows 新版原生客户端使用中文安装向导和 LumaPier 服务名。独立接入工具继续随附官方 RustDesk 1.5.5 x64。两种程序的选包、登录和启动方式不同，详见[本轮变更与回归范围](08-progress/04-current.md)。

## 一、按需要阅读

新版安装向导、设备首页、单点登录与二步验证见[原生客户端使用步骤](02-getting-started/01-download.md)。请按 [beta.11 版本说明](08-progress/06-beta11.md)选择系统和架构，核对[预发布页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.11)实际附件。Windows 用户推荐下载中文安装 EXE。Windows x64 用户如需中文接入工具，可选择 `LumaPier-Windows-x64.zip`，同时下载同名校验文件。其他平台按系统和架构选包，核对 `SHA256SUMS` 与 `BUILDINFO.json`。暂缺附件时，可使用下表中的构建入口。

| 需要 | 入口 |
|---|---|
| 第一次下载、选择系统版本、启动和卸载 | [从下载到第一次打开](02-getting-started/01-download.md) |
| 切换服务器、使用独立启动器或导入已有客户端 | [中文使用指南](README-ZH.md) |
| 确认 Windows 要求与当前支持范围 | [Windows 运行说明](11-hosts/01-windows/01-overview.md) |
| 准备 JSON、配置串或检查接口 | [客户端接入约定](10-developer-api/01-client.md) |
| 编译 Windows 启动器、测试和核验原版分发包 | [Windows 构建和验证](06-build/01-windows.md) |
| 下载原生客户端、核对源码提交和查看离线启动结果 | [多平台源码构建](06-build/02-source.md) |
| 核对当前源码、Windows 启动器和候选版本的检查范围 | [本轮变更与回归范围](08-progress/04-current.md) |
| 查阅已发布版本的历史验证与影响范围 | [客户端变更记录](08-progress/01-changelog.md) · [历史回归范围](08-progress/02-regression.md) |
| 预发行版与校验 | [beta.11 版本说明](08-progress/06-beta11.md) · [历史 beta.10](08-progress/05-beta10.md) · [历史 beta.9](08-progress/03-beta9.md) |
| 维护代码与文档 | [开发约定](../AGENTS.md) · [文档规则](00-doc-rules.md) |
| 区分 LumaPier 与 RustDesk 上游的安全报告渠道 | [安全问题报告指南](SECURITY.md) |
| 核对界面与截图来源 | [图像索引](assets/README.md) |

软件包内另附[简明说明](../tools/lumapier-windows/README.md)。管理 API、权限规则、信令与中继部署由[服务端仓库](https://github.com/xjfyt/LumaPierServer)维护。

## 二、来源与历史

- [RustDesk 基线与官方便携程序](07-inspired/projects/rustdesk.md)记录源码、运行版本和上游入口。
- [CrossDesk 体验参考](07-inspired/projects/crossdesk.md)说明请求耗时的含义和适用范围。
- RustDesk 上游的[中文贡献指南](CONTRIBUTING-ZH.md)和[中文行为准则](CODE_OF_CONDUCT-ZH.md)保留原项目的流程与联系方式。LumaPier 的一般问题请在[本仓提交](https://github.com/xjfyt/LumaPier/issues)，请先移除个人资料、设备标识和完整配置。安全问题请按[报告指南](SECURITY.md)私下沟通。

## 三、反馈与贡献

1. LumaPier 客户端故障按[问题模板](../.github/ISSUE_TEMPLATE/bug_report.yaml)说明版本、架构、复现步骤和预期结果。涉及用户组、权限、管理台、镜像或恢复时，请到[服务端仓库](https://github.com/xjfyt/LumaPierServer/issues)反馈。
2. 提交改动前核对[客户端开发约定](../AGENTS.md)，在[拉取请求模板](../.github/pull_request_template.md)中列出修改原因、验证结果、回归范围和文档变更。
3. `docs/README-*` 的其他语言版本与上游的[贡献说明](CONTRIBUTING.md)、[行为准则](CODE_OF_CONDUCT.md)保存 RustDesk 原项目资料。下载 LumaPier、查找本仓服务地址和获取支持请使用本页及[LumaPier 中文指南](README-ZH.md)。

[返回项目首页](../README.md)
