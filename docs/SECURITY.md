# LumaPier 安全问题报告指南

> **状态** — CURRENT · 现行客户端报告入口<br>
> **维护提示** — 调整报告渠道、仓库职责或引用的上游版本时，核对本页及文档中心。<br>
> **最后验证** — 2026-12-13

## 一、确认受影响的项目

| 涉及的部分 | 应联系的项目 |
|---|---|
| LumaPier Windows 启动器、配置导入、诊断或本仓分发包 | [LumaPier 客户端仓库](https://github.com/xjfyt/lumapier)的维护者 |
| LumaPier 管理台、管理接口、设备权限或服务端部署 | [LumaPier 服务端仓库](https://github.com/xjfyt/lumapier-server)的维护者 |
| RustDesk 官方原版程序或上游源码 | 请查阅本页第三节，按 RustDesk 上游当前公布的渠道报告 |

如果无法判断属于哪个项目，先联系所用软件包的维护者，说明产品名和版本即可。

## 二、联系 LumaPier 维护者

1. 打开[本仓库的安全页面](https://github.com/xjfyt/lumapier/security)。若页面提供「报告漏洞」入口，可按 [GitHub 私下报告说明](https://docs.github.com/zh/code-security/security-advisories/guidance-on-reporting-and-writing-information-about-vulnerabilities/privately-reporting-a-security-vulnerability)提交。此功能由仓库单独配置，以页面实际显示为准。
2. 若没有私下报告入口，可在[公开问题区](https://github.com/xjfyt/lumapier/issues)只询问维护者如何私下联系。等待对方提供合适的渠道后，再说明具体影响。请勿在公开问题、拉取请求、评论或附件中披露敏感细节。
3. 在已确认的私下渠道中，说明受影响的组件、发行标签、系统版本、预期行为和实际影响。需要引用诊断信息时，先核对内容并移除个人与设备资料。不要发送密码、令牌、私钥、完整配置串或未处理的截图和日志。

## 三、RustDesk 上游说明

[本仓所用基线的英文原文](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/docs/SECURITY.md)说明 RustDesk 团队重视项目安全，鼓励用户负责任地报告发现的问题。该版本列出的上游邮箱是 [info@rustdesk.com](mailto:info@rustdesk.com)，并说明当时没有漏洞赏金计划。该邮箱和计划只适用于上游项目。

报告 RustDesk 原版问题前，请核对 [RustDesk 当前安全页面](https://github.com/rustdesk/rustdesk/security)。LumaPier 相关问题请按第二节联系本仓维护者。

[返回文档中心](README.md)
