# TailRemote 的远控链路与实测边界

> **状态** — CURRENT · v2.4.0 源码与公开反馈对照<br>
> **对应代码** — [TailRemote 主机端](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/windows/host/rtc/Session.cpp) · [LumaPier 反馈调度](../../../desktop-gpui/src/live/host/rate/feedback.rs)<br>
> **维护提示** — 变更候选地址、编解码、码率控制或复验方法时复核来源版本。<br>
> **最后验证** — 2026-12-22（本地源码与 GitHub API，未运行 TailRemote 会话）

## 一、版本和性能口径

本地克隆从 `fcf3144` 快进 107 个提交至 [`f35f252`](https://github.com/LewisOrton/tailremote/commit/f35f2523b973c085f096e1505306072e11428e99)。核对了 [v2.4.0 附件](https://github.com/LewisOrton/tailremote/releases/tag/v2.4.0)、最近的 Issues 和[全部公开 PR](https://github.com/LewisOrton/tailremote/pulls?q=is%3Apr)。查询时 PR 列表为空。

- Windows 安装文件为 557,536 字节，macOS arm64 磁盘镜像为 595,077 字节。TailRemote 以浏览器作为主控，安装包体积衡量的是主机端分发成本，与远控时每秒的流量分开计算。
- [TailRTC 基准](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/tailrtc/README.md)在 M3 Pro 上通过本机 UDP 代理测量，干净链路的 1440p HEVC 短测约 120 fps。在 80 ms 往返、3% 丢包的 1440p H.264 场景，作者报告约 38 至 41 fps、12.5 Mbps。两项编码、网络和目标帧率均不同。用户截图中的同档清晰度属于主观体验。

## 二、借鉴的路径

1. [目标码率回调](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/windows/host/rtc/Session.cpp#L127)在会话上限内设置编码目标。[带宽估算](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/tailrtc/src/bwe.c)使用队列延迟、丢包和接收反馈。LumaPier 在已有 QUIC 和 WSS 上比较已入队字节、对端实收速率和解码积压，按连续窗口调节采集间隔。此方法没有 WebRTC 的逐包反馈，无法复现其拥塞控制。
2. [Windows 编码器筛选](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/windows/host/media/EncoderSelection.cpp)与[编码路径](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/windows/host/media/Encoder.cpp)提示要按实际输出时延选择硬件。LumaPier 已有[本机硬件回环](../../../desktop-gpui/tools/mf-probe/README.md)，当前发行版仍传 JPEG。本地开发版已将 [H.264](../../../desktop-gpui/src/live/avc.rs) 接入会话，增加双端协商、关键帧校验和队列溢出回退。直接丢弃一个依赖帧可能导致后续画面无法解码。
3. [macOS 采集](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/macos/Sources/TailRemote/Media/MediaCapture.swift)和[视频提交](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/macos/Sources/TailRemote/Media/TailRTCBackend+Video.swift)利用 ScreenCaptureKit 与 VideoToolbox。现有 macOS 端按需转换最新有效画面，仍需在 Mac 上验证编码延迟、掉帧和静止补画。
4. [Tailscale 地址空间](https://tailscale.com/docs/concepts/tailscale-ip-addresses)与运营商共享地址范围重叠。LumaPier 同时核对接口与系统路由，保留私网路径。经 Tailscale 传输时依然可能使用 [DERP](https://tailscale.com/docs/reference/troubleshooting/network-configuration/derp-routing)。根据[隧道 MTU](https://tailscale.com/docs/reference/troubleshooting/network-configuration/tcp-connection-two-devices)，该路径将 QUIC 载荷保持在 1200 字节。

## 三、从反馈到验证

| 公开讨论 | 对项目的启示及验收 |
| --- | --- |
| [#110 Wi-Fi 短时抖动](https://github.com/LewisOrton/tailremote/issues/110) | 比较连续采样窗口，避免因单次抖动立刻降档。复验持续拥堵后恢复速度。 |
| [#112 Windows 编码积压和空闲开销](https://github.com/LewisOrton/tailremote/issues/112) | 只有最后一次采集仍对应已确认底图才延长静止刷新间隔。单次鼠标移动后即使丢帧，也要保留短间隔补画。 |
| [#232 公司慢网卡顿](https://github.com/LewisOrton/tailremote/issues/232) | 记录具体路径、往返时间、帧率和码率。缺乏后续数据，不能认定问题已解决。 |
| [#241 Safari 收到帧但未解码](https://github.com/LewisOrton/tailremote/issues/241) | 将接收与解码分开计数。解码停止、链路拥堵和静止画面需要分开判断。此处未复现 Safari 故障。 |
| [#222 电视浏览器画面降级](https://github.com/LewisOrton/tailremote/issues/222) | 原屏、档位上限、实收尺寸和解码能力要分别记录，不能只看配置项。 |

## 四、缺帧后恢复连续画面

TailRemote 在 [会话回调](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/windows/host/rtc/Session.cpp#L114)和[媒体路径](https://github.com/LewisOrton/tailremote/blob/f35f2523b973c085f096e1505306072e11428e99/windows/host/rtc/RtcMedia.cpp#L369)传递关键帧请求。对照 [PLI](https://www.rfc-editor.org/rfc/rfc4585#section-6.3.1) 的参考画面丢失反馈，以及 [RDP 的帧确认与队列深度](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/0241e258-77ef-4a58-b426-5039ed6296ce)，LumaPier 按解码端实际缺帧和排队情况触发恢复，沿用现有 WSS 控制通道。这里未实现 RTCP 或 RDP 协议。

Windows 编码线程使用 [Media Foundation 强制关键帧](https://learn.microsoft.com/en-us/windows/win32/medfound/codecapi-avencvideoforcekeyframe)，检查实际输出。遇到驱动拒绝或忽略请求时重建编码器。收端确认新关键帧可解码后才结束本次恢复。

[实际复验范围](../../08-progress/04-current.md) · [会话协议](../../10-developer-api/01-client.md) · [返回文档中心](../../README.md)
