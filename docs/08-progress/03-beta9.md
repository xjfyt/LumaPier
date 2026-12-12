# 光渡 LumaPier 客户端 v0.1.0-beta.9

> **状态** — CURRENT · 预发行版说明<br>
> **对应代码** — Windows 启动器 0.1.0，原生客户端基线 RustDesk 1.5.5<br>
> **维护提示** — 下载前核对版本页、构建来源、校验值和目标架构。<br>
> **最后验证** — 2026-12-13

## 一、选哪个包

Windows x64 首次试用建议下载 **[光渡中文启动器便携包](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-Windows-x64.zip)** 和[校验文件](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-Windows-x64.zip.sha256)。完整解压后打开 `LumaPier.exe`，按中文提示导入管理员提供的连接配置。默认仅从本机发起连接。包内 RustDesk 原版运行程序已签名，光渡启动器本身未签名。

下表是同一提交构建的 23 份原生测试文件，保留 RustDesk 界面，不含光渡启动器。选择系统、架构和一种合适的格式即可。

| 系统 | 下载 | 注意事项 |
| --- | --- | --- |
| Windows x64 | [ZIP](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-windows-x64-67559e8d35e2.zip) · [EXE](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-windows-x64-installers-67559e8d35e2.exe) · [MSI](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-windows-x64-installers-67559e8d35e2.msi) | 未做发行签名 |
| Windows ARM64 | [ZIP](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-windows-arm64-67559e8d35e2.zip) · [EXE](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-windows-arm64-installers-67559e8d35e2.exe) · [MSI](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-windows-arm64-installers-67559e8d35e2.msi) | 未做发行签名 |
| macOS Intel | [DMG](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-macos-x64-67559e8d35e2.dmg) · [ZIP](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-macos-x64-67559e8d35e2.zip) | 包内声明最低 macOS 10.14，未公证 |
| macOS Apple 芯片 | [DMG](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-macos-arm64-67559e8d35e2.dmg) · [ZIP](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-macos-arm64-67559e8d35e2.zip) | 包内声明最低 macOS 12.3，未公证 |
| Linux x86_64 | [DEB](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-linux-x64-67559e8d35e2.deb) · [RPM](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-linux-x64-67559e8d35e2.rpm) · [SUSE RPM](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-linux-x64-67559e8d35e2-suse.rpm) · [AppImage](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-linux-x64-appimage-67559e8d35e2.AppImage) | 按发行版选择 |
| Linux ARM64 | [DEB](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-linux-arm64-67559e8d35e2.deb) · [RPM](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-linux-arm64-67559e8d35e2.rpm) · [SUSE RPM](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-linux-arm64-67559e8d35e2-suse.rpm) · [AppImage](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-linux-arm64-appimage-67559e8d35e2.AppImage) | 按发行版选择 |
| Android | [ARM64](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-android-arm64-67559e8d35e2.apk) · [ARMv7](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-android-armv7-67559e8d35e2.apk) · [x64](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-android-x64-67559e8d35e2.apk) · [通用 APK](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-android-universal-67559e8d35e2.apk) | 测试签名，不用于商店发行 |
| iOS ARM64 | [未签名 IPA](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/LumaPier-ios-arm64-unsigned-67559e8d35e2.ipa) | 包内声明最低 iOS 15.0，真机需要自行签名 |

## 二、本次变化

- Windows 启动器提供管理台和网页连接入口。运行检测后可以本地查看诊断内容，再选择复制或另存为文本。
- 远控窗口、登录、地址簿、系统权限和连接确认沿用 RustDesk 原生行为。网页入口需要 HTTPS 或本机回环地址，首次进入需登录。
- 多平台客户端由本仓源码生成。文件名中的 12 位标识对应构建提交。启动器与源码包有各自的构建记录。

## 三、下载校验与升级

下载 [SHA256SUMS](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/SHA256SUMS) 和 [BUILDINFO.json](https://github.com/xjfyt/lumapier/releases/download/v0.1.0-beta.9/BUILDINFO.json)。前者列出本次上传的其余 27 份附件的摘要，不含清单自身和 GitHub 自动生成的源码归档。后者记录构建来源和提交。Windows 可在下载目录执行以下命令，核对两行中的 SHA-256。

```powershell
Get-FileHash -Algorithm SHA256 -LiteralPath .\LumaPier-Windows-x64.zip
Get-Content -LiteralPath .\LumaPier-Windows-x64.zip.sha256
```

先保存原客户端配置并退出正在运行的程序。将便携包完整解压到新目录。原生测试包沿用上游标识，建议使用独立测试设备，避免影响已安装的服务。不要公开包含预设的包或诊断原文。需要回退时，先退出试用版，再恢复上次的程序和配置。

## 四、验证范围

桌面端在对应架构上检查应用和窗口。Android 进行包校验，并在隔离模拟器验证 x64 APK 的安装、前台启动和卸载。iOS 已检查应用目录、版本和平台标记，未完成签名真机测试。各平台仍需分别验证真实会话、音视频、剪贴板、服务模式和升级。

[下载和首次使用](https://github.com/xjfyt/lumapier/blob/v0.1.0-beta.9/docs/02-getting-started/01-download.md) · [构建与验收](https://github.com/xjfyt/lumapier/blob/v0.1.0-beta.9/docs/06-build/02-source.md) · [配套服务端](https://github.com/xjfyt/lumapier-server/releases/tag/v0.1.0-beta.9)
