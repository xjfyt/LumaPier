# KuKu Remote 的网络路径与本地带宽设置

> **状态** — CURRENT · 本地网络配置源码对照<br>
> **对应代码** — [KuKu Remote 网络配置](https://github.com/kukuvm/kuku-remote/blob/4a2235c7bf7da6474f70aadbadd67217b1da3714/crate/src/net_profile.rs) · [LumaPier 画质偏好](../../../desktop-gpui/src/live/preferences.rs)<br>
> **维护提示** — 网络路径、保存范围或协商规则变化时，重新核对两端的生效条件。<br>
> **最后验证** — 2026-12-26（本地源码，未运行 KuKu Remote）

## 一、不同路径的带宽设置

提交 `4a2235c7b` 的 `crate/src/net_profile.rs` 使用 `LocalNetworkProfileOverride` 分别保存局域网、广域网点对点和中转路径的自动码率上限。`apply_local_override` 对本地设置检查范围，再将已指定的值应用于网络配置副本。文件中的单元测试包含边界和本地保存场景。

## 二、LumaPier 的实现范围

本地开发版按站点、账号和目标设备保存一个视频带宽目标。自动档下局域网直连无需额外限速，Tailscale 和服务器中转根据接收反馈调节预算。手动目标在三条路径上沿用。同账号设备可以尝试受限的跨子网私网路径和双方协商的 Tailscale 路径。本轮没有增加公网点对点路径、三套独立上限或云端策略同步。

复验时先在测试设备甲设置带宽，再切到乙并返回甲，确认两者偏好独立。与不支持多区域协商的端点连接时，检查主控只发送对方可识别的画质字段。具体约定见[客户端协议](../../10-developer-api/01-client.md)。

[返回文档中心](../../README.md)
