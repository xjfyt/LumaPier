# LumaPier 移动端 v0.1.4-beta.1

> **状态** — CURRENT · 移动端预发行版，仅供授权测试<br>
> **对应代码** — [构建源码 886c79f6142d](https://github.com/xjfyt/LumaPier/commit/886c79f6142d13bf6c74201b66a4013891e49021) · [移动构建](https://github.com/xjfyt/LumaPier/actions/runs/52488603075) · [独立验收](https://github.com/xjfyt/LumaPier/actions/runs/52496331020)<br>
> **维护提示** — 调整测试签名、包名或配套版本时复核安装和权限说明。<br>
> **最后验证** — 2026-12-29（构建及离线验收，未做真机双向远控）

## 一、先了解安装限制

配套使用 [LumaPierServer v0.1.4](https://github.com/xjfyt/LumaPierServer/releases/tag/v0.1.4) 和 [Windows 桌面版 v0.1.4](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4)。本版本使用 1.5.5 引擎，构建号 74。

- Android APK 采用构建机测试签名，适合独立测试设备。签名和已有应用不一致时可能无法覆盖安装，请先保留原应用数据。请勿为了安装测试包停用设备安全策略。
- iOS 提供未签名的真机开发包，需具备相应签名和部署条件，无法直接安装。iOS 仅支持发起连接。
- 构建及系统模拟器检查不覆盖真实手机的系统授权、复杂无线网络、实际副屏驱动和持续功耗。

## 二、选择安装包

| 平台 | 下载 |
|---|---|
| Android 大多数现代手机 | [arm64 APK](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4-beta.1/LumaPier-android-arm64-886c79f6142d.apk) |
| Android 32 位 ARM | [armv7 APK](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4-beta.1/LumaPier-android-armv7-886c79f6142d.apk) |
| Android x86_64 | [x64 APK](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4-beta.1/LumaPier-android-x64-886c79f6142d.apk) |
| 不确定 Android 架构 | [通用 APK](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4-beta.1/LumaPier-android-universal-886c79f6142d.apk) |
| iOS arm64 开发验证 | [未签名 IPA](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4-beta.1/LumaPier-ios-arm64-unsigned-886c79f6142d.ipa) |

下载后请用 [SHA256SUMS](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4-beta.1/SHA256SUMS) 中的同名条目校验文件。源码版本与工作流来源见 [BUILDINFO.json](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4-beta.1/BUILDINFO.json)。

## 三、从手机连接电脑

1. 在「我的设备」或「远程协助」点「连接电脑」，登录与 Windows 相同的 HTTPS 站点和账号。进入「我的电脑」，按名称或设备号搜索。点电脑名称或封面可选「观看」「操作」「副屏」。点卡片上的「操作」会直接请求控制。每次请求都由电脑确认。
2. 获得操作权限后，双指轻点可右击。「屏幕触控」在两指中点右击，「触控板」在当前指针处右击。双指捏合可缩放。收起工具栏后可将把手拖至另一侧。键盘含显示桌面、任务视图和组合键提示。
3. 直连协商期间的预览只读，无法直连时可回退至站点中转，请使用可信站点。若意外断线后出现「重新邀请」，可核对设备后再次请求，电脑需重新确认。
4. 「副屏」只显示电脑选定的独立扩展屏。它不接收输入，也不会改为显示主屏。新建虚拟副屏需要电脑已启用 RustDeskIddDriver，应用不会自动安装驱动。

## 四、从 Windows 连接 Android

1. 手机登录后退出搜索，在「我的电脑」选「允许电脑连接」。等待时可点「复制 ID」，并保持接听页可见。
2. 在同账号 Windows 的「开始协助」中输入手机的十位编号，选「仅观看」或「请求控制」。手机核对电脑身份并确认邀请。
3. 两种方式都要求通知可用，并需确认系统屏幕共享。控制另需 Android 7 及以上、整屏共享和在系统无障碍设置中启用 LumaPier Input。若切到设置导致接听结束，请返回接听页重新接听，再从电脑重新邀请。可随时通过通知停止共享。

[操作与权限说明](https://github.com/xjfyt/LumaPier/blob/v0.1.4-beta.1/docs/10-developer-api/01-client.md) · [返回文档中心](https://github.com/xjfyt/LumaPier/blob/v0.1.4-beta.1/docs/README.md)
