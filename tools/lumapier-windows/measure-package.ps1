#requires -Version 7.2
# Read only ZIP metadata. Report byte counts, never filenames or profile contents.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Path)

$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Path
$zip = [IO.Compression.ZipFile]::OpenRead($file.FullName)
try {
    $summary = [ordered]@{
        archive_bytes = $file.Length
        unpacked_bytes = 0L
        zip_overhead_bytes = $file.Length
        components = [ordered]@{}
    }
    foreach ($entry in $zip.Entries) {
        $summary.zip_overhead_bytes -= $entry.CompressedLength
        $member = $entry.FullName.Replace('\', '/')
        if ($member.EndsWith('/')) { continue }
        $component = switch -Regex ($member) {
            '^LumaPier\.exe$'                 { 'launcher'; break }
            '^(README\.md|LICENCE)$'          { 'documentation'; break }
            '(^|/)flutter_windows\.dll$'      { 'flutter_engine'; break }
            '(^|/)data/(app\.so|app\.dll)$'  { 'flutter_app'; break }
            '(^|/)data/flutter_assets/'       { 'flutter_assets'; break }
            '(^|/)rustdesk\.(exe|dll)$'       { 'rustdesk'; break }
            '\.dll$'                          { 'other_libraries'; break }
            default                          { 'other' }
        }
        if (!$summary.components.Contains($component)) {
            $summary.components[$component] = [ordered]@{ files = 0; compressed_bytes = 0L; unpacked_bytes = 0L }
        }
        $group = $summary.components[$component]
        $group.files++
        $group.compressed_bytes += $entry.CompressedLength
        $group.unpacked_bytes += $entry.Length
        $summary.unpacked_bytes += $entry.Length
    }
    $summary | ConvertTo-Json -Depth 3 -Compress
} finally {
    $zip.Dispose()
}
