# WebRTC 的 Windows 采集回退与带宽反馈

> **状态** — CURRENT · Windows 桌面采集与网络反馈源码对照<br>
> **对应代码** — [WebRTC 采集器选择](https://webrtc.googlesource.com/src/+/ccd2657c295109ca57287e9a76ffd0a64aaf8762/modules/desktop_capture/screen_capturer_win.cc#42) · [LumaPier 主屏采集](../../../desktop-gpui/src/live/windows.rs)<br>
> **维护提示** — 调整 Windows 采集回退、静止补画、中转带宽反馈或复验方法时复核。<br>
> **最后验证** — 2026-12-26（核对 WebRTC 源码和微软接口文档，未运行 WebRTC 会话）

## 一、首帧成功后还要确认画面继续更新

WebRTC 在允许使用 DirectX 且当前环境支持时，优先使用 DirectX 采集，并保留 GDI 回退。[初始化检查](https://webrtc.googlesource.com/src/+/ccd2657c295109ca57287e9a76ffd0a64aaf8762/modules/desktop_capture/win/dxgi_duplicator_controller.cc#553)记录了一种非控制台会话现象。DXGI 可能只交付最初几帧就停止更新，接口也不报错。该版本在这类会话首次采集时检查能否取得 5 帧，并给这轮检查设置了 500 毫秒的超时条件。

这个现象不能推断到所有 RDP 会话。微软的 [AcquireNextFrame 说明](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-acquirenextframe)指出，超时可以仅表示本轮没有新画面，鼠标位置或形状变化也可能单独触发一次成功返回。判断桌面本身有没有变化，还要看[帧信息](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/ns-dxgi1_2-dxgi_outdupl_frame_info)中的 `LastPresentTime` 和 `AccumulatedFrames`。

## 二、LumaPier 的复验条件

- **持续滚动后停止，再次滚动。** 在被控端页面标出滚动序号。核对主控能否跟上新序号，停止后能否读清末屏。静止时没有新帧属于正常情况。
- **保持背景不动，只移动鼠标。** 核对光标是否可见、是否重复。若 GDI 刚采到了不同的桌面，后续单独的鼠标更新不能把旧背景带回来。
- **静止时主动请求刷新。** [采集调度](../../../desktop-gpui/src/live/host.rs)要能在切换画质或请求关键帧后取得有效画面。若遇到[桌面访问被拒绝或会话已断开](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutput1-duplicateoutput)，应停止采集并报告错误，禁止切换到其他桌面或继续发送缓存画面。

## 三、发送量和交付量分开观察

WebRTC 的 [AIMD 速率控制](https://webrtc.googlesource.com/src/+/6f46e4acc5e185228927300f6862501c544503bc/modules/remote_bitrate_estimator/aimd_rate_control.cc#266)区分保持、提速和降速。吞吐估计参与限制目标码率，过载后的调整还要考虑链路容量估计。只统计送进本地套接字的字节会漏掉接收端读到画面之前的积压。

LumaPier 在[中转视频边界](../../../desktop-gpui/src/live/transport/route/transit.rs)利用现有探测消息观察相对等待时间，另用[定期反馈](../../../desktop-gpui/src/live/host/rate/feedback.rs)核对实收字节、帧数和解码进度。这套测量没有 WebRTC 的逐包反馈，结果会受反向路径和线程调度影响。静止时字节少也可能是没有变化，不能据此判定需要降速。

复验时在测试中转站只限制一个方向，比较突降后多久降低发送量、最差一秒里有几次有效变化、解除限制后还需多久恢复交互。额外用只有回程延迟、只有解码停顿、只有局部小更新的样本检查误判。见[双机限速记录](../../08-progress/07-desktop-lab.md)。

[返回文档中心](../../README.md)
