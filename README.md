# LumaPier 客户端

[桌面版 v0.1.4](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4) · [桌面使用与构建](desktop-gpui/README.md) · [移动端 v0.1.4-beta.1](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4-beta.1) · [服务端和管理台](https://github.com/xjfyt/LumaPierServer) · [文档中心](docs/README.md) · [开源许可](LICENCE)

LumaPier 是基于 RustDesk 的开源远程桌面项目。桌面应用使用独立的 Rust 工作区。登录后可查看本人设备、收藏常用设备或发起协助。

## 一、运行桌面客户端

从 [v0.1.4 发行页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4)下载桌面版和 [SHA256SUMS](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4/SHA256SUMS)。Windows x64 可选[中文安装向导](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4/LumaPierSetup.exe)、MSI 或免安装 ZIP。Apple 芯片 Mac 和 Linux x86_64 的包名及校验方法见[下载与升级说明](docs/02-getting-started/01-download.md)。

**升级顺序**　先结束会话，由管理员备份站点、确认可恢复，再升级至 [LumaPierServer v0.1.4](https://github.com/xjfyt/LumaPierServer/releases/tag/v0.1.4)。完全退出主控和被控端的旧程序，两端都换用桌面版 v0.1.4。Windows 默认关闭到托盘，需右键托盘图标选择「退出」。

从源码运行时，从仓库根目录进入桌面工作区，使用该目录指定的 Rust 工具链。

```shell
cd desktop-gpui
cargo run --locked
```

Windows、macOS 和 Linux 使用[同一条桌面构建流程](.github/workflows/lumapier-gpui.yml)，构建时无需 Flutter SDK。系统依赖、打包命令和验证方式见[桌面说明](desktop-gpui/README.md)。CI 生成的试用包与公开发行版分开管理。

## 二、登录与连接

核对站点地址，通过账号密码或站点提供的浏览器授权方式登录。若构建未预填站点，请输入可信的 HTTPS 服务根地址。发布者可通过 [`LUMAPIER_PUBLIC_PROFILE`](docs/10-developer-api/01-client.md) 编入公开接入信息，请勿填写账户、令牌或私钥。

两台电脑登录同一账号后，在「全部设备」找到另一台在线电脑，点击「进入桌面」或「观看」。若要协助其他账号，在「开始协助」复制本机 ID 或输入对方 ID。

选中自己的 Windows 或 Mac 电脑，在「快速启动」点「添加」。首次由目标电脑勾选要分享的应用，之后可搜索、多选并保存到当前设备页。点击快捷项会先进入远程桌面，再请求打开应用。

**从 v0.1.3 升级后**

| 场景 | v0.1.4 的变化 |
| --- | --- |
| 查找设备 | 在「全部设备」或「收藏设备」按 Ctrl+F，Mac 按 ⌘F，输入名称或分段编号。Esc 退出搜索后恢复原来的分组 |
| 再次协助 | 在「开始协助」选常用设备回填 ID，核对后再选模式。「最近打开」可按上次模式发起新请求 |
| 远控中 | 在顶栏暂停控制，全屏时可从底栏恢复。右下角网络状态可收起或关闭 |
| 传文件 | 在队列里查看已送达的字节数、平均速度和预计剩余时间 |

同账号连接优先尝试直连，失败时可经站点中转。适用条件见[桌面使用说明](desktop-gpui/README.md)和[本版升级说明](docs/08-progress/10-release-014.md)。[Windows 双机记录](docs/08-progress/07-desktop-lab.md)与[已知问题](docs/08-progress/09-known-issues.md)保留各轮的测试环境。

Windows 和 macOS 默认开启「在此电脑保持登录」。从 v0.1.1 升级后需先登录一次。配套服务端支持的桌面专用会话会自动续期，连续 30 天未使用需重新登录。通过管理台网页确认的登录仍受原到期时间限制。

Windows 和 macOS 可接受协助，Linux 可发起连接。三者都可收发文件。Mac 作为被控端时，进入「设置 → 安全 → Mac 权限」分别检查屏幕共享和键鼠控制。详见[登录方式、系统权限和连接排查](desktop-gpui/README.md)。

## 三、移动端与历史版本

从[移动端发行页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4-beta.1)下载对应架构的测试包。不清楚 Android 架构时可选[通用 APK](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4-beta.1/LumaPier-android-universal-886c79f6142d.apk)。安装与接听步骤见[移动端说明](docs/08-progress/11-beta1.md)。

配套移动版可请求观看、操作同账号的 Windows 电脑，或作为只读副屏。Android 主动开启接听后，也可以由 Windows 请求观看或控制手机。每次请求都需要对端同意。详见[手机连接与授权](docs/10-developer-api/01-client.md)。

[移动构建](.github/workflows/lumapier-source.yml)生成使用临时测试签名的 Android APK 和未签名的 iOS IPA，后者无法直接安装到真机。请按[构建与验收指南](docs/06-build/02-source.md)核对来源与摘要。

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
