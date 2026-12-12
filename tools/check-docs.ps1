#requires -Version 7.2
[CmdletBinding()]
param([ValidateSet('docs:check', 'docs:check:strict')][string]$Mode = 'docs:check')

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$docs = Join-Path $root 'docs'
$index = Get-Content -LiteralPath (Join-Path $docs 'README.md') -Raw -Encoding utf8
$files = @('README.md', 'AGENTS.md', 'docs/README.md', 'docs/README-ZH.md', 'docs/00-doc-rules.md', 'tools/lumapier-windows/README.md')
$files += 'docs/assets/README.md'
foreach ($directory in Get-ChildItem -LiteralPath $docs -Directory -Filter '??-*') {
    if ($directory.Name -notmatch '^\d{2}-') { continue }
    foreach ($file in Get-ChildItem -LiteralPath $directory.FullName -Filter '*.md' -File -Recurse) {
        $files += [IO.Path]::GetRelativePath($root, $file.FullName).Replace('\', '/')
    }
}

$numbers = @('一', '二', '三', '四', '五', '六', '七', '八', '九', '十', '十一', '十二')
$issues = [Collections.Generic.List[string]]::new()
$links = 0
foreach ($name in $files) {
    $file = Join-Path $root $name
    $source = Get-Content -LiteralPath $file -Raw -Encoding utf8
    $text = [regex]::Replace($source, '(?ms)^[ \t]*\x60{3}.*?^[ \t]*\x60{3}[ \t]*\r?$', '')
    foreach ($link in [regex]::Matches($text, '\[[^\]\r\n]*\]\(([^()\s]+)\)')) {
        $href = $link.Groups[1].Value
        if ($href -match '^(https?://|mailto:|#)') { continue }
        $target = [Uri]::UnescapeDataString(($href -split '[#?]')[0])
        $full = [IO.Path]::GetFullPath($target, (Split-Path -Parent $file))
        $relative = [IO.Path]::GetRelativePath($root, $full)
        if ([IO.Path]::IsPathRooted($target) -or $relative -match '^\.\.[\\/]' -or ![IO.File]::Exists($full)) {
            $issues.Add("[$name] Invalid local link $href")
        }
        $links++
    }
    if ($Mode -ne 'docs:check:strict') { continue }
    if ([regex]::Matches($text, '(?m)^# ').Count -ne 1) { $issues.Add("[$name] Expected one title") }
    if ($name -in 'README.md', 'AGENTS.md') { continue }
    if ($name.StartsWith('docs/') -and $name -ne 'docs/README.md' -and !$index.Contains('](' + $name.Substring(5) + ')')) {
        $issues.Add("[$name] Missing from docs/README.md")
    }
    foreach ($field in '状态', '维护提示', '最后验证') {
        if (!$text.Contains("> **$field**")) { $issues.Add("[$name] Missing $field") }
    }
    $headings = [regex]::Matches($text, '(?m)^## .+')
    for ($i = 0; $i -lt $headings.Count; $i++) {
        if (!$headings[$i].Value.StartsWith("## $($numbers[$i])、")) {
            $issues.Add("[$name] Section numbering mismatch at $($i + 1)")
        }
    }
}
if ($issues.Count) { throw ($issues -join [Environment]::NewLine) }
Write-Output "$Mode passed for $($files.Count) files and $links local links."
