# Windows 构建与验证

> **状态** — CURRENT · 现行本地构建和托管持续集成<br>
> **对应代码** — [构建脚本](../../tools/lumapier-windows/build.ps1)、[测试](../../tools/lumapier-windows/Tests.cs)、[专用 CI](../../.github/workflows/lumapier-windows.yml)<br>
> **维护提示** — 更新工具链、上游版本、制品清单或工作流触发策略时重跑相关步骤。<br>
> **最后验证** — 2026-12-20（本轮相关改动，历史验收按原日期）

## 一、构建入口

在 Windows x64 上使用 PowerShell 7.2 或更高版本及 .NET Framework 4.8 的 C# 编译器。从仓库根目录选择以下命令。只构建 LumaPier 接入工具无需下载 Flutter、编译 Rust 或初始化子模块。

```powershell
pwsh -NoProfile -STA -File ./tools/lumapier-windows/build.ps1 -Test
pwsh -NoProfile -STA -File ./tools/lumapier-windows/build.ps1 -Bundle -Test
pwsh -NoProfile -STA -File ./tools/lumapier-windows/build.ps1 -Package
```

| 参数 | 实际工作 |
|---|---|
| `-Test` | 离线运行配置、启动选项、表单与健康结果解析检查，生成启动器 |
| `-Bundle -Test` | 额外获取或复用指定的原版便携文件，验证后解出运行目录 |
| `-Package` | 执行带原版的构建和测试，再生成 ZIP 与校验文件 |

运行目录位于 `target/lumapierWindows/`。已有本机配置会留在该目录，不能直接压缩整份目录分发。核对产物时请使用脚本生成的 `target/lumapierBuild/LumaPier-Windows-x64.zip` 和 `.zip.sha256` 文件。

## 二、制品核对

打包时额外输出 ZIP 文件大小、解压后总量和组件分项。已有包可以直接执行 `pwsh -NoProfile -File ./tools/lumapier-windows/measure-package.ps1 -Path <压缩包路径>`。统计不修改 ZIP，不替代指纹和签名检查，也不表示运行内存或冷启动耗时。

1. 原版来源、版本与固定摘要见 [RustDesk 来源记录](../07-inspired/projects/rustdesk.md)。缓存文件也必须通过 SHA-256 和发布者签名验证。LumaPier 启动器由本地或 CI 编译，未附发布者签名。
2. 当前白名单包含 `LumaPier.exe`、`README.md`、`LICENCE` 和 `runtime/` 下的 104 个原版文件，共 107 项。不应出现任何 `profiles/`、用户文件或测试产物。管理台另行分发的预配置包会多出一个配置文件，需用对应的新摘要核对。
3. 如需复建，请选用新的源码目录。核对 ZIP 的校验值，再解压到独立空目录试运行。校验文件用于核实对应的那一份 ZIP，不保证不同时间的独立构建得到相同摘要。

```powershell
$archive = './target/lumapierBuild/LumaPier-Windows-x64.zip'
$expected = ((Get-Content -LiteralPath "$archive.sha256" -Raw) -split '\s+')[0]
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) {
    throw 'ZIP 校验失败'
}
```

## 三、区分发行附件和构建制品

### 1、从发行版中取件

在 [`v0.1.0-beta.10` 预发布页](https://github.com/xjfyt/LumaPier/releases/tag/v0.1.0-beta.10)查找 `LumaPier-Windows-x64.zip` 和 `LumaPier-Windows-x64.zip.sha256`。两个文件要取自同一批次。在下载目录将上节命令中的 `$archive` 改为 `'./LumaPier-Windows-x64.zip'`，核对通过后再解压。

启动器和发行包使用独立版本。[程序集版本](../../tools/lumapier-windows/Window.cs)为 `0.1.0.0`，[诊断报告](../../tools/lumapier-windows/ApiHealth.cs)显示前三段 `0.1.0`，原版桌面程序版本为 `1.5.5`。校验值覆盖 LumaPier ZIP 的完整字节内容，原版发布者签名只覆盖构建时取得的官方便携程序。

### 2、从构建任务中取件

从 [Windows 启动器运行记录](https://github.com/xjfyt/LumaPier/actions/workflows/lumapier-windows.yml)选择对应提交且通过的主分支构建。下载「制品」（`Artifacts`）中的 `LumaPier-Launcher-Windows-x64`，先解开外层 ZIP。内层是 `LumaPier-Windows-x64.zip` 和 `.zip.sha256`。部署服务端下载源时请将两者原样交给管理员。在本机使用时，把第二节命令中的 `$archive` 改为内层 ZIP 的实际路径，再校验和解压。

## 四、自动化构建范围

| 入口 | 触发与影响 |
|---|---|
| [LumaPier Windows 启动器](../../.github/workflows/lumapier-windows.yml) | 指定路径变更及手动执行时只读检出，先做文档严格检查。拉取请求执行离线测试。主分支或手动构建执行 `-Package` 并重新解压、验证摘要和文件指纹。只上传基础 ZIP 和摘要，保留 14 天 |
| [多平台源码构建](02-source.md) | 从本仓编译原生程序，按平台输出安装包。Windows 源码构建物与含 LumaPier 启动器的基础 ZIP 使用各自的校验流程 |
| [原版 Rust 检查](../../.github/workflows/ci.yml) 与 [Flutter 检查](../../.github/workflows/flutter-ci.yml) | 仅手动触发。修改原版功能时根据实际影响选择平台进行验证 |
| [Flutter 每夜构建](../../.github/workflows/flutter-nightly.yml)、[标签构建](../../.github/workflows/flutter-tag.yml)、[F-Droid](../../.github/workflows/fdroid.yml) | 保留手动入口，可能使用签名材料或产生发行内容。普通推送、标签和定时事件均不会触发 |
| [证书根列表更新](../../.github/workflows/update-webpki-roots.yml)、[缓存维护](../../.github/workflows/clear-cache.yml) | 仅手动触发。前者会写分支并申请合并，后者清理仓库缓存 |

三个上游可复用流程仍由调用方选择。[原版拉取请求证据检查](../../.github/upstream/pr-evidence-check.yml)已原样移出工作流目录，不自动评论或贴标签。对照 [GitHub 工作流语法](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax)维护触发器。

[返回文档中心](../README.md)
