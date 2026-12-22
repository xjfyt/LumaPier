# LumaPier 客户端

[下载桌面版 v0.1.3](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.3) · [桌面端构建](desktop-gpui/README.md) · [移动端构建与验收](docs/06-build/02-source.md) · [服务端和管理台](https://github.com/xjfyt/LumaPierServer) · [文档中心](docs/README.md) · [开源许可](LICENCE)

LumaPier 是基于 RustDesk 的开源远程桌面项目。桌面应用使用独立的 Rust 工作区。登录后可查看本人设备、收藏常用设备或发起协助。

## 一、运行桌面客户端

Windows x64 使用 `LumaPierSetup.exe` 安装。Mac 和 Linux 用户请按[下载与升级说明](docs/02-getting-started/01-download.md)选择对应架构的安装文件。

从源码运行时，从仓库根目录进入桌面工作区，使用该目录指定的 Rust 工具链。

```shell
cd desktop-gpui
cargo run --locked
```

Windows、macOS 和 Linux 使用[同一条桌面构建流程](.github/workflows/lumapier-gpui.yml)，构建时无需 Flutter SDK。系统依赖、打包命令和验证方式见[桌面说明](desktop-gpui/README.md)。CI 生成的试用包与公开发行版分开管理。

## 二、登录与连接

核对站点地址，通过账号密码或站点提供的浏览器授权方式登录。若构建未预填站点，请输入可信的 HTTPS 服务根地址。发布者可通过 [`LUMAPIER_PUBLIC_PROFILE`](docs/10-developer-api/01-client.md) 编入公开接入信息，请勿填写账户、令牌或私钥。

请将主控和被控电脑都升级至 v0.1.3。站点已支持桌面协议 v2 时，无需为这次画质调整升级 LumaPierServer。登录同一账号后，在「我的设备」选中另一台在线电脑，点击「进入桌面」或「观看模式」。若要协助其他账号，在「开始协助」复制本机 ID 或输入对方 ID。

选中自己的 Windows 或 Mac 电脑，在「快速启动」点「添加」。首次由目标电脑勾选要分享的应用，之后可搜索、多选并保存到当前设备页。点击快捷项会先进入远程桌面，再请求打开应用。

传文件前请先断开桌面，在「文件传输」中核对文件和接收设备。一次最多选择 32 个文件，每个最多 64 MiB，接收方逐个选择保存位置。若发送失败，可重选同名文件并确认重试，也可以跳过失败项。详见[设备工具说明](desktop-gpui/README.md)。

同账号设备在同一私有 IPv4 子网时优先尝试加密直连，无法直连时经站点中转。会话内打开「控制中心」可查看连接路径、延迟、帧率和码率，调节传输分辨率、画质及帧率上限。调节传输画质至少需要两端均为 v0.1.2 且站点支持桌面协议 v2。若仍只有 1600 × 900，请先按[升级说明](docs/02-getting-started/01-download.md)核对两端实际运行的版本。

**v0.1.3 控制中心**　点「1080p 清晰」即可将传输上限设为 1080p、画质设为清晰、帧率上限设为 30 FPS，并关闭网络自适应。两端升级后可对照原屏与实收尺寸。主控按设备记住画质，也可暂停键鼠控制。旧协议连接可点「预设下次画质」，升级并重新连接后生效。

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
> **最后验证** — 2026-12-22（桌面版 v0.1.3 源码核对）

