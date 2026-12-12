# LumaPier · 光渡

[中文使用指南](docs/README-ZH.md) · [Documentation](docs/README.md) · [Server and console](https://github.com/xjfyt/lumapier-server) · [License](LICENCE)

LumaPier pairs a small Windows configuration tool with the official **RustDesk 1.5.5 x64** client. Select a self-hosted server, check its management API, open the admin console or share a standard RustDesk configuration. RustDesk provides the desktop window, login, address book and remote sessions.

This repository retains the RustDesk source tree and history. The LumaPier launcher lives in [tools/lumapier-windows](tools/lumapier-windows/README.md). It uses the original RustDesk binaries and leaves the Rust and Flutter engines, signature checks and update trust unchanged.

[Windows launcher downloads](https://github.com/xjfyt/lumapier/actions/workflows/lumapier-windows.yml) · [Native Windows, macOS, Linux, Android and iOS builds](docs/06-build/02-source.md) · [Self-hosting guide](https://github.com/xjfyt/lumapier-server/blob/main/docs/02-getting-started/02-offline.md)

![Windows launcher with example server details](docs/assets/windows-launcher.png)

## Get started on Windows

1. Extract the complete LumaPier package. Keep `LumaPier.exe` and `runtime/` together. The launcher is currently in Chinese.
2. Open `LumaPier.exe` as a regular user. Load a trusted JSON or TXT profile, paste a RustDesk configuration string or enter the server details.
3. Verify the addresses and public key. Choose **检测 API** to check the service, **网页连接** for the browser client, **打开管理台** for administration or **启动 RustDesk** to open the desktop app. Browser sessions use HTTPS or a loopback address and require a separate sign-in.

The default mode starts RustDesk with `--no-server`. Its connection indicator can remain unready while login and address book access work. To register this device for incoming requests, exit RustDesk, select **同时注册本机为可连接设备** and confirm the launch.

Already using an installed client? Choose **复制配置串**, then import the configuration in **Settings → Network → ID/Relay Server**. Save your existing settings first. Profiles and exported strings contain recoverable server information. Keep them out of public issues, logs and distributions.

## Build and test

Use PowerShell 7.2 or later on Windows x64 with the .NET Framework 4.8 compiler. Run from the repository root.

```powershell
pwsh -NoProfile -STA -File ./tools/lumapier-windows/build.ps1 -Test
pwsh -NoProfile -STA -File ./tools/lumapier-windows/build.ps1 -Package
```

The first command builds and tests the launcher offline. The second also obtains the [official release](https://github.com/rustdesk/rustdesk/releases/tag/1.5.5), checks its SHA-256 and Authenticode signature, and creates a ZIP and checksum under `target/lumapierBuild/`. The archive contains the launcher, original runtime, guide and license. The locally compiled launcher is unsigned.

See the [build guide](docs/06-build/01-windows.md) and [validation record](docs/08-progress/01-changelog.md) for test coverage and remaining work.

## Project and upstream

- [LumaPier issues](https://github.com/xjfyt/lumapier/issues) and [contributor guidance](AGENTS.md) cover this fork.
- [RustDesk source baseline](https://github.com/rustdesk/rustdesk/tree/f8c0e7424c33d368f6ebae2a379c55099064316f) and [original README](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md) preserve the upstream build and platform references.
- [CrossDesk](docs/07-inspired/projects/crossdesk.md) inspired the way the launcher presents the management API round trip.

### Original RustDesk references

<a name="raw-steps-to-build"></a>[Build steps](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md#raw-steps-to-build) ·
<a name="how-to-build-with-docker"></a>[Docker build](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md#how-to-build-with-docker) ·
<a name="file-structure"></a>[Source layout](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md#file-structure) ·
<a name="snapshot"></a><a name="screenshots"></a>[Screenshots](https://github.com/rustdesk/rustdesk/blob/f8c0e7424c33d368f6ebae2a379c55099064316f/README.md#screenshots)

Use remote access only on devices you are authorized to manage. Preserve upstream notices and see the [GNU AGPL v3 license](LICENCE).

