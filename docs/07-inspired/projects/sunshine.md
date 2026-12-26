# Sunshine 的 Windows 采集节奏与显存读回

> **状态** — CURRENT · Windows 采集源码对照与 LumaPier 实验边界<br>
> **对应代码** — [Sunshine 采集循环](https://github.com/SunshineStream/Sunshine/blob/1e72aee6bc1e0fe601ee4ae7495c9d1cd1c0a06b/src/platform/windows/display_base.cpp#L265-L338) · [LumaPier 采集调度](../../../desktop-gpui/src/live/host.rs)<br>
> **维护提示** — 更换采集方式、帧率控制或显存读回策略时复核。<br>
> **最后验证** — 2026-12-26（核对 Sunshine 源码，未运行 Sunshine 会话）

## 一、从目标时刻安排下一帧

Sunshine 用一组连续帧的起始时刻、帧号和帧率计算下一帧的目标时刻。到点后立即查看有没有新画面。如果已错过目标时刻，就结束这一组，重新等待画面并建立计时起点。这样可以避免每次唤醒稍晚几毫秒，后续各帧的目标时刻也跟着逐次推迟。

LumaPier 的采集线程还要处理键鼠事件。调度时要保留输入唤醒和[带宽限制](../../../desktop-gpui/src/live/host/rate.rs)，采集耗时超出一帧时避免连续补采过期画面。以 30 帧每秒为例，每帧约有 33.3 毫秒。若获取一张桌面图就超过这个时间，仅缩短线程等待仍无法达到目标帧率。

## 二、分开测量获取画面和读回像素

Sunshine 的 [Windows 内存采集路径](https://github.com/SunshineStream/Sunshine/blob/1e72aee6bc1e0fe601ee4ae7495c9d1cd1c0a06b/src/platform/windows/display_ram.cpp#L244-L387)分别判断桌面内容和鼠标是否变化。桌面内容变化时才把纹理复制到可供 CPU 读取的暂存纹理，尺寸或格式变化时重新初始化。它在读取像素后再合成单独显示的光标。

微软说明 [CopyResource](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-copyresource) 可以异步提交。[Map](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-id3d11devicecontext-map) 使用 `D3D11_MAP_FLAG_DO_NOT_WAIT` 时，GPU 未完成复制会返回 `DXGI_ERROR_WAS_STILL_DRAWING`。拿到桌面纹理时，CPU 还可能读不到像素。

LumaPier 在双机 RDP 桌面上试验过给读回预留 5 毫秒，仍频繁转用 GDI 采集。复验时应分别记录 DXGI 成功出图、没有新画面、读回超时和 GDI 出图的次数，再对照主控窗口相邻画面间隔。这个试验仅反映当次环境，不能据此设定所有显卡的等待上限。

[返回文档中心](../../README.md)
