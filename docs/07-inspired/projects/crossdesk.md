# CrossDesk 体验参考

> **状态** — CURRENT · 现行交互参考<br>
> **对应代码** — [健康检查](../../../tools/lumapier-windows/ApiHealth.cs)、[窗口反馈](../../../tools/lumapier-windows/Window.cs)<br>
> **维护提示** — 引入新的网络指标或调整测量口径时，分别记录数据来源和用户可见含义。<br>
> **最后验证** — 2026-12-13

## 一、借鉴范围

参考 CrossDesk [58378cca5 的连接延迟统计](https://github.com/kunkundi/crossdesk/blob/58378cca5629abb7dc884df5827bc9ddecab321c/apps/desktop/src/gui/runtime/connection_latency.h)及[窗口展示](https://github.com/kunkundi/crossdesk/blob/58378cca5629abb7dc884df5827bc9ddecab321c/apps/desktop/src/gui/ui/stream_window.slint)。其运行时从传输层接收往返时间样本，并在界面显示时进行平滑处理。

## 二、LumaPier 实现

用户点击 LumaPier 的「检测 API」后，启动器向当前管理入口请求一次 `/health`，确认管理服务与数据库状态并显示本次请求的毫秒数。该数值包括请求建立和服务处理时间。点击「查看诊断」可核对这次请求的结果，无需再次访问服务器。

这一版没有引入 CrossDesk 的连接协议、网络栈、媒体编解码或持续采样。API 响应时间不能用于判断桌面视频延迟、直连成功率或中继质量。

[返回文档中心](../../README.md)
