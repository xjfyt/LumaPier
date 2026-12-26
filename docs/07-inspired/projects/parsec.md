# Parsec 的文字清晰度与延迟读数

> **状态** — CURRENT · Parsec 公开说明与 LumaPier 编码、显示行为对照<br>
> **对应代码** — [JPEG 色度采样](../../../desktop-gpui/src/live/host/encoder.rs) · [Windows H.264 编码](../../../desktop-gpui/src/live/avc/encode.cpp) · [连接信息](../../../desktop-gpui/src/live/screen/panel.rs)<br>
> **维护提示** — 变更分辨率、色度采样或延迟测量方式时复核。<br>
> **最后验证** — 2026-12-26（核对 Parsec 官方帮助和本仓源码，未运行 Parsec 会话）

## 一、桌面、传输和窗口尺寸

按 Parsec 的[分辨率说明](https://support.parsec.app/hc/en-us/articles/32361400566804-Changing-the-Resolution-of-the-Video-Stream)，视频尺寸跟随被采集的显示器。设备所有者连接 Windows 主机时，可尝试让主机切换到客户端分辨率。

LumaPier 的画面高度设置限制传输尺寸，保留对方的桌面设置。小字模糊时先对照「原屏」和「实收画面」，再看「显示缩放」。若发送前已缩小画面，主控切换到 1:1 也只能原样显示实收像素。

## 二、彩色字边与 4:4:4

Parsec [默认使用 4:2:0](https://support.parsec.app/hc/en-us/articles/32381568346644-Hardware-and-Software-Compatibility)。Teams 和 Warp 可选 4:4:4，保留完整色度分辨率，有助于显示彩色文字。Windows 主机须支持 H.265 4:4:4 硬件编码，客户端缺少硬件解码能力时可能改用 CPU。

LumaPier 在 JPEG 质量值达到 85、含彩色像素且满足[细节更新条件](../../../desktop-gpui/src/live/host/encoder/updates.rs)时才尝试 4:4:4，超出字节预算会回退到 4:2:0。Windows 硬件 H.264 路径使用 [NV12](https://learn.microsoft.com/en-us/windows/win32/medfound/recommended-8-bit-yuv-formats-for-video-rendering#nv12)，色度采样为 4:2:0。

## 三、静止帧率和操作延迟

Parsec 的[统计说明](https://support.parsec.app/hc/en-us/articles/32381603663636-Stream-Overlay-Stats-and-Logging)区分发送帧率、编码、解码和网络往返时间。默认静止时可停发画面，开启恒定帧率后行为会改变。[官方排查指南](https://support.parsec.app/hc/en-us/articles/32381352822804-Troubleshooting-Lag-Latency-and-Quality-Issues)提醒，垂直同步可能改善帧节奏，也可能增加等待。

LumaPier 在[画面静止时](../../../desktop-gpui/src/live/host.rs)会减少重复发送，仍可能补发修复画面。应在持续滚动时对照接收、解码和窗口预绘帧率。往返时间和最近一帧解码耗时没有覆盖输入处理、采集、编码和屏幕显示，不能相加得到端到端延迟。

[返回文档中心](../../README.md)
