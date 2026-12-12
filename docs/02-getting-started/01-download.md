# 从下载到第一次打开光渡客户端

> **状态** — CURRENT · 适用于普通用户试用和管理员选包<br>
> **对应代码** — [Windows 接入工具](../../tools/lumapier-windows/README.md) · [源码构建](../../.github/workflows/lumapier-source.yml) · [制品验收](../../.github/workflows/lumapier-verify.yml)<br>
> **维护提示** — 下载入口、包名、签名、安装行为或平台验证范围变化时更新本页。<br>
> **最后验证** — 2026-12-13

**用普通 Windows x64 电脑接入光渡，先选带中文启动器的 `LumaPier-Launcher-Windows-x64`。** 已安装 RustDesk 的用户可直接按[已有客户端接入步骤](../README-ZH.md)导入服务器配置，无需重复安装。其他平台的源码构建包保留 RustDesk 名称、界面和应用标识。

## 一、选择适合设备的包

| 设备 | 怎样看架构 | 在 GitHub 的 Artifacts 中选什么 |
|---|---|---|
| Windows | 「设置 > 系统 > 关于」中的系统类型，区分 x64 与 ARM64 | 带光渡启动器选 `LumaPier-Launcher-Windows-x64`。测试原生客户端选 `LumaPier-windows-x64` 或 `LumaPier-windows-arm64`。需要单文件 EXE 或 MSI 时选同名加 `-installers` 的条目 |
| Mac | 「关于本机」显示 Apple 芯片选 ARM64，显示 Intel 选 x64 | `LumaPier-macos-arm64` 或 `LumaPier-macos-x64`，内含 DMG 和 ZIP |
| Linux | 终端运行 `uname -m`，`x86_64` 对应 x64，`aarch64` 对应 ARM64 | `LumaPier-linux-x64` 或 `LumaPier-linux-arm64`。想单文件试用就选同名加 `-appimage` 的条目 |
| Android | 不确定处理器类型时先选通用包 | `LumaPier-android-universal`，也可按设备选择 `-arm64`、`-armv7` 或 `-x64` 结尾的专用 APK |
| iPhone 或 iPad | 普通用户请向管理员索取已签名的测试版本或 TestFlight 邀请 | `LumaPier-ios-arm64-unsigned` 供开发者检查，无法直接安装到设备 |

## 二、下载并核对文件

1. 登录有仓库读取权限的 GitHub 账号。带启动器的包从 [LumaPier Windows](https://github.com/xjfyt/lumapier/actions/workflows/lumapier-windows.yml) 下载，其余平台从 [LumaPier source builds](https://github.com/xjfyt/lumapier/actions/workflows/lumapier-source.yml) 下载。旧版启动器的外层包名没有 `Launcher`，请按工作流区分。
2. 打开管理员指定的 `master` 构建，确认提交与目标作业已通过。在运行页的 **Artifacts** 区点击上表的包名。找不到下载按钮时检查[登录和读取权限](https://docs.github.com/zh/actions/how-tos/manage-workflow-runs/download-workflow-artifacts)。制品通常只保留 14 天，过期后应选新的已验证构建。
3. 解开 GitHub 下载的外层 ZIP。带启动器的包里还有一个 ZIP 和 `.sha256` 文件，按 [Windows 校验步骤](../06-build/01-windows.md)核对。源码包里有 `build.json` 和 `SHA256SUMS`，按[各平台校验步骤](../06-build/02-source.md)核对。摘要不一致或文件缺失时停止使用。

## 三、第一次启动

**操作前确认**　先退出正在使用的 RustDesk，保存原服务器设置，确认当前没有会话。试用源码包宜选单独的测试设备。原生程序可能读取现有配置，未指定服务器时会沿用上游网络设置。只想离线查看界面时，请在断网的测试环境打开。

**影响范围**　安装 [Windows MSI](../../res/msi/Package/Components/RustDesk.wxs)、[Linux DEB](../../res/DEBIAN/postinst) 或 [RPM](../../res/rpm-flutter.spec) 可能创建并启动系统服务，影响整台设备。未经设备所有者同意不要安装，也不要接受不明连接请求。若系统提示无法验证发布者，请保留系统保护并向管理员核实来源和签名。

### 1、带光渡启动器的 Windows 包

1. 将核对过的内层 ZIP 完整解压到新目录，保留 `LumaPier.exe` 和 `runtime` 的相对位置。
2. 用普通用户双击 `LumaPier.exe`。看到下图窗口和右上角的「已校验」后，按[中文使用指南](../README-ZH.md)导入管理员提供的配置，检测 API 并确认启动。
3. 出现 RustDesk 主窗口即完成首次启动。默认仅从本机发起连接，底部的「未就绪」不能单独判断登录是否可用。

![光渡启动器，左侧可打开配置文件，右侧可选择启动 RustDesk 或网页连接](../assets/windows-launcher.png)

图中是演示配置。请勿将真实配置、设备编号、口令或完整窗口截图发到公开位置。

### 2、原生客户端

| 平台 | 安装或试用 | 怎样确认打开成功 |
|---|---|---|
| Windows | 解开内层 ZIP，双击 `rustdesk\rustdesk.exe`。单文件 EXE 会自行解包。确需系统安装时，核实权限后运行 MSI | 出现 RustDesk 主窗口。若使用 MSI，可从开始菜单打开 |
| macOS | 双击 DMG，将 RustDesk 拖到「应用程序」，推出磁盘映像，再从「应用程序」打开。若系统拦截未公证版本，请联系管理员索取已签名版本 | 出现 RustDesk 主窗口。需要让对方控制这台 Mac 时，再查阅[权限说明](https://rustdesk.com/docs/en/client/mac/) |
| Linux | 试用 [AppImage](https://docs.appimage.org/introduction/quickstart.html) 时允许该文件作为程序执行，再双击打开。要装到系统中，请用软件管理器打开对应包，Debian、Ubuntu 选 DEB，Fedora 选普通 RPM，openSUSE 选 `-suse.rpm` | 从应用菜单打开 RustDesk 或启动 AppImage，看到主窗口 |
| Android | 在已获授权的测试设备上打开校验过的 APK，按系统提示安装。若设备策略禁止安装，请联系管理员 | 打开 RustDesk，看到主界面即可，首次查看无需启用被控服务 |
| iOS | 只有未签名 IPA 时请停在此处。已收到有效测试邀请的用户可按 [TestFlight](https://developer.apple.com/testflight/) 提示安装 | 由测试人员在获授权的设备上确认。本项目未做真机验收 |

接入自建服务器时，桌面端打开「设置 > 网络 > ID/中继服务器」，移动端在设置中找「ID/中继服务器」。只填写管理员确认过的信息，核对后保存。看到主窗口仅说明应用已启动，登录、设备在线和远程协助需分别确认。

## 四、更新、退出与卸载

- **换版本前**先退出账户并保存要保留的设置。源码包使用原应用标识，可能与已安装的 RustDesk 冲突。Android 各次构建的临时签名可能不同，出现无法覆盖安装时请换用独立测试设备，不要为安装测试包删除正在使用的版本。
- **便携版**先从托盘或菜单完全退出程序，再移除本次解压目录或 AppImage。确认目录中没有需要保留的私有配置。移除这些文件不会一并清理原版的用户设置。
- **已安装版本**请从 [Windows 已安装的应用](https://support.microsoft.com/en-us/windows/apps/uninstall-or-remove-apps-and-programs-in-windows)、[Mac 应用程序](https://support.apple.com/en-cn/guide/mac-help/mh35835/mac)、Linux 软件管理器、[Android 应用管理](https://support.google.com/android/answer/2521768?hl=zh-Hans)或 iOS 系统应用管理中卸载。卸载前确认对象和影响，避免中断他人的协助会话。

## 五、交给其他人使用之前

这些是测试制品。Windows ZIP 和 Linux DEB 解出的主程序均已在 x64 与 ARM64 托管运行器通过离线窗口检查。安装程序、升级卸载、手机真机和远程会话不在该项测试范围。各次构建与独立验收结果请看[验证记录](../06-build/02-source.md)。

计划正式分发时，管理员还要按渠道准备发布身份和签名，并安排安装、升级和卸载测试。

| 平台 | 正式分发前需落实 |
|---|---|
| Windows | 光渡启动器和源码产物没有光渡发布者签名。发行方应给 EXE、MSI 使用受信任的[代码签名和时间戳](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)。包内官方原版的签名仅覆盖其自身 |
| macOS | 站外分发通常要用自己的 [Developer ID](https://developer.apple.com/help/account/certificates/create-developer-id-certificates/) 签名并完成[公证](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) |
| Linux | 按发行渠道管理软件包和仓库的签名密钥，例如 [APT 仓库签名](https://manpages.debian.org/bookworm/apt/apt-secure.8.en.html)。校验文件摘要不能证明发布者身份 |
| Android | 使用自有应用标识及可持续升级的[发布签名](https://developer.android.com/studio/publish/app-signing)，妥善保管签名材料。当前 APK 使用临时调试证书 |
| iOS | 由开发者配置自己的应用标识、证书和[描述文件](https://developer.apple.com/help/account/provisioning-profiles/create-an-app-store-provisioning-profile/)，再选择适用的测试或分发渠道 |

[返回文档中心](../README.md)
