# LumaPier Windows 安装包

## 中文安装向导

在 Visual Studio 2022 开发者 PowerShell 中进入本目录。请使用独立的构建目录，预处理会改写 WiX 工程。示例中的发行目录须包含 LumaPier.exe 及其运行依赖，仓库根目录须保留 LICENCE。

~~~powershell
python preprocess.py --arp --app-name LumaPier --revision-version 0 -d ../../rustdesk
nuget restore msi.sln
msbuild msi.sln -p:Configuration=Release -p:Platform=x64 /p:TargetVersion=Windows10
~~~

- x64 构建输出在 Package/bin/x64/Release/zh-cn/Package.msi。ARM64 使用对应的平台参数和原生构建环境，预处理会运行目标程序读取版本和构建日期。
- 中文向导使用 Windows Installer 简体中文语言标识 2052，许可页包含中文说明及仓库中的 AGPL v3 英文原文。保留旧模板的英文构建流程。
- 默认安装至 %ProgramFiles%\LumaPier，系统应用列表、服务及快捷方式均按 LumaPier 注册。独立升级标识使原版 RustDesk 可继续保留，原版安装不会自动转换。
- 安装器仅维护 LumaPier 打印队列和端口。卸载后可保留系统共享的打印机和虚拟显示驱动。

## 上游工程参考

Use Visual Studio 2022 to compile this project.

This project is mainly derived from <https://github.com/MediaPortal/MediaPortal-2.git> .

## Steps

1. `python preprocess.py`, see `python preprocess.py -h` for help.
2. Build the .sln solution.

Run `msiexec /i package.msi /l*v install.log` to record the log.

## Usage

1. Put the custom dialog bitmaps in "Resources" directory. The supported bitmaps are `['WixUIBannerBmp', 'WixUIDialogBmp', 'WixUIExclamationIco', 'WixUIInfoIco', 'WixUINewIco', 'WixUIUpIco']`.

## Knowledge

### properties

[wix-toolset-set-custom-action-run-only-on-uninstall](https://www.advancedinstaller.com/versus/wix-toolset/wix-toolset-set-custom-action-run-only-on-uninstall.html)

| Property Name | Install | Uninstall | Change | Repair | Upgrade |
| ------ | ------ | ------ | ------ | ------ | ------ |
| Installed | False | True | True | True | True |
| REINSTALL | False | False | False | True | False |
| UPGRADINGPRODUCTCODE | False | False | False | False | True |
| REMOVE | False | True | False | False | True |

## TODOs

1. Start menu. Uninstall
1. custom options
1. Custom client.
    1. firewall and tcp allow. Outgoing
    1. Show license ?
    1. Do create service. Outgoing.

## Refs

1. [windows-installer-portal](https://learn.microsoft.com/en-us/windows/win32/Msi/windows-installer-portal)
1. [wxs](https://wixtoolset.org/docs/schema/wxs/)
1. [wxs github](https://github.com/wixtoolset/wix)
