# 多平台客户端源码构建

> **状态** — CURRENT · GitHub Actions 测试构建<br>
> **对应代码** — [构建工作流](../../.github/workflows/lumapier-source.yml) · [目标选择和校验](../../.github/scripts/lumapier_source.py) · [桥接工作流](../../.github/workflows/bridge.yml)<br>
> **维护提示** — 调整平台、工具链、上游补丁、安装包格式或签名方式时更新本页，按架构重跑验证。<br>
> **最后验证** — 2026-12-13

[打开 LumaPier source builds](https://github.com/xjfyt/lumapier/actions/workflows/lumapier-source.yml)。此流程从选定提交编译 Rust 和 Flutter，应用内沿用 RustDesk 名称、安装标识和界面。带光渡启动器、可导入服务器配置的官方原版 Windows 包请看 [Windows 分发](01-windows.md)。

## 一、选一次构建

在 Actions 中选择 **LumaPier source builds → Run workflow**，选择提交所在的分支或标签，在 `targets` 填写下表的目标。可用空格或英文逗号分隔。例如 `windows-arm64,linux-x64` 只构建这两个架构和必要的依赖。默认选择 `windows macos linux android`，`all` 额外包含 iOS。

也可将目标写入[构建清单](../../.github/lumapier-targets.txt)。推送到 `master` 的改动包含这个文件时触发构建。其他代码、文档、标签和拉取请求不会单独触发这份工作流。对同一提交重试失败作业时使用 Actions 的 **Re-run failed jobs**。修正源码后应对新提交启动构建，避免重复运行旧代码。

| 平台 | 目标 | 计划产物 |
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

## 三、签名和试用边界

- 工作流只申请仓库内容读取权限。它不调用上游发布工作流，不使用发布证书，不上传 GitHub Releases，也不修改客户端的官方更新信任。
- Windows 源码包没有光渡发布者签名。macOS 包没有开发者分发签名和公证。首次试用请选择隔离环境，保留原有安装和配置。
- Android 使用各构建机临时生成的调试证书签署 release 模式的 APK，签名可随运行和作业改变。现有官方包或其他构建的同包名应用可能不接受覆盖安装。优先在空白模拟器或独立测试设备验证。
- iOS 的未签名 IPA 不能直接用于真机安装或商店发布。需要开发者自行准备合法的签名和描述文件。手动构建时选择 `all` 或 `ios-arm64` 可纳入 iOS。

## 四、维护与排查

[上游 Flutter 工作流](../../.github/workflows/flutter-build.yml)提供版本和构建步骤基线。光渡工作流仅选择编译、校验和打包步骤。桥接文件由 GitHub CI 的 [bridge.yml](../../.github/workflows/bridge.yml) 生成，保留上游固定的生成器和两套 Flutter 依赖锁。不要在本机运行桥生成器。

工具链或版本变化时，先核对 `Cargo.toml`、`flutter/pubspec.yaml`、子模块版本、vcpkg 基线、Flutter 引擎摘要和 `.github/patches/`。跨架构问题优先检查对应矩阵的第一个失败步骤。Windows 安装包失败时可能已有通过架构检查的 ZIP。AppImage 依赖同轮的 Linux 包，通用 APK 依赖全部三个 Android ABI。

[返回文档中心](../README.md)
