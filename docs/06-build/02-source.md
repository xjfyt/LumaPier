# 多平台客户端源码构建

> **状态** — CURRENT · 现行 GitHub Actions 测试构建<br>
> **对应代码** — [源码构建](../../.github/workflows/lumapier-source.yml) · [构建目标与打包](../../.github/scripts/lumapier_source.py) · [独立验收](../../.github/workflows/lumapier-verify.yml) · [来源与摘要验证](../../.github/scripts/verify_source.py)<br>
> **维护提示** — 调整平台、工具链、上游补丁、安装包格式、签名方式或发布条件时更新本页，按影响范围重跑验证。<br>
> **最后验证** — 2026-12-29（桌面版 v0.1.4 发行来源与移动端独立验收，历史记录保留原验证日期）

## 一、选一次构建

### 1、桌面应用

通过[桌面构建](../../.github/workflows/lumapier-gpui.yml)取得 `LumaPier-Windows`、`LumaPier-macOS`、`LumaPier-Linux`。本地可进入 `desktop-gpui` 运行 `cargo build --locked --release`，平台依赖与打包命令见[桌面应用指南](../../desktop-gpui/README.md)。这条流程不依赖 Flutter 桥接文件，也不使用下文的移动端发布清单。

### 2、移动端

在 [LumaPier mobile builds](https://github.com/xjfyt/LumaPier/actions/workflows/lumapier-source.yml) 选择 `master` 并运行工作流。手动构建默认 `mobile`，推送到 `master` 时按[构建清单](../../.github/lumapier-targets.txt)选择目标。两者均接受 `all` 作为 `mobile` 的别名，只构建四个 Android APK 和一个未签名 iOS IPA。临时选包可在 `targets` 中用空格或英文逗号分隔目标，例如 `android-arm64,ios`。

| 平台 | 目标 | 构建产物 |
|---|---|---|
| Android | `android-arm64`、`android-armv7`、`android-x64` | 对应 ABI 的测试 APK |
| Android 通用 | `android`、`android-universal` | 先编译上述三个 ABI，再汇总本轮的原生库生成通用 APK |
| iOS | `ios`、`ios-arm64`、`ios-arm64-unsigned` | 未签名 IPA，供检查应用结构和后续自有签名使用 |

移动构建先做目标选择与打包回归测试，再用 `rustc --edition=2021 --test` 分别验证连接路径、播放队列、采集回执、[权限限制](../../src/server/managed_permissions.rs)和心跳调度。桥接文件由 [GitHub CI](../../.github/workflows/bridge.yml) 生成，iOS 头文件直接写入 `flutter/ios/Runner`。请勿在本机生成桥接文件。独立的 `mobile-tests` 作业在 `flutter` 目录用锁定依赖执行 `flutter test --no-pub --timeout 60s`，不发起真实远控会话。

## 二、下载和核对

### 1、桌面版 v0.1.4 的发行文件

[本次发行](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4)提供五个安装文件和一份总清单。仅下载某个平台时，按[平台指南](../02-getting-started/01-download.md)比较清单中同名文件的 SHA-256。桌面包使用固定文件名，不含旧版启动器或 `BUILDINFO.json`。与开发包版本号相同时，以正式附件的摘要为准。

重新核对本次发布时按以下顺序区分两层校验。

1. 核对 [Actions 运行 52488603000](https://github.com/xjfyt/LumaPier/actions/runs/52488603000) 的来源仓库、分支和完整提交。标签 `v0.1.4` 指向[同一提交](https://github.com/xjfyt/LumaPier/commit/886c79f6142d13bf6c74201b66a4013891e49021)。三平台的测试、构建、打包与上传作业均应成功。
2. 在制品保留期内，核对三份 Actions 外层 ZIP 的字节数和摘要，再分别解压到独立目录。Windows 清单覆盖 EXE、MSI 和 ZIP，macOS、Linux 清单各覆盖一份归档。不要用外层 ZIP 的摘要校验安装包，也不要让同名清单相互覆盖。
3. 比较每个平台内层清单、[发行总清单](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4/SHA256SUMS)与实际安装文件。清单应恰好覆盖全部五个文件，每个文件仅出现一次。打包检查和真实桌面的验证范围见[回归记录](../08-progress/04-current.md)。

### 2、历史发行页的单个文件

核对历史桌面包时，在 [`v0.1.0-beta.10` 预发布页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.10)按[平台指南](../02-getting-started/01-download.md)选择附件。下载个别文件时，仅对照 `SHA256SUMS` 中的同名条目比较摘要。使用全清单命令校验部分下载会提示其他文件缺失。

发行附件中的 `BUILDINFO.json` 分别记录发行和构建来源。核对原生包时，将文件名中的 12 位提交号与 `runs.native.commit` 的前 12 位比较。带 LumaPier 启动器的 ZIP 从 `runs.launcher` 对应的任务取得，发行标签对应的提交见 `revision`。三个提交可以不同。

### 3、移动端和历史桌面的持续集成制品

1. 本节用于移动端和历史桌面制品。在运行页面确认提交、目标和作业结果。打开「制品」（`Artifacts`），按 `LumaPier-目标` 选择制品并解压下载的外层 ZIP。Windows 安装包在带 `-installers` 后缀的条目中，AppImage 在带 `-appimage` 后缀的条目中。桥接文件、辅助 DLL 和 `native-android-*` 属于中间产物。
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

### 1、完整验收移动端

1. 从同一仓库 `master` 分支选一轮成功的移动端构建，记录 GitHub Actions 运行编号。
2. 打开[制品独立验收](https://github.com/xjfyt/LumaPier/actions/workflows/lumapier-verify.yml)，选择 `master`，填写 `run_id` 并保留 `targets` 默认值 `mobile`。任务检查五份制品的来源、完整性、架构与应用标识，并对 Android x64 和通用 APK 分别运行离线模拟器测试。
3. 准备预发布时，改用单独一次推送，把[验收清单](../../.github/lumapier-verify.txt)写成一行 `<构建运行编号> mobile`。该提交触发的验收记录才能用于发布。核对 `plan` 与五个 `Mobile <构建运行编号> / <目标>` 全部成功。

验收入口的 `full` 和 `all` 保留历史语义，用于复验原来包含桌面端的 11 个目标。`full` 要求同轮构建成功并检查扩展项目，`all` 只检查常规项目。它们均不用于发布新移动端。

### 2、只验收指定包

手动运行和验收清单使用相同的目标名称。常规验收允许本仓 `master` 上正在运行或已结束的源码构建。指定目标的全部制品上传后即可验收，其他平台可以继续构建。Windows 需同时具备 ZIP 和安装包，Linux 需同时具备发行包和 AppImage。

| `targets` 示例 | 运行范围 |
|---|---|
| `all` | 旧版全平台常规检查，见下表。保留 Windows 和 Linux DEB 窗口测试。 |
| `windows linux` | 常规检查两个平台的四个架构，可换成第一节的其他平台或架构。 |
| `windows-ui`、`windows-x64-ui`、`windows-arm64-ui` | 在全部或指定 Windows 架构上额外验证窗口最小化、恢复和响应。 |
| `android-universal` | 只检查通用 APK，构建相同目标时才会编译三个 ABI。 |
| `linux-formats` | 在 x64 和 ARM64 上分别测试四种 Linux 包。单独复查可选 `linux-x64-formats` 或 `linux-arm64-formats`。 |
| `android-x64-avd`、`android-universal-avd` | 二选一，在离线模拟器上试用对应 APK。 |
| `macos-ui`、`macos-x64-ui`、`macos-arm64-ui` | 三选一，试运行两套或单个 macOS 包。 |

`mobile`、`full` 和带 `-formats`、`-avd`、`-ui` 后缀的目标须单独填写，不能与其他目标组合。单项验收适合定位问题，不替代发布时要求的完整验收。

| 平台 | 在 GitHub 托管运行器上执行的检查 |
|---|---|
| [Windows](../../.github/scripts/verify_windows.ps1) | 检查 ZIP 中程序与核心 DLL 的架构，核对 EXE 内嵌的 MSI、产品名和简体中文语言码 2052。隔离便携和安装路径的网络。若设置了仓库变量 `LUMAPIER_PUBLIC_PROFILE`，分别核对便携版和新装系统服务的 ID 和中继地址、API 与公钥。给两者分别设置不同测试地址，重新打开窗口后验证各自的选择。静默安装后核对注册信息、文件和服务名。卸载后确认程序、产品注册和服务已移除。 |
| [Linux](../../.github/scripts/verify_linux.sh) | 核对 DEB、两种 RPM 和 AppImage 架构。常规验收解开 DEB，在独立网络命名空间、临时用户目录和 Xvfb 显示器中检查版本及 `--no-server` 窗口。 |
| [macOS](../../.github/scripts/verify_apple.sh) | 只读挂载 DMG，对照 ZIP 中的应用主程序和 Info.plist，核对版本与架构后卸载。 |
| Android | 检查 APK 签名、包名、版本、各 ABI 下的 Rust 与 Flutter 原生库。 |
| [iOS](../../.github/scripts/verify_apple.sh) | 解开未签名 IPA，检查应用目录、版本与 ARM64 可执行文件，并用 `xcrun vtool` 确认目标平台为 iOS 真机。 |

窗口检查只在一次性托管环境中执行，隔离条件不满足就停止。Windows 的完整验收和 `-ui` 验收只对本次启动的进程操作，切换窗口状态前后均核对同一窗口的进程归属。恢复后要求窗口可见且有响应，不向桌面发送键鼠操作。流程不登录账号、不连接其他设备、不收集截图。Windows 静默安装不能代替中文向导逐页操作、标准用户提权或旧版升级测试。安装包摘要与结构检查也不覆盖真机启动或远程会话。

### 3、试运行四种 Linux 包

`full` 和 `-formats` 在同架构的 Ubuntu 运行器上依次解开 DEB、RPM、SUSE RPM、AppImage。每次都使用新用户目录、独立显示器和隔离网络，检查版本及同一进程的可见窗口。AppImage 使用 `--appimage-extract` 解开后运行 `AppRun`。流程不安装软件包、不执行安装脚本，也不验证 FUSE 挂载、系统服务或在 Fedora、openSUSE 上的原生安装体验。

### 4、试运行 Android x64 和通用 APK

完整验收将两个 APK 分别安装到全新的 x86_64 模拟器中。单独复验时，确认源构建已有 `LumaPier-android-x64` 或 `LumaPier-android-universal`，再填对应的 `-avd` 目标。`all`、`android` 和普通 APK 目标不会自动启动模拟器。

通过包校验后，[模拟器脚本](../../.github/scripts/verify_android_avd.sh)在[支持 Android 硬件加速的 GitHub Linux 运行器](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)上准备一次性 [AOSP Android 14 x86_64 模拟器](https://developer.android.com/studio/run/emulator-commandline)。模拟器和调试工具只能访问独立网络空间的回环接口。安装前与启动前，额外确认飞行模式已开启、Wi-Fi 已关闭、系统没有活动默认网络。路由表只允许保留 [Android 指向 `dummy0` 的默认丢弃路由](https://android.googlesource.com/platform/system/netd/+/refs/heads/android14-mainline-healthfitness-release/server/DummyNetwork.cpp)。

安装后要求主界面保持前台五秒。回到模拟器桌面，再次进入应用时确认进程未变。随后停止测试应用，冷启动后确认新进程的主界面仍在前台。期间复核网络隔离及被控服务未启用，卸载后确认软件包已移除。不会授予额外权限或操作设备连接，不提取应用日志和截图。缺少硬件加速、系统镜像不可用或无法确认隔离时，不能计为通过。通用 APK 只覆盖 x86_64 环境，不能据此推断 ARM 手机或真实会话体验。

### 5、试运行 macOS

在验收入口单独填 `macos-arm64-ui` 或 `macos-x64-ui`，分别在 Apple 芯片或 Intel 托管运行器试运行同架构应用。指定构建同时提供两套 ZIP 和 DMG 时可填 `macos-ui`。普通的 `macos` 和 `all` 只检查包。

[窗口检查](../../.github/scripts/verify_macos_ui.py)使用临时主目录。先通过系统的 `sandbox-exec` 禁止网络操作，使用本次任务独占的回环套接字验证 IPv4、IPv6 的 TCP 和 UDP 请求均因权限被拒绝，再对解包的程序调用 `--version` 和 `--no-server`。验收要求同一进程的主窗口持续可见三秒，不读取画面，不申请屏幕录制或辅助功能权限。工具缺失、隔离无法确认、系统拒绝执行或运行器没有图形会话时，检查失败。保留 Gatekeeper 和签名检查。

此项只适用于 macOS 桌面包。当前 IPA 按 `iphoneos` 编译，iOS 模拟器需要[专用的依赖与构建目标](https://developer.apple.com/documentation/technotes/tn3117-resolving-build-errors-for-apple-silicon)。[Flutter 构建模式](https://docs.flutter.dev/testing/build-modes)也限制模拟器使用发布模式。当前验收不覆盖 iOS 真机或模拟器启动。

## 四、签名和试用边界

下列桌面包说明适用于历史制品。当前桌面构建请核对[桌面应用指南](../../desktop-gpui/README.md)。

- 构建只申请仓库内容读取权限。独立验收额外申请 Actions 读取权限，用于下载同仓指定构建的制品。两者均不调用上游发布流程，不使用发布证书，不上传 GitHub Releases，也不修改客户端的官方更新信任。
- Windows 源码包没有 LumaPier 发布者签名。macOS 包没有开发者分发签名和公证。首次试用请选择隔离环境，保留原有安装和配置。
- Android 使用各构建机临时生成的调试证书签署 release 模式的 APK，签名可随运行和作业改变。现有官方包或其他构建的同包名应用可能不接受覆盖安装。优先在空白模拟器或独立测试设备验证。
- iOS 的未签名 IPA 不能直接用于真机安装或商店发布。需要开发者自行准备合法的签名和描述文件。手动构建时选择 `all` 或 `ios-arm64` 可纳入 iOS。

## 五、构建记录与排查

### 1、预发行版的文件来源

`v0.1.0-beta.9` 的 Windows x64 中文启动器和原生应用分开构建。按文件名和 `BUILDINFO.json` 选择对应运行记录，核对发行页的 `SHA256SUMS`。不应混用不同轮次的摘要。

| 项目 | 提交或来源 | 可核对的内容 |
| --- | --- | --- |
| [Windows 启动器](https://github.com/xjfyt/LumaPier/actions/runs/49013166548) | `c3f89577cc15` | 48 项检查、原版运行文件验证、独立 ZIP 及校验值 |
| [原生客户端](https://github.com/xjfyt/LumaPier/actions/runs/49011212867) | `67559e8d35e2` | Windows、macOS、Linux、Android 和 iOS 的同轮构建，18 个作业全部通过 |
| [全平台验收](https://github.com/xjfyt/LumaPier/actions/runs/49020380945) | `83e52aa7f0cf` | 11 个目标，15 组归档、23 件文件摘要一致。Windows 和 Linux 双架构均返回 1.5.5，窗口可见，Windows 窗口有响应 |
| [macOS 桌面](https://github.com/xjfyt/LumaPier/actions/runs/49020358263) | `2afa4f226760` | Intel 和 Apple 芯片的 ZIP 与 DMG 互验。两种架构均在断网条件下返回版本 1.5.5，窗口连续可见三秒 |
| [Android 模拟器](https://github.com/xjfyt/LumaPier/actions/runs/49014651042) | `ea9b8357a8db` | 在隔离的 Android 14 模拟器安装 x64 APK，冷启动后保持前台五秒，卸载并确认包已移除 |

三次独立验收都从原生构建 `49011212867` 取包。表中最后三行的提交只选择检查项目。运行器镜像分别为 Windows 的 `windows-2022`、`windows-11-vs2026-arm64`，Linux 的 `ubuntu-22.04`、`ubuntu-22.04-arm`，macOS 的 `macos-26`、`macos-26-arm64`，Android 的 `ubuntu-24.04` 及 iOS 的 `macos-26-arm64`。

在本机另以只读方式打开两份 MSI。Windows Installer 摘要中的平台分别为 x64 和 Arm64，产品版本以 1.5.5 开头。文件表中的名称和字节数与对应 ZIP 全部匹配，x64 有 104 份、ARM64 有 105 份。两份自解压 EXE 的 PE 架构分别为 `0x8664` 和 `0xAA64`。此项没有运行安装程序。安装属性保留 RustDesk 原有名称，这些包由 LumaPier 的持续集成任务生成。

Linux 两种架构各解读 DEB、RPM、SUSE RPM、AppImage 中的主程序、`librustdesk.so` 和 `libflutter_linux_gtk.so`。同架构的两份动态库在四种包内各自摘要相同。主程序的代码段与只读数据段一致，符号表、动态链接信息等存在打包差异。不要用某一格式的整包摘要校验另一种格式。

另在 Debian 12 x86_64 的断网容器中依次解开这四种 x64 包。每次都使用全新的临时用户目录，在 Xvfb 桌面用普通用户启动。四次均返回版本 1.5.5，`--no-server` 模式下的 800 × 600 主窗口持续可见至少五秒。此项未执行系统安装脚本，也未覆盖 Fedora 或 openSUSE 的原生依赖解析。

使用同一份 x64 DEB 在独立内网连接配套的[服务端测试包](https://github.com/xjfyt/LumaPierServer/releases/tag/v0.1.0-beta.9)。测试使用空白 PostgreSQL 库与临时桌面，未发布主机端口。客户端从 `~/.config/rustdesk/RustDesk2.toml` 读取设置，注意目录名小写。实际验证了以下两项。

1. 登记后收到新心跳。断开容器网络后记录离线事件，恢复网络后重新上线。数据库始终只有一个设备，设备编号、UUID 和记录主键均未变化。
2. 为这台设备分配允许移除壁纸的策略。管理接口依次显示等待、已提供、版本已回报。客户端实际保存 `allow-remove-wallpaper = 'Y'`，本地策略版本与后台相符。撤销分配后本地选项被移除、版本归零。未建立远控会话观察壁纸变化。

Android 通用 APK 的三套架构目录各含 4 个原生库。按架构分别对照单架构 APK，12 份文件的 SHA-256 全部对应。四个 APK 均通过 `apksigner` 的 v1 和 v2 校验。日志对 `META-INF` 中的部分元数据给出了签名覆盖范围警告。试用时仍需核对整个 APK 的 SHA-256，不能据此判断各 APK 使用同一证书。

Apple 平台另用 LLVM 读取 ZIP 或 IPA 内的 Mach-O 头，并对照 `Info.plist`。下表每组文件的平台和架构都与目标相符。最低版本是主程序和应用清单声明的值，尚未在对应的最低版本系统上实测。

| 目标 | 可执行文件 | 动态库 | 声明的最低版本 |
| --- | --- | --- | --- |
| macOS Intel x86_64 | 2 | 39 | macOS 10.14 |
| macOS Apple 芯片 ARM64 | 2 | 20 | macOS 12.3 |
| iOS 真机 ARM64 | 1 | 20 | iOS 15.0 |

### 2、前三轮构建的历史验证

三轮构建合计覆盖 11 个目标。下表的验收从 GitHub 取回对应的 15 组归档、23 件产物，核对归档和文件摘要。Windows、Linux 和 Android 使用 `2c42d61110f8`，macOS 使用 `56fa444f137e`，iOS 使用 `ae4070c20b3e`。各行链接指向实际运行记录。

| 目标 | 运行器镜像 | 已核对的结果 |
|---|---|---|
| [Windows x64 和 ARM64](https://github.com/xjfyt/LumaPier/actions/runs/49010419323) | `windows-2022`、`windows-11-vs2026-arm64` | 两个目标均返回版本 1.5.5，主窗口离线可见且有响应。 |
| [Linux x64 和 ARM64](https://github.com/xjfyt/LumaPier/actions/runs/49010419323) | `ubuntu-22.04`、`ubuntu-22.04-arm` | 两个目标均返回版本 1.5.5，在独立网络空间中显示窗口。 |
| [macOS x64 和 ARM64](https://github.com/xjfyt/LumaPier/actions/runs/49010286751) | `macos-26`、`macos-26-arm64` | 两种架构的 ZIP 和 DMG 中的主程序、应用信息一致。确认断网后主程序均返回 1.5.5，主窗口连续可见三秒。 |
| [Android ARM64、ARMv7、x64 和通用](https://github.com/xjfyt/LumaPier/actions/runs/49010419323) | `ubuntu-24.04` | 四个 APK 均通过签名、包名、版本和原生库架构检查。 |
| [Android x64 模拟器](https://github.com/xjfyt/LumaPier/actions/runs/49008913937) | `ubuntu-24.04` | 在 Android 14 模拟器中离线安装 x64 APK。主界面保持前台五秒，未启用被控服务，卸载后确认包已移除。 |
| [iOS ARM64](https://github.com/xjfyt/LumaPier/actions/runs/49010406727) | `macos-26-arm64` | 未签名 IPA 的应用目录、版本和主程序架构检查通过。已核对真机平台标记，未安装。 |

### 3、排查构建问题

2026-12-13 的[首轮构建](https://github.com/xjfyt/LumaPier/actions/runs/48995161453)对应 `ae4070c20b3e`。Windows x64 与 ARM64 均生成 ZIP、EXE、MSI，Linux x64 与 ARM64 均生成 DEB、RPM、SUSE RPM、AppImage。iOS 生成未签名 IPA，Android 生成 ARMv7、x64 两份 APK。该轮 Android ARM64 遇到 Maven Central 限流，通用 APK 随之跳过。macOS 两种架构均完成应用编译，打包时遇到 `lipo` 参数顺序错误。

从 GitHub 取回首轮 Windows 两个架构的安装包和 iOS 制品后，独立复算归档和内部文件的摘要，均与构建记录相符。Windows 自解压 EXE 的机器类型和 MSI 平台标识分别匹配 x64、ARM64。iOS 的主程序为 ARM64，应用版本为 1.5.5，构建号为 73。以上为静态检查，未执行安装。

[第二轮构建](https://github.com/xjfyt/LumaPier/actions/runs/48999876203)对应 `56fa444f1`，仅重跑 macOS 和 Android。修正了 `lipo` 参数顺序。[Android 打包脚本](../../.github/scripts/build_android_apk.sh)在临时网络错误时最多重试一次。[Gradle 初始化脚本](../../.github/scripts/lumapier-central.gradle)将 Maven Central 和[已重定向到 Central 的 JCenter](https://jfrog.com/blog/jcenter-sunset/) 请求改用 [Google Cloud 的 Central 镜像](https://docs.cloud.google.com/docs/buildpacks/java)。

这一轮已生成 macOS x64 和 ARM64 的 ZIP 和 DMG，Android 三个架构的独立 APK 均通过构建。通用 APK 作业已取回本轮三份原生库，随后因打包机上缺少单架构作业安装的 Java 路径而停止。打包脚本现优先使用已安装的 OpenJDK 17，路径不存在时改用 [Ubuntu 24.04 运行器](https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2404-Readme.md)提供的 `JAVA_HOME_17_X64`。

[第三轮构建](https://github.com/xjfyt/LumaPier/actions/runs/49004221903)对应 `2c42d61110f8`，已生成三个单架构 APK 和约 84.5 MB 的通用 APK。macOS x64、ARM64 和 iOS 在下载 CocoaPods 依赖时均遇到域名解析失败。后续工作流将这两个平台的 [CocoaPods CDN 并发数](https://github.com/CocoaPods/Core/blob/1.17.0/lib/cocoapods-core/cdn_source.rb)设为 8。只有构建失败且日志明确显示 CocoaPods 官方 CDN 域名解析失败或网络超时，[重试脚本](../../.github/scripts/retry_cocoapods.sh)才会等待 30 秒重跑原命令，同类错误持续时再等 90 秒做最后一次尝试。依赖源与版本保持不变，重跑旧提交仍使用旧配置。

移动端工具链或版本变化时，先核对 `Cargo.toml`、`flutter/pubspec.yaml`、子模块版本、vcpkg 基线、Flutter 引擎摘要和 `.github/patches/`。通用 APK 依赖全部三个 Android ABI。

## 六、移动端预发行版验收与发布

### 1、绑定两次运行记录

先完成第一节的移动端构建，再按第三节推送验收清单。两次运行必须来自本仓 `master`，已结束且成功。[本轮发布清单](../../.github/lumapier-release.json)绑定[移动构建 #52488603075](https://github.com/xjfyt/LumaPier/actions/runs/52488603075)和[独立验收 #52496331020](https://github.com/xjfyt/LumaPier/actions/runs/52496331020)。旧版见 [v0.1.0-beta.11 清单](https://github.com/xjfyt/LumaPier/blob/v0.1.0-beta.11/.github/lumapier-release.json)。下一次准备移动端发行时，在新提交内将 `version` 设为新的 `v数字.数字.数字-beta.序号`，`runs` 只包含以下两条记录。

| 记录 | 必填字段 | 来源要求 |
|---|---|---|
| `native` | `id`、`commit`、`artifacts` | 移动端源码构建。制品为 `LumaPier-android-arm64`、`LumaPier-android-armv7`、`LumaPier-android-x64`、`LumaPier-android-universal`、`LumaPier-ios-arm64-unsigned` |
| `mobile` | `id`、`commit` | 推送触发的五项目标验收，提交中的验收清单为 `<native.id> mobile` |

`id` 是运行编号，`commit` 是该次运行的 40 位小写提交号。`artifacts` 以制品名为键，值为 GitHub 外层 ZIP 的 `sha256:` 加 64 位小写十六进制摘要。验收后若重建制品，请先重新完成整轮验收。

### 2、准备版本说明和预检

在 `docs/08-progress/` 中为新序号添加唯一的 `两位编号-beta序号.md`，包含完整版本和前两级中文章节。链接必须覆盖五个移动端包、`BUILDINFO.json` 和 `SHA256SUMS`。下载路径为 `https://github.com/xjfyt/LumaPier/releases/download/<version>/<文件名>`。包名中的提交前缀取 `native.commit` 前 12 位，说明本身生成第八个附件 `RELEASE.zh-CN.md`。

从仓库根目录运行 `python3 -B .github/scripts/test_verify_source.py` 与 `python3 -B tools/test_github_release.py` 离线检查规则。只改[发布脚本](../../tools/github-release.py)、测试和[工作流](../../.github/workflows/lumapier-release.yml)时，主分支只跑回归。新清单与说明一起推送到 `master` 后核对 `stage` 结果。旧版桌面清单不能再次预检或发布。

### 3、核对预发行版

获得该版本发布授权且预检通过后，给同一提交推送与 `version` 完全一致的标签。标签任务重复验收，核对草稿中八份附件的名字、大小和摘要后发布预发行版，不设为最新稳定版。复核公开附件与 `BUILDINFO.json`。中断后仅补传草稿中缺失的附件，遇到不一致请先核实，保留已发布标签和历史附件。

[兼容启动器构建](01-windows.md) · [返回文档中心](../README.md)
