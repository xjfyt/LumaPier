# 从下载到第一次打开 LumaPier 客户端

> **状态** — CURRENT · 桌面版 v0.1.4 下载、升级与历史选包指南<br>
> **对应代码** — [桌面客户端](../../desktop-gpui/README.md) · [桌面构建](../../.github/workflows/lumapier-gpui.yml) · [移动构建](../../.github/workflows/lumapier-source.yml) · [移动制品验收](../../.github/workflows/lumapier-verify.yml)<br>
> **维护提示** — 下载入口、包名、签名、安装行为或平台验证范围变化时更新本页。<br>
> **最后验证** — 2026-12-29（v0.1.4 桌面打包和手机入口按源码核对，先前双机实测见 2026-12-26）

## 一、选择适合设备的包

### 1、当前桌面客户端

正式包以[桌面版 v0.1.4 发行页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4)列出的附件为准。请同时下载该版本的 [SHA256SUMS](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4/SHA256SUMS)。[v0.1.3](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.3) 和更早的版本见[全部发行记录](https://github.com/xjfyt/LumaPier/releases)。

| 平台 | v0.1.4 桌面包 |
| --- | --- |
| Windows x64 | 任选[中文安装向导](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4/LumaPierSetup.exe)、[MSI](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4/LumaPier.msi) 或[免安装 ZIP](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4/LumaPier-windows-x64.zip) |
| macOS Apple 芯片 | [LumaPier-macos-arm64.zip](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4/LumaPier-macos-arm64.zip) |
| Linux x86_64 | [LumaPier-linux-x86_64.tar.gz](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4/LumaPier-linux-x86_64.tar.gz) |

**下载后先校验**　将下载文件的 SHA-256 与 `SHA256SUMS` 中的同名条目核对。Windows 在 PowerShell 运行 `Get-FileHash .\LumaPierSetup.exe -Algorithm SHA256`，macOS 用 `shasum -a 256 LumaPier-macos-arm64.zip`，Linux 用 `sha256sum LumaPier-linux-x86_64.tar.gz`。换用其他附件时替换文件名。摘要不一致或缺失时请勿运行。Windows 包没有发布者签名，macOS 应用仅有本地临时签名，未做发行公证。

**升级到 v0.1.4**

1. 先结束会话，由管理员备份站点、确认可恢复，再升级到 [LumaPierServer v0.1.4](https://github.com/xjfyt/LumaPierServer/releases/tag/v0.1.4)。服务端 beta.11 没有新版桌面登记和实时通道，无法直接建立桌面会话。新能力需要双方与站点共同支持。
2. 完全退出两台电脑上的旧客户端。Windows 默认关闭到托盘，需右键托盘图标选择「退出」。
3. 主控和被控都升级至 v0.1.4。Windows 任选安装向导、MSI 或在新目录完整解压 ZIP。安装版按当前用户安装，免安装包不注册协议，两者共用同一 Windows 用户的设置和身份。Mac 将 `LumaPier.app` 拖入「应用程序」。Linux 解压后运行 `LumaPier/bin/LumaPier`。
4. 重新启动，在「设置 → 常规」核对版本，在「设置 → 网络」核对站点。首次启动若未预填站点，按提示填写可信的 HTTPS 站点。如果电脑里保留了多个版本，可在 Windows 任务管理器通过「打开文件所在的位置」确认正在运行的程序。

**从 v0.1.3 升级后**　在「全部设备」或「收藏设备」按 Ctrl+F，Mac 按 ⌘F，可用名称或分段编号搜索。点设备名称查看详情，点「观看」只请求查看画面，点「进入桌面」请求控制。详见[本版升级说明](../08-progress/10-release-014.md)。先前的 [Windows 双机实测](../08-progress/07-desktop-lab.md)和[已知问题](../08-progress/09-known-issues.md)保留了当时的版本和测试条件。

**测试构建**

如需测试构建，从 [LumaPier 桌面构建](https://github.com/xjfyt/LumaPier/actions/workflows/lumapier-gpui.yml)选择可信的 `master` 提交，确认对应平台作业通过。在「制品」中下载对应条目，解开外层 ZIP，先对照 `SHA256SUMS` 核对准备使用的文件。

| 平台 | 测试构建制品 | 选择方式 |
|---|---|---|
| Windows x64 | `LumaPier-Windows` | 双击 `LumaPierSetup.exe` 打开中文安装向导。只想试用可解压 `LumaPier-windows-x64.zip` |
| macOS | `LumaPier-macOS` | 选适合本机架构的应用 ZIP |
| Linux | `LumaPier-Linux` | 选适合本机架构的 `.tar.gz` |

**实收画面小于预期**　打开「控制中心 → 显示屏 1」，核对「对方屏幕」和「当前画面」。v0.1.1 被控端共享 16:9 主屏时最高传 1600 × 900。v0.1.2 可能在拥堵时自动降低分辨率。v0.1.3 保留所选分辨率档位，但不会放大原屏，单帧仍超限时也可能缩小。若已收到 1080p 而小字模糊，切到「窗口 → 实际大小」核对。详见[控制中心与连接质量](../../desktop-gpui/README.md)。

**开始连接**　各台电脑用同一个账号登录，在「开始协助」查看本机 ID，在「我的设备」选择另一台在线电脑。Windows 和 macOS 可发起和接收协助，Linux 仅可发起。三平台均可在两端空闲时收发文件。发送端一次可选 1 至 32 个非空普通文件，每个最多 64 MiB，接收方逐个确认。

**保留登录状态**　从 v0.1.1 升级需要先登录一次。Windows 和 macOS 默认开启「保持登录」，后续覆盖安装前退出程序即可。保留原系统用户、配置和系统凭据库，重启后会向服务端核验会话。新版站点支持的桌面专用会话在使用时自动续期，连续 30 天未使用需重新登录。旧站点或管理台确认的网页授权仍按原时限。退出登录或安全锁定会清除保存的登录信息。

**Mac 被控权限**　将 `LumaPier.app` 拖入「应用程序」后再启动。打开「设置 → 安全 → Mac 权限」，按需分别允许录屏和键鼠控制。若升级后显示「仅可观看」，请核对键鼠控制许可并重新检测。系统版本对应的权限名称及故障排查见[桌面使用说明](../../desktop-gpui/README.md)。

### 2、配套移动预发行版

[移动端 v0.1.4-beta.1](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.4-beta.1) 提供四种 Android APK 和一份 iOS IPA。按[移动版选包说明](../08-progress/11-beta1.md)选择架构，或直接下载 [Android 通用 APK](https://github.com/xjfyt/LumaPier/releases/download/v0.1.4-beta.1/LumaPier-android-universal-886c79f6142d.apk)。桌面正式包不含手机应用。移动包请按该预发行版自己的 `SHA256SUMS` 和 `BUILDINFO.json` 检查摘要与构建来源。Android APK 使用临时测试签名，可能无法覆盖安装旧版。iOS IPA 未签名，不能直接安装到真机。

- **手机连接 Windows**　手机从「连接电脑」登录同一 HTTPS 站点和账号，点电脑名称选择观看、操作或只读副屏。副屏仅显示电脑选定的独立扩展屏。新建虚拟副屏需先启用 RustDeskIddDriver。
- **Windows 连接 Android**　手机登录后退出搜索，在「我的电脑」打开「允许电脑连接」，复制本机 ID 并保持接听页在前台。电脑在「开始协助」输入该 ID，核对后选择模式。每次请求都需手机确认，通知可用后再接受系统屏幕共享请求。控制还需 Android 7 及以上、整屏共享和无障碍服务 LumaPier Input。

以上功能需配套的 Windows 桌面端和站点。真机双向控制和虚拟屏插拔尚未完整验证，具体授权与限制见[手机连接与无线副屏](../10-developer-api/01-client.md)。

### 3、历史桌面包与旧版移动包

以下表格和后续旧桌面使用说明适用于 [beta.11](../08-progress/06-beta11.md) 等历史版本。beta.11 的 Windows EXE 是安装程序，[beta.10](../08-progress/05-beta10.md) 的 EXE 是便携版。新版移动包另见[移动构建与校验](../06-build/02-source.md)。

先在[LumaPier 预发布页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.11)查找附件。除启动器外，从本仓源码生成的文件都在平台和架构后带有 12 位提交号。例如选择通用安卓包时，查找以 `LumaPier-android-universal-` 开头、以 `.apk` 结尾的文件。

| 设备 | 怎样看架构 | 在发行附件中选什么 |
|---|---|---|
| Windows | 「设置 > 系统 > 关于」中的系统类型，区分 x64 与 ARM64 | 原生包前缀为 `LumaPier-windows-x64` 或 `LumaPier-windows-arm64`。安装选含 `-installers` 的新版 EXE 或 MSI。便携试用选带提交号的 ZIP。仅需独立中文启动器和官方原版时选 `LumaPier-Windows-x64.zip` |
| Mac | 「关于本机」显示 Apple 芯片选 ARM64，显示 Intel 选 x64 | `LumaPier-macos-arm64` 或 `LumaPier-macos-x64` 开头的 DMG 或 ZIP。初次安装可选 DMG |
| Linux | 终端运行 `uname -m`，`x86_64` 对应 x64，`aarch64` 对应 ARM64 | `LumaPier-linux-x64` 或 `LumaPier-linux-arm64` 开头的文件。单文件试用选 AppImage，安装时根据发行版选 DEB、RPM 或 SUSE RPM |
| Android | 按设备的系统架构选择 APK，专用包下载量更小 | `arm64-v8a` 选 `-arm64`，`armeabi-v7a` 选 `-armv7`，`x86_64` 选 `-x64`。不确定时选 `LumaPier-android-universal` 开头的通用包 |
| iPhone 或 iPad | 普通用户请向管理员索取已签名的测试版本或 TestFlight 邀请 | `LumaPier-ios-arm64-unsigned` 开头的 IPA 供开发者检查，无法直接安装到设备 |

## 二、下载并核对文件

### 1、从 beta.11 历史发行页下载

1. 确认[发行页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.11)所属仓库为 `xjfyt/LumaPier`，标签为 `v0.1.0-beta.11`。展开「附件」（`Assets`），阅读该版本的中文说明 `RELEASE.zh-CN.md`。GitHub 自动生成的「源代码」（`Source code`）压缩包用于开发，里面没有可直接启动的程序。
2. 选择上表中的文件。带启动器的 ZIP 同时下载 `LumaPier-Windows-x64.zip.sha256`。下载原生客户端时，同时取得 `SHA256SUMS` 和 `BUILDINFO.json`，对照所选文件名核实构建来源。暂未列出所需附件时，可改用下节的测试制品。
3. 在下载目录核对所选文件的 SHA-256。Windows 用户在 PowerShell 中运行 `Get-FileHash -Algorithm SHA256 -LiteralPath '文件名'`，macOS 用户在终端运行 `shasum -a 256 '文件名'`，Linux 用户运行 `sha256sum '文件名'`。将命令中的“文件名”替换成下载文件的完整名称。手机用户可先在电脑核对 APK，再传到自己的测试设备。
4. 将计算出的 64 位十六进制值与 `.sha256` 或 `SHA256SUMS` 中同名文件的值比较，忽略大小写。找不到对应文件名或数值不同时停止使用。校验通过后，直接按第三节操作。

发行标签、启动器和远程桌面程序独立编号。这一批的标签为 `v0.1.0-beta.11`，启动器诊断中显示 `0.1.0`，随包的官方 RustDesk 显示 `1.5.5`。原版签名仅覆盖官方便携程序，LumaPier 启动器和重新打包的 ZIP 均无 LumaPier 发布者签名。摘要一致只能确认文件内容与清单相符。

### 2、从持续集成任务下载测试包

1. 登录有仓库读取权限的 GitHub 账号。桌面客户端使用第一节的独立构建。手机和平板请从[移动端源码构建](https://github.com/xjfyt/LumaPier/actions/workflows/lumapier-source.yml)下载。
2. 核对 `master` 提交并确认目标作业通过。移动端可按上表的文件名前缀选择。找不到下载按钮时检查[登录和读取权限](https://docs.github.com/zh/actions/how-tos/manage-workflow-runs/download-workflow-artifacts)。过期后应选新的已验证构建。
3. 解开 GitHub 下载的外层 ZIP。移动包里有 `build.json` 和 `SHA256SUMS`，按[移动端校验步骤](../06-build/02-source.md)核对。摘要不一致或文件缺失时停止使用。

## 三、历史桌面包和移动端的首次启动

**操作前确认**　先退出正在使用的 RustDesk，保存原服务器设置，确认当前没有会话。试用源码包宜选单独的测试设备。原生程序可能自动使用已有或构建预设的站点，连接前先核对服务器地址和公钥。只想离线查看界面时，请在断网的测试环境打开。

**便携版转安装版**　Windows 安装版以系统服务的站点配置为准。新建服务会使用包内预设，首次同步时可能覆盖便携版自选站点。使用其他站点时，请先在便携版「设置 → 网络 → ID/中继服务器」导出服务器配置，安装后在相同位置解锁并导入，核对地址和公钥。请勿复制整份账户配置到服务目录。

**影响范围**　运行[新版 Windows 安装 EXE](../../res/setup/setup.cpp) 或安装 [Windows MSI](../../res/msi/Package/Components/RustDesk.wxs)、[Linux DEB](../../res/DEBIAN/postinst) 或 RPM 可能创建并启动系统服务，影响整台设备。未经设备所有者同意不要安装，也不要接受不明连接请求。若系统提示无法验证发布者，请保留系统保护并向管理员核实来源和签名。

### 1、beta.11 Windows 原生客户端

1. 在「设置 > 系统 > 关于」确认系统类型。普通 x64 电脑选 `LumaPier-windows-x64-installers-<提交号>.exe`，ARM64 选 `LumaPier-windows-arm64-installers-<提交号>.exe`。双击打开中文向导，确认安装目录和快捷方式。管理员也可单独分发同版 MSI。只运行一种即可。
2. 默认目录是 `%ProgramFiles%\LumaPier`，程序名为 `LumaPier.exe`。在「已安装的应用」核对 LumaPier。若选择创建开始菜单快捷方式，从该入口打开。只想试用时，完整解压带提交号的原生 ZIP，双击 `LumaPier\LumaPier.exe`，保留同目录的运行文件。
3. 进入「设置 > 网络 > ID/中继服务器」。若构建含预设且首次启动时本机没有相关配置，核对站点即可。要使用其他站点，按下文核对四个字段。原版 RustDesk 的账号凭据不会自动迁移。
4. 打开「设置 > 账户」。若站点启用了单点登录，选择对应的身份源。也可以选择「在浏览器中授权登录」，核对站点后完成网页确认，保持客户端登录框打开。若未自动打开浏览器，将授权链接复制到自己信任的浏览器，切勿转发。已有账号需要绑定身份时，先在站点的个人中心完成绑定。

   使用已绑定的身份源时，如果站点要求二步验证，请在浏览器授权后返回客户端。按提示输入验证器的 6 位动态码，或查收邮件并输入 6 个字符的验证码。输入完整后会自动提交，验证通过才会登录。动态码已用过时，请等待下一组。取消会结束本次登录，重新登录需再次发起授权。若旧版服务端提示必须在控制台验证，请使用「在浏览器中授权登录」。

5. 在「我的设备」选择目标，点击「进入桌面」发起连接。只需查看时选「观看模式」。若要在观看和操控之间切换，请先断开同设备现有桌面连接，再选择另一种模式。点击「快速启动」中的加号，为当前设备添加常用操作。没有设备时，从「远程协助 > 开始协助」输入对方 ID。可用操作取决于平台、管理员策略和对方授权。

被控端如需设置固定连接密码，去掉首尾空白后至少输入 7 个字符，无需强制包含大写字母。建议使用每台设备独有的长密码。此项不改变账户登录密码和一次性密码策略。

### 2、带 LumaPier 启动器的 Windows 包

1. 将核对过的 `LumaPier-Windows-x64.zip` 完整解压到新目录，保留 `LumaPier.exe` 和 `runtime` 的相对位置。
2. 用普通用户双击 `LumaPier.exe`。看到下图窗口和右上角的「已校验」后，按[中文使用指南](../README-ZH.md)导入管理员提供的配置，检测 API 并确认启动。
3. 出现 RustDesk 主窗口即完成首次启动。默认仅从本机发起连接，底部的「未就绪」不能单独判断登录是否可用。

![LumaPier 启动器，左侧可打开配置文件，右侧可选择启动 RustDesk 或网页连接](../assets/windows-launcher.png)

图中是演示配置。请勿将真实配置、设备编号、口令或完整窗口截图发到公开位置。

### 3、其他原生客户端

| 平台 | 安装或试用 | 怎样确认打开成功 |
|---|---|---|
| macOS | 双击 DMG，将 RustDesk 拖到「应用程序」，推出磁盘映像，再从「应用程序」打开。若系统拦截未公证版本，请联系管理员索取已签名版本 | 出现 RustDesk 主窗口。需要让对方控制这台 Mac 时，再查阅[权限说明](https://rustdesk.com/docs/en/client/mac/) |
| Linux | 试用 [AppImage](https://docs.appimage.org/introduction/quickstart.html) 时允许该文件作为程序执行，再双击打开。要装到系统中，请用软件管理器打开对应包，Debian、Ubuntu 选 DEB，Fedora 选普通 RPM，openSUSE 选 `-suse.rpm` | 从应用菜单打开 LumaPier 或启动 AppImage，看到主窗口 |
| Android | 在已获授权的测试设备上打开校验过的 APK，按系统提示安装。若设备策略禁止安装，请联系管理员 | 打开 LumaPier，看到主界面即可，首次查看无需启用被控服务 |
| iOS | 只有未签名 IPA 时请停在此处。已收到有效测试邀请的用户可按 [TestFlight](https://developer.apple.com/testflight/) 提示安装 | 由测试人员在获授权的设备上确认。本项目未做真机验收 |

### 4、自建服务器和网页接入

桌面端打开「设置 > 网络 > ID/中继服务器」，移动端打开「设置 > ID/中继服务器」。从 LumaPierServer 管理台「运行总览 > 客户端接入」核对四个字段。

| 字段 | HTTPS 部署示例 |
|---|---|
| ID 服务器 | `desk.example.org:21116` |
| 中继服务器 | `desk.example.org:21117`。iOS 隐藏此项，由 ID 服务下发 |
| API | `https://desk.example.org`，无需追加 `/api` 或本机管理端口 |
| Key | 该站点提供的 Base64 服务器公钥。勿填写账号密码、登录令牌或服务器私钥 |

手机使用服务器实际可达的域名，`127.0.0.1` 只会访问手机本身。移动端粘贴导入使用原始配置串，可能切换站点并退出旧账号。扫码时使用站点生成的接入二维码。用 Android 作为被控端前需要设备持有人确认服务、录屏与相应输入授权。iOS 包面向主控，当前提供开发用未签名 IPA。

网页用户打开站点的 `/webclient/`，用客户端账号登录，核对目标后发起请求。若网页工具栏提供「本机输入法」，需要在主控电脑上选词时先打开它，再切换本机输入法并输入。关闭该选项可恢复按键透传。此功能随 LumaPierServer 的网页客户端部署。桌面、手机和网页均需具备相应授权。看到主窗口仅说明应用已启动，登录、设备在线和被控方同意需分别确认。

## 四、历史版本的更新、退出与卸载

- **旧版 RustDesk 换版本前**先退出账户并保存要保留的设置。旧版 Windows 安装可能仍名为 RustDesk，卸载前核对应用路径、服务和版本。其他平台仍可能使用原应用标识。Android 各次构建的临时签名可能不同，出现无法覆盖安装时请换用独立测试设备，不要为安装测试包删除正在使用的版本。
- **便携版**先从托盘或菜单完全退出程序，再移除本次解压目录或 AppImage。确认目录中没有需要保留的私有配置。移除这些文件不会一并清理原版的用户设置。
- **已安装版本**请从 [Windows 已安装的应用](https://support.microsoft.com/en-us/windows/apps/uninstall-or-remove-apps-and-programs-in-windows)、[Mac 应用程序](https://support.apple.com/en-cn/guide/mac-help/mh35835/mac)、Linux 软件管理器、[Android 应用管理](https://support.google.com/android/answer/2521768?hl=zh-Hans)或 iOS 系统应用管理中卸载。卸载前确认对象和影响，避免中断他人的协助会话。

## 五、交给其他人使用之前

[beta.10](../08-progress/05-beta10.md) 的 Windows、Linux 和 macOS 双架构主程序均已在托管运行器通过离线窗口检查。Android x64 已在 Android 14 模拟器中验证安装、启动和卸载。iOS 只检查未签名 IPA。以上测试不覆盖桌面安装或升级、手机真机和远程会话。beta.11 增加 Windows 静默安装、服务注册和卸载检查，结果见[独立验收](https://github.com/xjfyt/LumaPier/actions/runs/50722517196)。各次构建与独立验收结果请看[验证记录](../06-build/02-source.md)。

计划正式分发时，管理员还要按渠道准备发布身份和签名，并安排安装、升级和卸载测试。

| 平台 | 正式分发前需落实 |
|---|---|
| Windows | LumaPier 启动器和源码产物没有 LumaPier 发布者签名。发行方应给 EXE、MSI 使用受信任的[代码签名和时间戳](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool)。包内官方原版的签名仅覆盖其自身 |
| macOS | 站外分发通常要用自己的 [Developer ID](https://developer.apple.com/help/account/certificates/create-developer-id-certificates/) 签名并完成[公证](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution) |
| Linux | 按发行渠道管理软件包和仓库的签名密钥，例如 [APT 仓库签名](https://manpages.debian.org/bookworm/apt/apt-secure.8.en.html)。校验文件摘要不能证明发布者身份 |
| Android | 使用自有应用标识及可持续升级的[发布签名](https://developer.android.com/studio/publish/app-signing)，妥善保管签名材料。当前 APK 使用临时调试证书 |
| iOS | 由开发者配置自己的应用标识、证书和[描述文件](https://developer.apple.com/help/account/provisioning-profiles/create-an-app-store-provisioning-profile/)，再选择适用的测试或分发渠道 |

[返回文档中心](../README.md)
