# 多平台客户端源码构建

> **状态** — CURRENT · 现行 GitHub Actions 测试构建<br>
> **对应代码** — [源码构建](../../.github/workflows/lumapier-source.yml) · [构建目标与打包](../../.github/scripts/lumapier_source.py) · [独立验收](../../.github/workflows/lumapier-verify.yml) · [来源与摘要验证](../../.github/scripts/verify_source.py)<br>
> **维护提示** — 调整平台、工具链、上游补丁、安装包格式、签名方式或发布条件时更新本页，按影响范围重跑验证。<br>
> **最后验证** — 2026-12-21

[LumaPier 多平台源码构建](https://github.com/xjfyt/LumaPier/actions/workflows/lumapier-source.yml)从选定提交编译 Rust 和 Flutter，新版 Windows 原生程序、安装目录和服务使用 LumaPier 名称。自定义名称与标志保持原样。带 LumaPier 启动器、可导入服务器配置的官方原版 Windows 包请看 [Windows 分发](01-windows.md)。

Windows 作业先构建 `LumaPier.exe` 和运行库，再用 [WiX 配置](../../res/msi/Package/Package.wxs)生成中文 MSI。最后由[安装程序](../../res/setup/setup.cpp)内嵌同一份 MSI，用户双击 EXE 时直接进入安装向导。便携 ZIP 的入口为 `LumaPier/LumaPier.exe`。原版 DLL 文件名保留，避免破坏运行时加载。管理员自动部署时可在已提权的进程中传入 `/quiet /norestart`。此模式不启动托盘界面，返回 Windows Installer 的结果码。EXE 与同版 MSI 共用一个卸载项。

## 一、选一次构建

在 GitHub Actions 中打开「多平台源码构建」（`LumaPier source builds`），点击「运行工作流」（`Run workflow`）。后续需要独立验收时选择 `master`。保留默认目标 `all` 会构建全部 11 个目标，包括未签名的 iOS 包。按需构建时在 `targets` 填下表的目标，用空格或英文逗号分隔。例如 `windows-arm64,linux-x64` 只构建这两个架构和必要的依赖。

推送到 `master` 的改动涉及原生源码、Flutter、依赖、资源或相关构建脚本时，工作流自动使用[构建清单](../../.github/lumapier-targets.txt)。清单默认 `all`，包含桌面、Android 和 iOS。改动清单本身也会触发，清单缩小后会持续生效，临时选包建议用手动输入。只改普通文档、验收清单、发行清单或标签不会重新构建原生包，拉取请求也不会触发。有权限的维护者可选择「重新运行失败的作业」（`Re-run failed jobs`）重试同一提交。修正源码后应对新提交启动构建，避免重复运行旧代码。

| 平台 | 目标 | 构建产物 |
|---|---|---|
| Windows | `windows`、`windows-x64`、`windows-arm64` | 含 Flutter 运行文件的 ZIP，另有中文安装 EXE 和 MSI |
| macOS | `macos`、`macos-x64`、`macos-arm64` | 保留应用目录结构的 ZIP 和 DMG |
| Linux | `linux`、`linux-x64`、`linux-arm64` | DEB、RPM、SUSE RPM。另用本次构建的 DEB 制作 AppImage |
| Android | `android-arm64`、`android-armv7`、`android-x64` | 对应 ABI 的测试 APK |
| Android 通用 | `android`、`android-universal` | 先编译上述三个 ABI，再汇总本轮的原生库生成通用 APK |
| iOS | `ios`、`ios-arm64`、`ios-arm64-unsigned` | 未签名 IPA，供检查应用结构和后续自有签名使用 |

所有目标在 `plan` 阶段先用 `rustc --edition=2021 --test` 分别运行连接路径分类、播放队列与解码速率、采集回执和心跳调度的独立用例。检查非空后才启动平台作业。

Linux x64 在原构建容器内执行两组回归。先用 `rustc --edition=2021 --test` 编译[权限限制模块](../../src/server/managed_permissions.rs)，核对禁止项不会开启本地能力、只有受限开关被锁定这两项用例均存在，再运行该模块的全部测试。此项不等同于完整的 Rust 工作区测试。随后复用同一套 Flutter 3.24.5、桥接文件和锁定依赖，在 `flutter` 目录执行 `flutter test --no-pub --timeout 60s`，自动纳入 `test` 目录中的 `*_test.dart`。组件与逻辑测试检查请求同意、菜单防误触、等待首帧、切换远程标签、移动输入和默认品牌等行为，不发起真实远控会话。

## 二、下载和核对

### 1、发行页的单个文件

在 [`v0.1.0-beta.10` 预发布页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.10)按[平台指南](../02-getting-started/01-download.md)选择附件。下载个别文件时，仅对照 `SHA256SUMS` 中的同名条目比较摘要。使用全清单命令校验部分下载会提示其他文件缺失。

发行附件中的 `BUILDINFO.json` 分别记录发行和构建来源。核对原生包时，将文件名中的 12 位提交号与 `runs.native.commit` 的前 12 位比较。带 LumaPier 启动器的 ZIP 从 `runs.launcher` 对应的任务取得，发行标签对应的提交见 `revision`。三个提交可以不同。

### 2、持续集成任务的完整制品

1. 在运行页面确认提交、目标和作业结果。打开「制品」（`Artifacts`），按 `LumaPier-目标` 选择制品并解压下载的外层 ZIP。Windows 安装包在带 `-installers` 后缀的条目中，AppImage 在带 `-appimage` 后缀的条目中。桥接文件、辅助 DLL 和 `native-android-*` 属于中间产物。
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

### 1、用一个运行编号复验全平台

1. 等待主分支源码构建全部成功，从构建网页地址中复制 `/actions/runs/` 后的数字。使用同一轮已有制品时无需重新编译。
2. 打开[制品独立验收](https://github.com/xjfyt/LumaPier/actions/workflows/lumapier-verify.yml)，选择 `master`，在 `run_id` 填写构建编号，保留 `targets` 默认值 `full`。本次验收包含常规包检查、Windows 窗口最小化和恢复、双架构 macOS 窗口、两种 Linux 架构上各四种包的窗口，以及 Android x64 和通用 APK 的两个离线模拟器。
3. 确认 `plan` 及 11 个 `Full 运行编号 / 目标` 作业全部成功。不同目标并行执行，个别失败可以在该轮点「重新运行失败的作业」。构建和验收各触发一次，构建结束时不会自动启动验收。

需要保留用于发布的版本记录时，第 2 步改为在[验收清单](../../.github/lumapier-verify.txt)写一行「构建运行编号 空格 full」，单独推送到 `master`。无需再手动运行一次。该清单和构建清单各自触发不同的工作流，同次推送修改两份清单会并行启动，验收不会等待刚开始的新构建。

完整验收只接受本仓 `master` 上已经成功结束的源码构建。计划阶段核对 15 份最终归档的名称、运行编号、提交、非空大小、有效期和摘要格式，输出每份归档的编号和 SHA-256。缺包、同名重复、归档已过期或来源不符时停止。下载时再由 GitHub Actions 核对外层归档摘要，解压后核对 `build.json` 中的仓库、提交、运行编号和目标，逐个复算清单里的 SHA-256。缺失、额外或变动的文件会导致验收失败。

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

`full` 和带 `-formats`、`-avd`、`-ui` 后缀的目标须单独填写，不能与其他目标组合。单项验收适合定位问题，不替代发布时要求的完整验收。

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

[上游 Flutter 工作流](../../.github/workflows/flutter-build.yml)提供版本和构建步骤基线。LumaPier 工作流仅选择编译、校验和打包步骤。桥接文件由 GitHub CI 的 [bridge.yml](../../.github/workflows/bridge.yml) 生成，保留上游固定的生成器和两套 Flutter 依赖锁。不要在本机运行桥生成器。

工具链或版本变化时，先核对 `Cargo.toml`、`flutter/pubspec.yaml`、子模块版本、vcpkg 基线、Flutter 引擎摘要和 `.github/patches/`。跨架构问题优先检查对应矩阵的第一个失败步骤。Windows 安装包失败时可能已有通过架构检查的 ZIP。AppImage 依赖同轮的 Linux 包，通用 APK 依赖全部三个 Android ABI。

## 六、预发行版验收与发布

完整验收读取打包后的显示名称。Android 的四种 APK 通过 `aapt` 核对默认应用标签，macOS 的 DMG、ZIP 与 iOS 的 IPA 通过 `Info.plist` 核对 `CFBundleDisplayName`。Linux 的 DEB、RPM 核对菜单和链接处理程序的名称为 LumaPier，保留 `rustdesk` 链接协议。AppImage 的外部名称由兼容打包配方生成，保留 `rustdesk`。操作系统名称检查不替代离线窗口与安装测试。

### 1、收齐三次运行记录

先在 `master` 运行一次 `all` 源码构建。成功后按第三节单独推送[验收清单](../../.github/lumapier-verify.txt)，用一次 `full` 验收覆盖 11 个目标。另选一轮[Windows 启动器构建](01-windows.md)。三次运行都须来自本仓主分支，已结束且成功，所选提交都要包含在待发布提交的历史中。

后续版本的[发布清单](../../.github/lumapier-release.json)在 `runs` 中只填下表三项。每个 `id` 是对应运行的正整数编号，`commit` 是该次运行的 40 位小写提交号。`artifacts` 以制品名为键，值为 GitHub 外层 ZIP 的 `sha256:` 加 64 位小写十六进制摘要。不要填包内文件的摘要。

| 记录 | 必填字段 | 来源要求 |
|---|---|---|
| `native` | `id`、`commit`、`artifacts` | 源码构建，可由推送或手动触发。11 份主制品、2 份 Windows 安装包制品、2 份 Linux AppImage 制品，共 15 份 |
| `full` | `id`、`commit` | 推送触发的完整验收。填写验收本身的编号，验收提交中的选择内容必须为 `<native.id> full` |
| `launcher` | `id`、`commit`、`artifacts` | 启动器打包，可由推送或手动触发。只填 `LumaPier-Launcher-Windows-x64` |

[发布脚本](../../tools/github-release.py)要求该轮验收恰有 `plan` 和 11 个 `Full <native.id> / <目标>` 作业，均属于 `full.id` 和 `full.commit` 且全部成功。下面列出作业名中的目标，不使用平台别名。

| 平台 | 目标 |
|---|---|
| Windows | `windows-x64`、`windows-arm64` |
| macOS | `macos-x64`、`macos-arm64` |
| Linux | `linux-x64`、`linux-arm64` |
| Android | `android-arm64`、`android-armv7`、`android-x64`、`android-universal` |
| iOS | `ios-arm64-unsigned` |

仅 `v0.1.0-beta.9` 沿用历史的 `all`、`macos-ui`、`android-x64-avd` 三轮记录。后续版本不接受拼接单项结果、手动验收记录或混填两种格式。

### 2、判断需要重跑哪一轮

- 原生源码、构建清单、打包脚本或源码构建工作流有变化，重新构建并验收。原生提交必须在验收提交的历史中。原生归档若在完整验收创建后被重新上传，即使沿用同一构建编号，也要新建一轮完整验收。
- 只改独立验收工作流或其专用脚本，可以复用有效的原生制品。用新验收提交重新触发 `full`，确保验收代码与待发布版本一致。
- 启动器目录、随包说明、`LICENCE` 或启动器工作流变化，重新选取匹配的启动器包。仅更新发布清单和中文版本说明无需重新编译原生程序。

### 3、核对版本说明与候选附件

在清单的 `version` 填写 `v主版本.次版本.补丁号-beta.N`，各段都使用数字。每个新版本在 `docs/08-progress/` 下新增唯一的 `两位序号-betaN.md`。例如 `v0.1.0-beta.10` 对应文件名末尾的 `-beta10.md`。保留历史文件，按[文档约定](../00-doc-rules.md)更新索引。正文写明完整版本号，至少包含「一、」和「二、」两章。

用 Markdown 直接链接 `https://github.com/xjfyt/LumaPier/releases/download/<版本>/<文件名>` 下的 27 个文件，包含 23 份原生文件、启动器 ZIP 和同名校验文件、`BUILDINFO.json`、`SHA256SUMS`。原生文件名保留 `native.commit` 的前 12 位。说明本身生成第 28 个附件 `RELEASE.zh-CN.md`，无需在说明内链接自身。

### 4、区分脚本回归、预检与发布

1. 在仓库根目录运行 `python3 -B tools/test_github_release.py` 离线检查规则。仅修改发布脚本、测试或[发布工作流](../../.github/workflows/lumapier-release.yml)时，主分支作业只跑回归，不重新下载历史制品。
2. 将清单和对应说明一起推送到 `master`，或在该分支手动运行「LumaPier 预发行版」。确认 `stage` 步骤已执行并成功。预检核对来源、代码差异、16 份未过期归档的大小和摘要、原生包版本和内部文件、启动器白名单以及说明链接。制品过期时重新取得对应构建和验收记录。
3. 获得该版本发布授权且预检成功后，给已检查的同一提交推送与 `version` 完全一致的标签。标签作业重跑回归和预检。只有草稿 28 份附件的名称、大小及摘要均与清单相符时，才使用 [GitHub CLI](https://cli.github.com/manual/gh_release_edit) 标为预发行版，不设为最新稳定版。
4. 再次核对公开附件与 `BUILDINFO.json`。中断后可对同一标签重跑，草稿仅补传缺项。遇到未完成的上传或已有文件不一致时，先核实草稿，不覆盖已有附件。

列表出现延迟时，脚本会保留[创建草稿](https://docs.github.com/en/rest/releases/releases#create-a-release)返回的编号，分次等待并核对同一标签。等待合计 30 秒后仍未找到时会停止。在 Releases 页核实草稿、版本标签和提交后，重跑该次发布的失败作业即可。不要移动已发布的标签或重复创建同名草稿。

[Windows 启动器构建](01-windows.md) · [按平台下载](../02-getting-started/01-download.md) · [返回文档中心](../README.md)
