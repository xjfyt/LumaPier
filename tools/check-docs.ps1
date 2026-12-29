#requires -Version 7.2
[CmdletBinding()]
param([ValidateSet('docs:check', 'docs:check:strict')][string]$Mode = 'docs:check')

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$docs = Join-Path $root 'docs'
$index = Get-Content -LiteralPath (Join-Path $docs 'README.md') -Raw -Encoding utf8
$template = '.github/pull_request_template.md'
$files = @('README.md', 'AGENTS.md', $template, 'docs/README.md', 'docs/README-ZH.md', 'docs/00-doc-rules.md', 'tools/lumapier-windows/README.md')
$files += 'docs/assets/README.md'
$files += 'docs/CONTRIBUTING-ZH.md', 'docs/CODE_OF_CONDUCT-ZH.md', 'docs/SECURITY.md'
foreach ($directory in Get-ChildItem -LiteralPath $docs -Directory -Filter '??-*') {
    if ($directory.Name -notmatch '^\d{2}-') { continue }
    foreach ($file in Get-ChildItem -LiteralPath $directory.FullName -Filter '*.md' -File -Recurse) {
        $files += [IO.Path]::GetRelativePath($root, $file.FullName).Replace('\', '/')
    }
}

$numbers = @('一', '二', '三', '四', '五', '六', '七', '八', '九', '十', '十一', '十二',
    '十三', '十四', '十五', '十六', '十七', '十八', '十九', '二十')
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
    if ($name -ne $template) {
        if ([regex]::Matches($text, '(?m)^# ').Count -ne 1) { $issues.Add("[$name] Expected one title") }
        if ($text -notmatch '(?m)^# .*?[\u4e00-\u9fff]') { $issues.Add("[$name] Expected a Chinese title") }
    }
    if ($name.StartsWith('docs/') -and $name -ne 'docs/README.md' -and !$index.Contains('](' + $name.Substring(5) + ')')) {
        $issues.Add("[$name] Missing from docs/README.md")
    }
    if ($name -notin 'README.md', $template) {
        foreach ($field in '状态', '维护提示', '最后验证') {
            if (!$text.Contains("> **$field**")) { $issues.Add("[$name] Missing $field") }
        }
    }
    $section = $subsection = 0
    foreach ($heading in [regex]::Matches($text, '(?m)^#{2,3} .+')) {
        if ($heading.Value.StartsWith('## ')) {
            $prefix = "## $($numbers[$section])、"
            $section++
            $subsection = 0
        } else {
            $subsection++
            $prefix = "### $subsection、"
        }
        if (!$section -or !$heading.Value.StartsWith($prefix)) { $issues.Add("[$name] Expected $prefix") }
        elseif ($heading.Value.Substring($prefix.Length) -notmatch '[\u4e00-\u9fff]') { $issues.Add("[$name] Expected a Chinese section name after $prefix") }
    }
    if (!$section) { $issues.Add("[$name] Expected numbered sections") }
}
if ($issues.Count) { throw ($issues -join [Environment]::NewLine) }
Write-Output "$Mode passed for $($files.Count) files and $links local links."
