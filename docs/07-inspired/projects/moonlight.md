# Moonlight 的帧节奏与窗口缩放

> **状态** — CURRENT · Moonlight Qt 源码对照与 LumaPier 统计口径<br>
> **对应代码** — [Moonlight 帧调度](https://github.com/moonlight-stream/moonlight-qt/blob/f36f2c671d82c29e26283870eeb883ae8cdd4371/app/streaming/video/ffmpeg-renderers/pacer/pacer.cpp#L300-L345) · [LumaPier 窗口预绘](../../../desktop-gpui/src/live/screen/prepaint.rs)<br>
> **维护提示** — 改动解码队列、显示缩放或帧率统计时复核。<br>
> **最后验证** — 2026-12-26（核对 Moonlight Qt 提交 f36f2c6、官方说明和本仓源码，未运行 Moonlight 会话）

## 一、滚动卡顿时看帧间隔

Moonlight Qt 在 Windows 上启用帧调度并取得垂直同步信号后，按刷新节奏送帧。视频帧率上限不低于刷新率时，[同步队列](https://github.com/moonlight-stream/moonlight-qt/blob/f36f2c671d82c29e26283870eeb883ae8cdd4371/app/streaming/video/ffmpeg-renderers/pacer/pacer.cpp#L236-L297)参考最近约半秒的队列长度。短暂积压时可多留两帧，持续积压时丢弃较早的已解码画面。

LumaPier 的[接收端](../../../desktop-gpui/src/live/transport/route.rs)为界面保留最新一张待取的解码图。持续滚动时，即使接收帧率相同，画面也可能成批到达。判断流畅度还要看相邻新画面的间隔和最长停顿。

## 二、小字先看实际缩放

Moonlight 根据 [DPI 和可用区域](https://github.com/moonlight-stream/moonlight-qt/blob/f36f2c671d82c29e26283870eeb883ae8cdd4371/app/streaming/session.cpp#L1429-L1467)计算窗口大小，空间不足时可等比缩小。[4:4:4 协商](https://github.com/moonlight-stream/moonlight-qt/blob/f36f2c671d82c29e26283870eeb883ae8cdd4371/app/streaming/session.cpp#L1172-L1207)另行检查两端能力。该版本的 [D3D11VA 解码器](https://github.com/moonlight-stream/moonlight-qt/blob/f36f2c671d82c29e26283870eeb883ae8cdd4371/app/streaming/video/ffmpeg-renderers/d3d11va.cpp#L1399-L1413)明确拒绝 H.264 High 4:4:4。

以 LumaPier [自适应窗口](../../../desktop-gpui/src/live/screen.rs)为例，实收 1920 × 1080，若可用区域为 1920 × 1040 个物理像素，显示缩放约为 96.3%。切到「实际大小」按实收像素逐点查看，再判断彩色字边是否仍然模糊。

## 三、预绘与渲染的计数时点

Moonlight [分列接收、解码和渲染帧率](https://github.com/moonlight-stream/moonlight-qt/blob/f36f2c671d82c29e26283870eeb883ae8cdd4371/app/streaming/video/ffmpeg.cpp#L914-L968)，[渲染调用返回后](https://github.com/moonlight-stream/moonlight-qt/blob/f36f2c671d82c29e26283870eeb883ae8cdd4371/app/streaming/video/ffmpeg-renderers/pacer/pacer.cpp#L379-L391)才增加渲染计数，排队和渲染分别计时。

LumaPier 的「窗口预绘」统计最近一秒进入可见窗口预绘的新图像，同一张图重绘不重复计数。该读数早于系统合成，不能代表屏幕实际呈现帧率。[Moonlight 官方说明](https://github.com/moonlight-stream/moonlight-docs/wiki/Frequently-Asked-Questions/ff7a6277073aa7eae2e14f1231f24837b6977221#what-do-the-numbers-mean-in-the-on-screen-connection-statistics)也指出，完整的输入到显示延迟还涉及输入设备、系统合成和显示器，需要外部测量。

[返回文档中心](../../README.md)
