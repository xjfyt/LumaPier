# RDP 图形更新与滚动复用

> **状态** — CURRENT · 协议对照与本地实现<br>
> **对应代码** — [位移检测](../../../desktop-gpui/src/live/host/encoder/scroll.rs) · [底图重建](../../../desktop-gpui/src/live/transport/regions.rs)<br>
> **维护提示** — 调整底图生命周期、位移检测或残差编码时同步复验。<br>
> **最后验证** — 2026-12-22（公开协议与本地离线回归）

## 一、帧确认与位图复制

微软的 [RDP 图形帧确认](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/0241e258-77ef-4a58-b426-5039ed6296ce)携带帧编号和处理队列信息。[位图复制指令](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-rdpegfx/0b19d058-fff0-43e5-8671-8c4186d60529)允许在图形表面之间或同一表面内复用矩形内容。

LumaPier 只确认完整底图的编号。每一条局部更新都能从该底图独立还原，发送队列因此可以舍弃过时的局部帧。这里使用[项目自有会话消息](../../10-developer-api/01-client.md)，没有接入 RDP 服务或复用其线协议。

## 二、哪些画面受益

文档滚动时，发送端比较多处连续扫描行，找到可能的垂直偏移，再逐行检查复用后仍不同的区域。主控从已确认的底图复制矩形，再补上新露出的文字、固定栏和光标差异。单独一处匹配不能决定画面内容。

连续长滚动超出底图可复用范围、缩放产生重采样或全屏视频时，可能退回普通图块或完整 JPEG。应用需要分别观察静止、局部输入、滚动和视频的表现。见[滚动复验和限制](../../08-progress/04-current.md)。

[返回文档中心](../../README.md)
