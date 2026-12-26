# LumaPier 客户端

[桌面版 v0.1.3](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.3) · [桌面使用与构建](desktop-gpui/README.md) · [移动端构建与验收](docs/06-build/02-source.md) · [服务端和管理台](https://github.com/xjfyt/LumaPierServer) · [文档中心](docs/README.md) · [开源许可](LICENCE)

LumaPier 是基于 RustDesk 的开源远程桌面项目。桌面应用使用独立的 Rust 工作区。登录后可查看本人设备、收藏常用设备或发起协助。

## 一、运行桌面客户端

从 [v0.1.3 发行页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.3)下载桌面版和 `SHA256SUMS`。Windows x64 可选[中文安装向导](https://github.com/xjfyt/LumaPier/releases/download/v0.1.3/LumaPierSetup.exe)、MSI 或免安装 ZIP。Apple 芯片 Mac 和 Linux x86_64 的包名及校验方法见[下载与升级说明](docs/02-getting-started/01-download.md)。

**升级顺序**　先结束会话并备份站点，再由管理员升级 [LumaPierServer](https://github.com/xjfyt/LumaPierServer) 至 v0.1.3。完全退出主控和被控端的旧程序，两端都换用 v0.1.3。Windows 默认关闭到托盘，需右键托盘图标选择「退出」。开发包也可能显示 0.1.3，请按发行页的 `SHA256SUMS` 核对下载文件。

从源码运行时，从仓库根目录进入桌面工作区，使用该目录指定的 Rust 工具链。

```shell
cd desktop-gpui
cargo run --locked
```

Windows、macOS 和 Linux 使用[同一条桌面构建流程](.github/workflows/lumapier-gpui.yml)，构建时无需 Flutter SDK。系统依赖、打包命令和验证方式见[桌面说明](desktop-gpui/README.md)。CI 生成的试用包与公开发行版分开管理。

## 二、登录与连接

核对站点地址，通过账号密码或站点提供的浏览器授权方式登录。若构建未预填站点，请输入可信的 HTTPS 服务根地址。发布者可通过 [`LUMAPIER_PUBLIC_PROFILE`](docs/10-developer-api/01-client.md) 编入公开接入信息，请勿填写账户、令牌或私钥。

两台电脑登录同一账号后，在「我的设备」选中另一台在线电脑，点击「进入桌面」或「观看模式」。若要协助其他账号，在「开始协助」复制本机 ID 或输入对方 ID。

选中自己的 Windows 或 Mac 电脑，在「快速启动」点「添加」。首次由目标电脑勾选要分享的应用，之后可搜索、多选并保存到当前设备页。点击快捷项会先进入远程桌面，再请求打开应用。

**从 v0.1.2 升级后**

| 场景 | v0.1.3 的变化 |
| --- | --- |
| 同账号连接 | 优先尝试同一子网。双方私网 IPv4 地址前 16 位相同且子网互通时，还会双向尝试跨子网直连。双方和站点均支持时可尝试 Tailscale。直连失败时经站点中转 |
| 调画质 | 在「控制中心」分别选分辨率、画质、帧率和带宽，按设备保存。可核对对方屏幕、当前画面和显示缩放，也能暂停键鼠控制 |
| Windows 远控 | 改进桌面采集、运动画面 H.264 编解码和静态文字显示。断线后退出会话全屏。菜单「更多」可分别查看接收、解码和窗口预绘帧率 |
| 同账号传文件 | 先结束桌面会话。一次可选 1 至 32 个非空普通文件，每个最多 64 MiB，接收方逐个确认。失败时可手动重试或跳过 |

新传输功能取决于两端和站点共同支持的协议。见[桌面使用说明](desktop-gpui/README.md)、[Windows 双机实测](docs/08-progress/07-desktop-lab.md)和[已知问题](docs/08-progress/09-known-issues.md)。

Windows 和 macOS 默认开启「在此电脑保持登录」。从 v0.1.1 升级后需先登录一次。配套服务端支持的桌面专用会话会自动续期，连续 30 天未使用需重新登录。通过管理台网页确认的登录仍受原到期时间限制。

Windows 和 macOS 可接受协助，Linux 可发起连接。三者都可收发文件。Mac 作为被控端时，进入「设置 → 安全 → Mac 权限」分别检查屏幕共享和键鼠控制。详见[登录方式、系统权限和连接排查](desktop-gpui/README.md)。

## 三、移动端与历史版本

[移动构建](.github/workflows/lumapier-source.yml)独立生成 Android 测试 APK 和 iOS 未签名 IPA，当前仍使用 Flutter。iOS 真机安装需要签名。请按[构建与验收指南](docs/06-build/02-source.md)核对来源与摘要。

从 [beta.11 历史发行记录](docs/08-progress/06-beta11.md)可核对旧版桌面安装包与兼容启动器。新桌面构建已停止生成旧版 Flutter 桌面包。更改构建入口不会卸载旧版、清除已有设置或更新已发布的附件。

## 四、项目来源与许可

### 1、LumaPier 仓库

本仓保留 RustDesk 源码和历史。[LumaPier 启动器](tools/lumapier-windows/README.md)是独立的 Windows 工具，保留上游签名检查、官方更新信任和原有 Rust、Flutter 引擎。[CrossDesk](docs/07-inspired/projects/crossdesk.md)的连接反馈启发了接入前的管理服务耗时显示。

请仅管理已获授权的设备。保留上游版权声明，遵守 [GNU AGPL v3 许可](LICENCE)。参与开发前请阅读[开发约定](AGENTS.md)。[提交一般问题](https://github.com/xjfyt/LumaPier/issues)前先移除账户、设备标识和完整配置。涉及安全问题时，按[报告指南](docs/SECURITY.md)私下联系。

### 2、RustDesk 上游资料

[RustDesk 源码基线](https://github.com/rustdesk/rustdesk/tree/f8c0e7424c33d368f6ebae2a379c55099064316f) · [原始项目说明](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md) ·
<a name="raw-steps-to-build"></a>[构建步骤](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md#raw-steps-to-build) ·
<a name="how-to-build-with-docker"></a>[使用 Docker 构建](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md#how-to-build-with-docker) ·
<a name="file-structure"></a>[源码结构](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md#file-structure) ·
<a name="snapshot"></a><a name="screenshots"></a>[原版截图](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md#screenshots)

> **状态** — CURRENT · 现行客户端说明<br>
> **维护提示** — 发布版本、平台支持、启动方式或签名范围变化时同步更新首页和下载指南。<br>
> **最后验证** — 2026-12-26（v0.1.3 源码、打包流程和 Windows 双机实测范围）

