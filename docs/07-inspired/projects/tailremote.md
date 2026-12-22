# TailRemote 的会话码率调节

> **状态** — CURRENT · Windows 主机端源码对照<br>
> **对应代码** — [TailRemote 会话](https://github.com/LewisOrton/tailremote/blob/fcf31442351744d04ca732b5cd0fa0e9da79eb20/windows/host/rtc/Session.cpp) · [LumaPier 采集调度](../../../desktop-gpui/src/live/host/rate.rs)<br>
> **维护提示** — 变更带宽目标、码率回调或编码方式时，核对来源提交和适用范围。<br>
> **最后验证** — 2026-12-22（本地源码，未运行 TailRemote）

## 一、带宽估算与用户上限

在提交 `fcf314423` 的 `windows/host/rtc/Session.cpp` 中，`Session::onTargetBitrateCb` 接收传输层给出的目标码率，根据会话上限约束目标，再通知视频编码端。初始码率可以根据画面尺寸与帧率估算。[会话测试](https://github.com/LewisOrton/tailremote/blob/fcf31442351744d04ca732b5cd0fa0e9da79eb20/windows/tests/test_session_bitrate.cpp)覆盖了启动、收到传输反馈及运行中修改上限。

## 二、在 LumaPier 中如何验证

切换目标时应尽快采用新值，避免旧档位积累的等待拖慢后续画面。LumaPier 本地开发版按已入队的视频消息大小调度下一次采集。直连自动档不额外限速，中转自动档按分辨率和帧率估算预算。手动档同时作用于两条路径，短时仍可能突发。

本轮没有接入 TailRemote 的传输层码率反馈或视频编码器。请按[小规模复验步骤](../../08-progress/04-current.md)分别观察操作响应、实收码率与实际帧率。两个项目的默认参数、媒体格式和网络路径不同，源码对照不能给出相对性能结论。

[返回文档中心](../../README.md)
