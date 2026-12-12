# 多平台客户端源码构建

> **状态** — CURRENT · GitHub Actions 测试构建<br>
> **对应代码** — [源码构建](../../.github/workflows/lumapier-source.yml) · [构建目标与打包](../../.github/scripts/lumapier_source.py) · [独立验收](../../.github/workflows/lumapier-verify.yml) · [来源与摘要验证](../../.github/scripts/verify_source.py)<br>
> **维护提示** — 调整平台、工具链、上游补丁、安装包格式或签名方式时更新本页，按架构重跑验证。<br>
> **最后验证** — 2026-12-13

[打开 LumaPier source builds](https://github.com/xjfyt/lumapier/actions/workflows/lumapier-source.yml)。此流程从选定提交编译 Rust 和 Flutter，应用内沿用 RustDesk 名称、安装标识和界面。带光渡启动器、可导入服务器配置的官方原版 Windows 包请看 [Windows 分发](01-windows.md)。

## 一、选一次构建

在 Actions 中选择 **LumaPier source builds → Run workflow**，选择提交所在的分支或标签，在 `targets` 填写下表的目标。可用空格或英文逗号分隔。例如 `windows-arm64,linux-x64` 只构建这两个架构和必要的依赖。默认选择 `windows macos linux android`，`all` 额外包含 iOS。

也可将目标写入[构建清单](../../.github/lumapier-targets.txt)。推送到 `master` 的改动包含这个文件时触发构建。其他代码、文档、标签和拉取请求不会单独触发这份工作流。对同一提交重试失败作业时使用 Actions 的 **Re-run failed jobs**。修正源码后应对新提交启动构建，避免重复运行旧代码。

| 平台 | 目标 | 构建产物 |
|---|---|---|
| Windows | `windows`、`windows-x64`、`windows-arm64` | 含 Flutter 运行文件的 ZIP，另有自解压 EXE 和 MSI |
| macOS | `macos`、`macos-x64`、`macos-arm64` | 保留应用目录结构的 ZIP 和 DMG |
| Linux | `linux`、`linux-x64`、`linux-arm64` | DEB、RPM、SUSE RPM。另用本次构建的 DEB 制作 AppImage |
| Android | `android-arm64`、`android-armv7`、`android-x64` | 对应 ABI 的测试 APK |
| Android 通用 | `android`、`android-universal` | 先编译上述三个 ABI，再汇总本轮的原生库生成通用 APK |
| iOS | `ios-arm64` | 未签名 IPA，供检查应用结构和后续自有签名使用 |

## 二、下载和核对

1. 在运行页面确认提交、目标和作业结果。打开 **Artifacts**，按 `LumaPier-目标` 选择制品并解压下载的外层 ZIP。Windows 安装包在带 `-installers` 后缀的条目中，AppImage 在带 `-appimage` 后缀的条目中。桥接文件、辅助 DLL 和 `native-android-*` 属于中间产物。
2. 打开 `build.json`，确认来源仓库、完整提交、目标、引擎版本、运行编号和尝试次数。最终文件名含提交的前 12 位。最终制品在 Actions 中保留 14 天。
3. 在解压后的目录校验 `SHA256SUMS`。Linux 运行 `sha256sum --check SHA256SUMS`，macOS 运行 `shasum -a 256 -c SHA256SUMS`。Windows 可执行以下 PowerShell 命令。

```powershell
foreach ($line in Get-Content -LiteralPath ./SHA256SUMS) {
    $hash, $name = $line -split '  ', 2
    if ((Get-FileHash -LiteralPath $name -Algorithm SHA256).Hash -ne $hash) {
        throw "校验失败 $name"
    }
}
```

摘要用于核对同一次下载中的文件完整性。还应在 GitHub 上确认提交和构建来源。各作业在上传前检查关键产物，例如 Windows PE 架构、macOS 应用架构、Linux 软件包依赖和 Android 原生库 ABI。可用性以对应平台的实机验收为准。

## 三、复验已有制品

在 [LumaPier package checks](https://github.com/xjfyt/lumapier/actions/workflows/lumapier-verify.yml) 选择 `master`，将源码构建网页地址中 `/actions/runs/` 后的数字填入 `run_id`，再填 `targets`。例如用 `windows linux` 验收两个平台的四个架构。也可以在[验收清单](../../.github/lumapier-verify.txt)写一行「运行编号 空格 目标」，推送到 `master` 时只有该清单的变化会触发验收。验收不会重编译。单独指定 `android-universal` 仅检查通用 APK。

只接受本仓 `master` 上正在运行或已结束的源码构建。指定目标的全部制品完成上传后即可验收，其他平台可以继续构建。Windows 需同时具备 ZIP 和安装包，Linux 需同时具备发行包和 AppImage。验收先核对 GitHub 制品摘要，再核对 `build.json` 中的仓库、提交、运行编号和目标，逐个复算清单里的 SHA-256。缺失、额外或变动的文件会导致验收失败。

| 平台 | 在 GitHub 托管运行器上执行的检查 |
|---|---|
| [Windows](../../.github/scripts/verify_windows.ps1) | 检查 ZIP 中应用与核心 DLL 的 PE 架构，核对 EXE 和 MSI 摘要。阻断应用的进出站网络，执行 `--version` 和 `--no-server`，确认新进程的主窗口可见且有响应。 |
| [Linux](../../.github/scripts/verify_linux.sh) | 核对 DEB、两种 RPM 和 AppImage 架构。仅解开 DEB，不执行安装脚本。在独立网络命名空间、临时用户目录和 Xvfb 显示器中检查版本及 `--no-server` 窗口。 |
| [macOS](../../.github/scripts/verify_apple.sh) | 只读挂载 DMG，对照 ZIP 中的应用主程序和 Info.plist，核对版本与架构后卸载。 |
| Android | 检查 APK 签名、包名、版本、各 ABI 下的 Rust 与 Flutter 原生库。 |
| [iOS](../../.github/scripts/verify_apple.sh) | 解开未签名 IPA，检查应用目录、版本与 ARM64 可执行文件，并用 `xcrun vtool` 确认目标平台为 iOS 真机。 |

窗口检查只在一次性托管环境中执行，隔离条件不满足就停止。流程不登录账号、不连接其他设备、不收集截图。安装包摘要与结构检查不覆盖安装升级、真机启动或远程会话。

### 1、单独试运行 Android x64

需要验证 APK 启动时，在同一验收入口选取已经生成 `LumaPier-android-x64` 的主分支运行编号，将 `targets` 单独写为 `android-x64-avd`。也可在验收清单中写「运行编号 android-x64-avd」。`all`、`android` 和 `android-x64` 都不会自动启动模拟器。任务复用该次 APK，不重新编译。

通过包校验后，[模拟器脚本](../../.github/scripts/verify_android_avd.sh)在[支持 Android 硬件加速的 GitHub Linux 运行器](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)上准备一次性 [AOSP Android 14 x86_64 模拟器](https://developer.android.com/studio/run/emulator-commandline)。模拟器和调试工具只能访问独立网络空间的回环接口。安装前与启动前，额外确认飞行模式已开启、Wi-Fi 已关闭、没有出站默认路由。[Android 自带的丢弃路由](https://android.googlesource.com/platform/system/netd/+/refs/heads/android14-mainline-healthfitness-release/server/DummyNetwork.cpp)只能指向经过检查的 `dummy0` 虚拟接口。

检查安装、主界面保持前台五秒、被控服务未启用、卸载后软件包不存在。不会授予额外权限或操作设备连接，不提取应用日志和截图。缺少硬件加速、系统镜像不可用或无法确认隔离时，不能计为通过。结果不代表 ARM 手机、通用 APK 或真实会话的体验。

### 2、单独试运行 macOS

在验收入口单独填 `macos-arm64-ui` 或 `macos-x64-ui`，分别在 Apple 芯片或 Intel 托管运行器试运行同架构应用。指定构建同时提供两套 ZIP 和 DMG 时可填 `macos-ui`。普通的 `macos` 和 `all` 只检查包。

[窗口检查](../../.github/scripts/verify_macos_ui.py)使用临时主目录。先通过系统的 `sandbox-exec` 禁止网络操作，使用本次任务独占的回环套接字验证 IPv4、IPv6 的 TCP 和 UDP 请求均因权限被拒绝，再对解包的程序调用 `--version` 和 `--no-server`。验收要求同一进程的主窗口持续可见三秒，不读取画面，不申请屏幕录制或辅助功能权限。工具缺失、隔离无法确认、系统拒绝执行或运行器没有图形会话时，检查失败。保留 Gatekeeper 和签名检查。

此项只适用于 macOS 桌面包。当前 IPA 按 `iphoneos` 编译，iOS 模拟器需要[专用的依赖与构建目标](https://developer.apple.com/documentation/technotes/tn3117-resolving-build-errors-for-apple-silicon)。[Flutter 构建模式](https://docs.flutter.dev/testing/build-modes)也限制模拟器使用发布模式。当前验收不覆盖 iOS 真机或模拟器启动。

## 四、签名和试用边界

- 构建只申请仓库内容读取权限。独立验收额外申请 Actions 读取权限，用于下载同仓指定构建的制品。两者均不调用上游发布流程，不使用发布证书，不上传 GitHub Releases，也不修改客户端的官方更新信任。
- Windows 源码包没有光渡发布者签名。macOS 包没有开发者分发签名和公证。首次试用请选择隔离环境，保留原有安装和配置。
- Android 使用各构建机临时生成的调试证书签署 release 模式的 APK，签名可随运行和作业改变。现有官方包或其他构建的同包名应用可能不接受覆盖安装。优先在空白模拟器或独立测试设备验证。
- iOS 的未签名 IPA 不能直接用于真机安装或商店发布。需要开发者自行准备合法的签名和描述文件。手动构建时选择 `all` 或 `ios-arm64` 可纳入 iOS。

## 五、构建记录与排查

2026-12-13 的[首轮构建](https://github.com/xjfyt/lumapier/actions/runs/48995161453)对应 `ae4070c20b3e`。Windows x64 与 ARM64 均生成 ZIP、EXE、MSI，Linux x64 与 ARM64 均生成 DEB、RPM、SUSE RPM、AppImage。iOS 生成未签名 IPA，Android 生成 ARMv7、x64 两份 APK。该轮 Android ARM64 遇到 Maven Central 限流，通用 APK 随之跳过。macOS 两种架构均完成应用编译，打包时遇到 `lipo` 参数顺序错误。

从 GitHub 取回首轮 Windows 两个架构的安装包和 iOS 制品后，独立复算归档和内部文件的摘要，均与构建记录相符。Windows 自解压 EXE 的机器类型和 MSI 平台标识分别匹配 x64、ARM64。iOS 的主程序为 ARM64，应用版本为 1.5.5，构建号为 73。以上为静态检查，未执行安装。

[首轮独立验收](https://github.com/xjfyt/lumapier/actions/runs/49002868572)取回源码构建的制品，七个目标均通过检查。Windows 和 Linux 的 x64、ARM64 均返回版本 1.5.5，四个目标都在隔离环境中显示主窗口。Windows 另验证了窗口响应。Android ARMv7 和 x64 的 APK 签名、包名、版本及 ABI 正确。iOS 未签名 IPA 通过应用目录、版本与 ARM64 架构检查。

[第二轮构建](https://github.com/xjfyt/lumapier/actions/runs/48999876203)对应 `56fa444f1`，仅重跑 macOS 和 Android。修正了 `lipo` 参数顺序。[Android 打包脚本](../../.github/scripts/build_android_apk.sh)在临时网络错误时最多重试一次。[Gradle 初始化脚本](../../.github/scripts/lumapier-central.gradle)将 Maven Central 和[已重定向到 Central 的 JCenter](https://jfrog.com/blog/jcenter-sunset/) 请求改用 [Google Cloud 的 Central 镜像](https://docs.cloud.google.com/docs/buildpacks/java)。

这一轮已生成 macOS ARM64 的 ZIP 和 DMG，Android 三个架构的独立 APK 均通过构建。通用 APK 作业已取回本轮三份原生库，随后因打包机上缺少单架构作业安装的 Java 路径而停止。打包脚本现优先使用已安装的 OpenJDK 17，路径不存在时改用 [Ubuntu 24.04 运行器](https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2404-Readme.md)提供的 `JAVA_HOME_17_X64`。

[上游 Flutter 工作流](../../.github/workflows/flutter-build.yml)提供版本和构建步骤基线。光渡工作流仅选择编译、校验和打包步骤。桥接文件由 GitHub CI 的 [bridge.yml](../../.github/workflows/bridge.yml) 生成，保留上游固定的生成器和两套 Flutter 依赖锁。不要在本机运行桥生成器。

工具链或版本变化时，先核对 `Cargo.toml`、`flutter/pubspec.yaml`、子模块版本、vcpkg 基线、Flutter 引擎摘要和 `.github/patches/`。跨架构问题优先检查对应矩阵的第一个失败步骤。Windows 安装包失败时可能已有通过架构检查的 ZIP。AppImage 依赖同轮的 Linux 包，通用 APK 依赖全部三个 Android ABI。

[返回文档中心](../README.md)
