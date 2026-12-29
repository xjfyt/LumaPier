# OpenRemote 的设备界面、会话操作与发送预算

> **状态** — CURRENT · 桌面 v0.1.4 与移动端 v0.1.4-beta.1 源码对照<br>
> **对应代码** — [桌面样式](../../../desktop-gpui/src/ui.rs) · [手机导航](../../../flutter/lib/mobile/pages/home_page.dart) · [关键帧实验](../../../desktop-gpui/src/live/avc/motion/idr.rs)<br>
> **维护提示** — 更换参考版本、修改页面布局、观看权限或编码器切换条件时复核。<br>
> **最后验证** — 2026-12-29（本地源码，未运行 OpenRemote）

## 一、参考版本和范围

核对 [OpenRemote 0.5.0+125](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/pubspec.yaml)（提交 `cde297effcdcad1f51556e9c8cffcb93df3fd3d2`）。[NOTICE](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/NOTICE) 标明原创部分采用 GPL-3.0-only 并附署名条款，第三方材料另有许可。本次只参考布局、操作反馈和发送预算思路，沿用 LumaPier 的图标、封面和传输协议，未引入对方源码或素材。

## 二、界面与会话改造

| OpenRemote 参考 | 2026-12-29 客户端改动与差异 |
| --- | --- |
| [色板与间距](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/packages/openremote_ui/lib/src/foundation/tokens.dart)、[设备封面](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/packages/openremote_ui/lib/src/components/device.dart#L83)、[设置页签](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/dialogs/settings_dialog.dart#L65) | GPUI 使用浅色色板。[桌面封面](../../../desktop-gpui/src/detail/cover.rs)按内宽取 16∶6.6，连接操作覆盖整张可用封面。[设置](../../../desktop-gpui/src/settings.rs)最大宽度 620 个逻辑像素，页签与滚动正文分开。 |
| [协助编号编辑](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/assist.dart#L665) | 参考端按三组三位显示。[本机与远端协助](../../../desktop-gpui/src/workspace/assist.rs)保留十位 ID，按 3–3–4 分组。粘贴后检查编号，由用户选择观看或控制。 |
| [连接恢复提示](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/session/reconnect.dart#L210) | [连接状态](../../../desktop-gpui/src/live/connection.rs)区分等待确认、选路和首图。断线后自动恢复在线登记，符合条件的本人设备可手动重拨，原会话授权不自动恢复。 |
| [全屏入口](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/session/floating_ball.dart)、[传输摘要](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/file_transfer/transfer_status_bar.dart#L143) | [全屏把手](../../../desktop-gpui/src/live/screen/handle.rs)可拖至窗口边缘。[文件面板](../../../desktop-gpui/src/transfer/panel.rs)区分队列总进度与当前文件的速度和剩余时间估计，仍逐个文件确认。 |
| [手机导航](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/shell.dart#L458)、[会话面板](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/phone_session_panels.dart) | 支持发起连接时，手机提供「我的设备」「远程协助」「我的」。[原有会话操作](../../../flutter/lib/mobile/widgets/session_controls.dart)与[新版电脑连接](../../../flutter/lib/mobile/desktop_viewer/desktop_viewer_page.dart)分开，后者根据实际权限显示手势、快捷键、暂停和结束操作，横屏时将工具移到侧边。 |

Android、iOS 的[连接服务](../../../flutter/lib/mobile/desktop_viewer/desktop_viewer_service.dart)单独登录，同账号设备之间通过 WSS 协商本次授权，优先尝试私网直连。Android 反向共享须主动接听。Windows 的[副屏选择](../../../desktop-gpui/src/second_display.rs)独立于主屏控制，采集和断开后清理均由本端完成。流程与平台边界见[移动远控约定](../../10-developer-api/01-client.md)与[服务端接口约定](https://github.com/xjfyt/LumaPierServer/blob/main/docs/10-developer-api/01-contract.md)。

### 1、从查找设备到断线后的下一步

| 操作 | 参考的页面 | LumaPier 的交互和约束 |
| --- | --- | --- |
| 在多台电脑间查找 | [设备列表](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/device_list.dart) | [手机目录](../../../flutter/lib/mobile/desktop_viewer/viewer_directory.dart)沿用分组和多列思路，按可用宽度为每张卡预留操作空间。搜索时临时展开匹配项，退出后还原分组 |
| 再次协助 | [手机协助](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/phone_assist.dart)、[最近记录](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/assist_recents.dart) | 桌面端[常用设备](../../../desktop-gpui/src/workspace/assist.rs)只回填编号。[最近打开](../../../desktop-gpui/src/recent.rs)用独立按钮按原模式发起请求，点击名称仍看详情。发起前重新核对记录 |
| 减少遮挡 | [会话工具条](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/session/session_toolbar.dart)、[控制中心](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/session/control_center.dart) | [桌面工具条](../../../desktop-gpui/src/live/screen/toolbar.rs)增加暂停、恢复和网络状态收起。检查关闭浮层后的连续点击，防止第二次点击落入远端 |
| 腾出触控区 | [手机会话画布](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/phone_session_stage.dart)、[按键面板](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/phone_keys.dart) | 手机工具栏可收起并拖至两侧。组合键显示实际键位，工具栏与画布同时按下时取消未完成的远端点击 |
| 断开后恢复 | [手机重连](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/phone_session.dart#L257) | 由用户点击重新邀请，先刷新本人目录，再按原模式发送新邀请。保留对端本次确认，离开前台即取消待处理的重邀 |
| 在电脑上打开右键菜单 | [双指抬起处理](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/phone_session_input.dart#L802) | [触控实现](../../../flutter/lib/mobile/desktop_viewer/viewer_touch.dart)在最后一指抬起时判定。直接触控取两指中点，触控板使用原指针。移动超限、长按、第三指、取消及操作权限变化均放弃本次右击 |

桌面端把手机目录的临时展开行为带到[全部与收藏列表](../../../desktop-gpui/src/directory.rs)，支持 Ctrl+F 或 ⌘F。搜索只改变当前筛选结果。清空后恢复用户原来的分组，设备的数字名称仍按原文本匹配。手机接听页仅在等待邀请时提供「复制 ID」，收到邀请后突出显示对方身份。

### 2、尚未采用的操作方式

| 参考功能 | 当前边界与后续验证 |
|---|---|
| [配对过的局域网设备](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/device_list.dart#L40) | 目前站点负责身份、邀请与撤权，直连只改变数据路径。离线配对涉及独立的身份和撤销机制，需要验证设备移交、取消配对和断网后的授权行为 |
| [原生多点触摸](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/phone_session_input.dart#L794) | 现有手机手势对应鼠标操作和本地缩放。原生触摸需单独协商能力，验证旋转、窗口缩放、取消及系统触点释放，避免同一手势同时作用于两端 |
| [外设与手柄](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/apps/openremote/lib/pages/phone_session_panels.dart#L145) | 目前手机操作覆盖触控、触控板和键盘。引入手柄前应在实际设备核对按键映射、摇杆死区和断连后复位。当前包不提供这项功能 |

## 三、弱网实验与验证边界

OpenRemote 的[发送器](https://github.com/pepedd864/open-remote/blob/cde297effcdcad1f51556e9c8cffcb93df3fd3d2/internal/agent/sender_pacer.go#L367)按速率和时限估算可发送字节，为恢复画面单独分配预算。LumaPier 的[后台提速实验](../../../desktop-gpui/src/live/avc/motion.rs)默认关闭。仅在 Windows 测试构建、自动画质与带宽、中转且旧编码器仍能输出时，`guard` 可根据近期交付速度推迟切换到首张关键帧过大的候选编码器。首帧和缺帧修复沿用原路径。

[离线复算与复验方法](../../08-progress/07-desktop-lab.md)区分历史限速记录与新策略测试。新策略的双机弱网收益、真机双向远控与虚拟屏插拔和跨平台同条件像素对齐仍待验证。

[返回文档中心](../../README.md)
