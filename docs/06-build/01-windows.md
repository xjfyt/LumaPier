# Windows 构建与验证

> **状态** — CURRENT · 本地构建与测试<br>
> **对应代码** — [构建脚本](../../tools/lumapier-windows/build.ps1)、[测试](../../tools/lumapier-windows/Tests.cs)、[专用 CI](../../.github/workflows/lumapier-windows.yml)<br>
> **维护提示** — 更新工具链、上游版本、制品清单或工作流触发策略时重跑相关步骤。<br>
> **最后验证** — 2026-12-12

## 一、构建入口

在 Windows x64 上使用 PowerShell 7.2 或更高版本及 .NET Framework 4.8 的 C# 编译器。从仓库根目录选择以下命令。只构建光渡接入工具无需下载 Flutter、编译 Rust 或初始化子模块。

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

1. 原版来源、版本与固定摘要见 [RustDesk 来源记录](../07-inspired/projects/rustdesk.md)。缓存文件也必须通过 SHA-256 和发布者签名验证。光渡启动器为本地编译，未附发布者签名。
2. 当前白名单包含 `LumaPier.exe`、`README.md`、`LICENCE` 和 `runtime/` 下的 104 个原版文件，共 107 项。不应出现任何 `profiles/`、用户文件或测试产物。
3. 如需复建，请选用新的源码目录。核对 ZIP 的校验值，再解压到独立空目录试运行。校验文件用于核实对应的那一份 ZIP，不保证不同时间的独立构建得到相同摘要。

```powershell
$archive = './target/lumapierBuild/LumaPier-Windows-x64.zip'
$expected = ((Get-Content -LiteralPath "$archive.sha256" -Raw) -split '\s+')[0]
if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) {
    throw 'ZIP 校验失败'
}
```

## 三、GitHub Actions 范围

| 入口 | 触发与影响 |
|---|---|
| [LumaPier Windows](../../.github/workflows/lumapier-windows.yml) | 在 `master` 推送或 PR 中匹配启动器、编号文档、首页、规则、本工作流或 `LICENCE` 的变更时自动运行，也可手动执行。只读检出，执行文档严格检查及 `-Test`，不签名、不上传、不发布 |
| [原版 Rust CI](../../.github/workflows/ci.yml) 与 [Flutter CI](../../.github/workflows/flutter-ci.yml) | 仅手动触发。修改原版功能时根据实际影响选择平台进行验证 |
| [Flutter nightly](../../.github/workflows/flutter-nightly.yml)、[标签构建](../../.github/workflows/flutter-tag.yml)、[F-Droid](../../.github/workflows/fdroid.yml) | 保留手动入口，可能使用签名材料或产生发行内容。普通推送、标签和定时事件均不会触发 |
| [证书根列表更新](../../.github/workflows/update-webpki-roots.yml)、[缓存维护](../../.github/workflows/clear-cache.yml) | 仅手动触发。前者会写分支并申请合并，后者清理仓库缓存 |

三个上游可复用流程仍由调用方选择。[原版 PR 证据检查](../../.github/upstream/pr-evidence-check.yml)已原样移出工作流目录，不自动评论或贴标签。对照 [GitHub 工作流语法](https://docs.github.com/en/actions/reference/workflows-and-actions/workflow-syntax)维护触发器。

[返回文档中心](../README.md)
