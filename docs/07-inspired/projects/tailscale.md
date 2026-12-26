# Tailscale 的多网卡选路与路径判断

> **状态** — CURRENT · 上游源码与桌面开发版路径显示对照<br>
> **对应代码** — [网卡与候选地址](../../../desktop-gpui/src/live/lan/candidates.rs) · [连接顺序](../../../desktop-gpui/src/live/lan/race.rs) · [控制中心](../../../desktop-gpui/src/live/screen/panel.rs)<br>
> **维护提示** — 网卡识别、候选上限、路径名称或 Tailscale 连接类型变化时复核。<br>
> **最后验证** — 2026-12-26（源码与官方说明，未实测 Tailscale 会话）

## 一、上游怎样比较多条路径

Tailscale 提交 `b3c6c817` 的 [LocalAddresses](https://github.com/tailscale/tailscale/blob/b3c6c81757947c70eb17104a2c5403dfbf3580a5/net/netmon/state.go#L59-L143) 会跳过停用的网卡，并将环回和链路本地地址分开处理。连接时，客户端对已知对端的[多个地址限频探测](https://github.com/tailscale/tailscale/blob/b3c6c81757947c70eb17104a2c5403dfbf3580a5/wgengine/magicsock/endpoint.go#L1427-L1467)，再结合[路径类型与往返时间](https://github.com/tailscale/tailscale/blob/b3c6c81757947c70eb17104a2c5403dfbf3580a5/wgengine/magicsock/endpoint.go#L2109-L2164)比较可用路径。

## 二、LumaPier 如何保留可用候选

桌面开发版先给网卡排序，再限制候选数量，避免同一网络的多个地址占满四个位置。双方协商支持 Tailscale 后，如果有合格的 Tailscale 网卡，客户端为它保留一个位置。普通私网地址和 Tailscale 地址同时可用时，普通私网先尝试。被控端选定已通过认证的连接后，本次协商结束。

运营商共享地址和 Tailscale 地址可能重叠。客户端会检查网卡特征、排除保留地址，并在配对时复核系统选择的源地址。仅凭某个 IPv4 地址属于共享地址范围，无法确认本机已接入对端的 Tailscale 网络。

## 三、如何核对中转位置

「控制中心」显示「Tailscale」时，LumaPier 通过 Tailscale 地址传送画面。要判断底层是否直连，在会话传输期间按[官方连接类型说明](https://tailscale.com/docs/reference/connection-types)核对 `tailscale status` 中对应设备的状态。`direct` 表示直连，`relay` 表示 DERP 中继，`peer-relay` 表示由另一台设备中继。复验记录只需保留连接类型和同一时段的性能指标。

当控制中心显示「服务器中转」时，画面经 LumaPier 站点转发。此时先在「更多」查看本次[会话的回退原因](../../../desktop-gpui/src/live/transport/route.rs)。跨账号协助按授权规则始终使用站点中转。

[会话协议](../../10-developer-api/01-client.md) · [返回文档中心](../../README.md)
