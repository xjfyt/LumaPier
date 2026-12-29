# LumaPier 客户端文档中心

> **状态** — CURRENT · 桌面客户端、移动端与历史版本<br>
> **维护提示** — 新增、迁移或停用编号文档时，同步更新本索引。<br>
> **最后验证** — 2026-12-29（桌面正式版与移动端预发行版分别记录）

**本版常用操作**　[桌面端](../desktop-gpui/README.md)可从最近记录按原模式连接，在「开始协助」选常用设备回填 ID。手机在「我的电脑」搜索名称或编号，点设备名称可选观看、操作或只读副屏。收起工具栏后可将把手拖到另一侧，连接中断后符合条件的设备可手动重新邀请。Windows 可邀请主动接听的 Android。详见[操作步骤和选路条件](10-developer-api/01-client.md)与[本轮验证](08-progress/01-changelog.md)。手机功能需要配套的移动端预发行版。

**在电脑间连接**　请先升级服务端，再将参与连接的电脑都升级到桌面版 v0.1.4。按[下载指南](02-getting-started/01-download.md)选包。登录同一站点和账号后，查看「我的设备」或在「开始协助」复制本机 ID。保持登录、设备工具、控制中心、系统权限及故障排查见[桌面使用说明](../desktop-gpui/README.md)。

**桌面 v0.1.4**　参阅[版本说明](08-progress/10-release-014.md)、[上版说明](08-progress/08-release-013.md)与[已知问题和规避办法](08-progress/09-known-issues.md)。局域网和 Tailscale 选路、接收反馈、区域更新、滚动复用及视频恢复见[会话协议与回退规则](10-developer-api/01-client.md)。[回归记录](08-progress/04-current.md)保留各阶段的测试条件和本版公开附件的核验结果。

**[移动端 v0.1.4-beta.1](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4-beta.1)**　[安装与操作说明](08-progress/11-beta1.md)列出四份 Android 测试包和未签名的 iOS 开发包，说明手机和 Windows 互连所需的授权。

## 一、按需要阅读

请按设备系统选择安装包，历史版本与验证范围独立列出。

| 需要 | 入口 |
|---|---|
| 第一次下载、选择系统版本、启动和卸载 | [从下载到第一次打开](02-getting-started/01-download.md) |
| 切换服务器、使用独立启动器或导入已有客户端 | [中文使用指南](README-ZH.md) |
| 确认 Windows 要求与当前支持范围 | [Windows 运行说明](11-hosts/01-windows/01-overview.md) |
| 准备 JSON、配置串或检查接口 | [客户端接入约定](10-developer-api/01-client.md) |
| 编译 Windows 启动器、测试和核验原版分发包 | [Windows 构建和验证](06-build/01-windows.md) |
| 下载原生客户端、核对源码提交和查看离线启动结果 | [多平台源码构建](06-build/02-source.md) |
| 核对当前源码、Windows 启动器和候选版本的检查范围 | [本轮变更与回归范围](08-progress/04-current.md) |
| 排查同网中转、1080p 滚动卡顿、缩放模糊或断线后无法关闭 | [Windows 双机实测与复验步骤](08-progress/07-desktop-lab.md) |
| 查阅已发布版本的历史验证与影响范围 | [客户端变更记录](08-progress/01-changelog.md) · [历史回归范围](08-progress/02-regression.md) |
| 历史预发行版与校验 | [beta.11 版本说明](08-progress/06-beta11.md) · [历史 beta.10](08-progress/05-beta10.md) · [历史 beta.9](08-progress/03-beta9.md) |
| 维护代码与文档 | [开发约定](../AGENTS.md) · [文档规则](00-doc-rules.md) |
| 区分 LumaPier 与 RustDesk 上游的安全报告渠道 | [安全问题报告指南](SECURITY.md) |
| 核对界面与截图来源 | [图像索引](assets/README.md) |

软件包内另附[简明说明](../tools/lumapier-windows/README.md)。管理 API、权限规则、信令与中继部署由[服务端仓库](https://github.com/xjfyt/LumaPierServer)维护。

## 二、来源与历史

- [RustDesk 基线与官方便携程序](07-inspired/projects/rustdesk.md)记录源码、运行版本、上游入口与画质控制参考。
- [OpenRemote](07-inspired/projects/open-remote.md)记录桌面与手机交互、双向协助和副屏和弱网关键帧预算的参考范围。
- [Windows 硬件编码离线验证](../desktop-gpui/tools/mf-probe/README.md)记录合成画面、硬件编解码边界和码率实测。
- [TailRemote 会话码率](07-inspired/projects/tailremote.md)与 [KuKu Remote 网络配置](07-inspired/projects/kuku-remote.md)分别记录传输反馈和按路径设置带宽的源码参考。
- [ICE 候选配对](07-inspired/projects/ice.md)与 [Tailscale 路径判断](07-inspired/projects/tailscale.md)说明跨子网握手与中转位置的区别。
- [Sunshine 采集节奏](07-inspired/projects/sunshine.md)与 [WebRTC 采集回退和带宽反馈](07-inspired/projects/webrtc.md)说明 Windows 桌面读回、光标、停更复查和中转积压。
- [AnyDesk 显示设置](07-inspired/projects/anydesk.md)与 [ToDesk 文字色度和运动帧率](07-inspired/projects/todesk.md)说明怎样分别核对显示比例、压缩和网络路径。
- [UU 远程的画质控制与连接读数](07-inspired/projects/uu-remote.md)对照设置值和实际传输指标，区分正常静态补画与会话内视频停用。
- [Moonlight 的帧节奏与窗口缩放](07-inspired/projects/moonlight.md)和 [Parsec 的文字清晰度与延迟读数](07-inspired/projects/parsec.md)对照小字发虚和滚动不顺时的诊断方法。
- [RDP 图形更新](07-inspired/projects/rdp.md)说明底图确认、垂直位移复用和补画边界。
- [CrossDesk 体验参考](07-inspired/projects/crossdesk.md)说明请求耗时的含义和适用范围。
- RustDesk 上游的[中文贡献指南](CONTRIBUTING-ZH.md)和[中文行为准则](CODE_OF_CONDUCT-ZH.md)保留原项目的流程与联系方式。LumaPier 的一般问题请在[本仓提交](https://github.com/xjfyt/LumaPier/issues)，请先移除个人资料、设备标识和完整配置。安全问题请按[报告指南](SECURITY.md)私下沟通。

## 三、反馈与贡献

1. LumaPier 客户端故障按[问题模板](../.github/ISSUE_TEMPLATE/bug_report.yaml)说明版本、架构、复现步骤和预期结果。涉及用户组、权限、管理台、镜像或恢复时，请到[服务端仓库](https://github.com/xjfyt/LumaPierServer/issues)反馈。
2. 提交改动前核对[客户端开发约定](../AGENTS.md)，在[拉取请求模板](../.github/pull_request_template.md)中列出修改原因、验证结果、回归范围和文档变更。
3. `docs/README-*` 的其他语言版本与上游的[贡献说明](CONTRIBUTING.md)、[行为准则](CODE_OF_CONDUCT.md)保存 RustDesk 原项目资料。下载 LumaPier、查找本仓服务地址和获取支持请使用本页及[LumaPier 中文指南](README-ZH.md)。

[返回项目首页](../README.md)
