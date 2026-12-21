# LumaPier 客户端

[下载预发布版](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.11) · [首次使用](docs/02-getting-started/01-download.md) · [文档中心](docs/README.md) · [服务端和管理台](https://github.com/xjfyt/LumaPierServer) · [开源许可](LICENCE)

LumaPier 是基于 RustDesk 的开源远程桌面项目。Windows 新版原生客户端将常用设备、协助和设置放到左侧导航栏。选择设备后可进入桌面、传输文件或使用观看模式。

**Windows 推荐下载中文安装 EXE**　[普通 x64 电脑](https://github.com/xjfyt/LumaPier/releases/download/v0.1.0-beta.11/LumaPier-windows-x64-installers-39539b3d6318.exe) · [ARM64 电脑](https://github.com/xjfyt/LumaPier/releases/download/v0.1.0-beta.11/LumaPier-windows-arm64-installers-39539b3d6318.exe) · [其他平台与校验文件](docs/08-progress/06-beta11.md)

[核对摘要](docs/02-getting-started/01-download.md)后双击 EXE，按中文向导安装。EXE 和 MSI 只需选一个。便携版自选站点请先导出服务器配置，安装后解锁并导入。安装版以系统服务的配置为准。

[beta.10](docs/08-progress/05-beta10.md) 的 EXE 仍是便携程序。下图是配合官方 RustDesk 1.5.5 使用的独立 Windows 中文启动器。新版原生界面和安装方式仅适用于相应源码构建。

![LumaPier Windows 启动器，左侧选择服务器配置，右侧可打开桌面、网页或管理台](docs/assets/windows-launcher.png)

## 一、选择下载包

Windows x64 如需中文接入工具和官方签名运行时，可选 `LumaPier-Windows-x64.zip`。已安装 RustDesk 的用户也可以[导入服务器配置](docs/README-ZH.md)，无需重复安装。

| 需要 | 在 [`v0.1.0-beta.11` 预发布页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.11)查找 |
|---|---|
| Windows 原生客户端 | 安装版选含 `-installers-` 的 EXE 或 MSI。便携版选带提交号的 ZIP |
| Windows 中文启动器和官方 RustDesk 1.5.5 x64 | `LumaPier-Windows-x64.zip` 和 `LumaPier-Windows-x64.zip.sha256` |
| macOS 或 Linux 原生客户端 | 文件名含系统名、架构和 12 位提交号，按[系统选包说明](docs/02-getting-started/01-download.md)选择 |
| Android 客户端 | 不确定设备架构时，优先选文件名含 `android-universal` 的 APK |
| iOS 开发检查 | 文件名含 `ios-arm64-unsigned` 的 IPA，未签名，无法直接装到真机 |

附件以版本页实际列出的文件为准。选中平台后，按[下载与校验步骤](docs/02-getting-started/01-download.md)核对 `SHA256SUMS` 和 `BUILDINFO.json`。如果暂未提供所需附件，可查看 [Windows 启动器构建](https://github.com/xjfyt/LumaPier/actions/workflows/lumapier-windows.yml)或[多平台源码构建](https://github.com/xjfyt/LumaPier/actions/workflows/lumapier-source.yml)。

`v0.1.0-beta.11` 是这批发行文件的标签。启动器单独版本为 `0.1.0`，随附的官方 RustDesk 为 `1.5.5`。官方发布者签名只覆盖原始便携程序。LumaPier 启动器和重新打包的 ZIP 没有 LumaPier 发布者签名。校验摘要可以核对文件内容，仍需确认下载来源。

## 二、首次接入自建服务器

### 1、新版原生客户端

先在「设置 › 网络 › ID/中继服务器」核对站点。若构建已预设站点且首次启动时没有已有配置，可直接核对四项参数。否则按[接入步骤](docs/02-getting-started/01-download.md)填写。在「设置 › 账户」选择站点提供的登录方式。打开「开始协助」可以输入对方 ID，已有设备可从「我的设备」选择。

### 2、独立 Windows 启动器

1. 完整解压带启动器的 ZIP，保留 `LumaPier.exe` 与 `runtime/` 的相对位置。以普通用户双击 `LumaPier.exe`。
2. 打开管理员提供的 JSON 或 TXT 文件，也可以点击「粘贴配置串」或手动填写。通过可信渠道核对 ID 服务器、API 根地址和公钥。
3. 点击「检测 API」查看服务状态和耗时。若需协助，可在「查看诊断」中先核对报告，再自行复制或保存。
4. 选择「启动 RustDesk」并确认，或用「网页连接」在浏览器中登录。网页连接要求使用 HTTPS 或本机回环地址。管理账户和设备时选择「打开管理台」。

默认模式通过 `--no-server` 打开桌面程序，用于从本机发起连接。此时底部可能显示「未就绪」，登录与地址簿仍可单独使用。需要接收协助时，请完全退出原版，再勾选「同时注册本机为可连接设备」并确认启动。只接受本人确认的连接请求。

已安装 RustDesk 时，请先保存原配置，选择「复制配置串」，在原版「设置 › 网络 › ID/中继服务器」中导入。配置串可以还原，请勿贴到公开问题、日志或发行包中。更多操作请看[中文使用指南](docs/README-ZH.md)和[服务端部署指南](https://github.com/xjfyt/LumaPierServer/blob/main/docs/02-getting-started/02-offline.md)。

## 三、构建与验证

### 1、Windows 启动器

在装有 PowerShell 7.2 或更高版本及 .NET Framework 4.8 编译器的 Windows x64 电脑上，从仓库根目录执行。

```powershell
pwsh -NoProfile -STA -File ./tools/lumapier-windows/build.ps1 -Test
pwsh -NoProfile -STA -File ./tools/lumapier-windows/build.ps1 -Package
```

第一条命令离线构建和测试启动器。第二条还会获取或复用 [RustDesk 官方 1.5.5 便携程序](https://github.com/rustdesk/rustdesk/releases/tag/1.5.5)，核对 SHA-256 和 Authenticode 签名，在 `target/lumapierBuild/` 生成 ZIP 与校验文件。分发包仅包含启动器、原版运行文件、简明说明和许可。详见[构建与验证](docs/06-build/01-windows.md)。

### 2、各平台原生客户端

[多平台构建流程](docs/06-build/02-source.md)从指定提交编译 Rust 和 Flutter。Windows、macOS、Linux、Android 和 iOS 的产物类型、签名范围与可用性不同。请按[验证记录](docs/08-progress/01-changelog.md)确认实际覆盖范围。桌面窗口、模拟器安装和真实设备会话各自单独验证。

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
> **最后验证** — 2026-12-21

