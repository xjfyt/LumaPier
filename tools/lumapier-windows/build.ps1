#requires -Version 7.2
[CmdletBinding()]
param([switch]$Bundle, [switch]$Test, [switch]$Package)

$ErrorActionPreference = 'Stop'
if (-not $IsWindows -or -not [Environment]::Is64BitOperatingSystem) {
    throw 'Use 64-bit Windows and PowerShell 7.2 or newer.'
}

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..\target'))
$build = [IO.Directory]::CreateDirectory((Join-Path $root 'lumapierBuild')).FullName
$appDir = [IO.Directory]::CreateDirectory((Join-Path $root 'lumapierWindows')).FullName
$runtime = Join-Path $appDir 'runtime'
$framework = Join-Path $env:WINDIR 'Microsoft.NET\Framework64\v4.0.30319'
$compiler = Join-Path $framework 'csc.exe'

function Expand-RustDeskRelease {
    # RustDesk 1.5.5 libs/portable/src/bin_reader.rs. This offset and count only
    # apply to the exact signed Windows x64 release pinned below.
    $name = 'rustdesk-1.5.5-x86_64.exe'
    $archive = Join-Path $build $name
    if (-not (Test-Path -LiteralPath $archive)) {
        $temp = Join-Path $build ([guid]::NewGuid().ToString() + '.exe')
        Invoke-WebRequest -Uri "https://github.com/rustdesk/rustdesk/releases/download/1.5.5/$name" -OutFile $temp
        Move-Item -LiteralPath $temp -Destination $archive
    }
    $expected = '24102101febd3cecd44a31b015c36221bb21bd5369a580435252b43353888cd9'
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $expected) {
        throw 'RustDesk SHA-256 mismatch. Check the cached installer against the official release.'
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $archive
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '^CN=Purslane,') {
        throw 'The RustDesk installer signature could not be verified.'
    }
    if (Test-Path -LiteralPath $runtime) { return }

    $staging = [IO.Directory]::CreateDirectory((Join-Path $build ([guid]::NewGuid().ToString()))).FullName
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($archive))
    try {
        $reader.BaseStream.Position = 393666
        if ([Text.Encoding]::ASCII.GetString($reader.ReadBytes(8)) -cne 'rustdesk') {
            throw 'Unexpected RustDesk portable payload.'
        }
        for ($i = 0; $i -lt 104; $i++) {
            $size = [Net.IPAddress]::NetworkToHostOrder($reader.ReadInt32())
            $name = [Text.Encoding]::UTF8.GetString($reader.ReadBytes($size))
            $file = [IO.Path]::GetFullPath($name, $staging)
            if (-not $file.StartsWith($staging + '\', [StringComparison]::OrdinalIgnoreCase)) {
                throw 'Invalid RustDesk package path.'
            }
            [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($file)) | Out-Null
            $size = [Net.IPAddress]::NetworkToHostOrder($reader.ReadInt32())
            $inputStream = [IO.MemoryStream]::new($reader.ReadBytes($size))
            $decoder = [IO.Compression.BrotliStream]::new($inputStream, [IO.Compression.CompressionMode]::Decompress)
            $outputStream = [IO.File]::Open($file, [IO.FileMode]::CreateNew)
            try { $decoder.CopyTo($outputStream) }
            finally { $outputStream.Dispose(); $decoder.Dispose() }
            # Each entry ends with the portable wrapper's legacy MD5 field.
            $reader.BaseStream.Position += 32
        }
        if ([Text.Encoding]::ASCII.GetString($reader.ReadBytes(22)) -cne 'rustdesk.\rustdesk.exe') {
            throw 'Unexpected RustDesk entry point.'
        }
    } finally { $reader.Dispose() }
    [IO.Directory]::Move($staging, $runtime)
}

function New-LumaPierIcon {
    Add-Type -AssemblyName PresentationCore,PresentationFramework,WindowsBase
    $source = [IO.File]::OpenRead((Join-Path $PSScriptRoot 'Window.xaml'))
    try { $window = [Windows.Markup.XamlReader]::Load($source) } finally { $source.Dispose() }
    $visual = [Windows.Media.DrawingVisual]::new()
    $drawing = $visual.RenderOpen()
    $drawing.DrawImage($window.Icon, [Windows.Rect]::new(0, 0, 256, 256))
    $drawing.Close()
    $window.Close()
    $bitmap = [Windows.Media.Imaging.RenderTargetBitmap]::new(256, 256, 96, 96, [Windows.Media.PixelFormats]::Pbgra32)
    $bitmap.Render($visual)
    $png = [Windows.Media.Imaging.PngBitmapEncoder]::new()
    $png.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $buffer = [IO.MemoryStream]::new()
    $png.Save($buffer)
    $icon = [IO.BinaryWriter]::new([IO.File]::Create((Join-Path $build 'LumaPier.ico')))
    try {
        # Single PNG frame. Zero width/height bytes represent 256 pixels.
        $icon.Write([byte[]](0,0,1,0,1,0,0,0,0,0,1,0,32,0))
        $icon.Write([uint32]$buffer.Length)
        $icon.Write([uint32]22)
        $icon.Write($buffer.ToArray())
    } finally { $icon.Dispose(); $buffer.Dispose() }
}

function Build-LumaPier {
    param([string]$Output, [switch]$Tests)
    $options = @(
        '/nologo', '/utf8output', '/codepage:65001', '/optimize+', '/warnaserror+', '/platform:x64', "/out:$Output",
        "/r:$framework\System.Xaml.dll", "/r:$framework\WPF\WindowsBase.dll",
        "/r:$framework\System.Runtime.Serialization.dll", "/r:$framework\System.Xml.Linq.dll",
        "/r:$framework\WPF\PresentationCore.dll", "/r:$framework\WPF\PresentationFramework.dll",
        "/resource:$PSScriptRoot\Window.xaml,Window.xaml",
        "/r:$framework\System.Net.Http.dll", "$PSScriptRoot\ApiHealth.cs",
        "$PSScriptRoot\Profile.cs", "$PSScriptRoot\Client.cs", "$PSScriptRoot\Window.cs"
    )
    if ($Tests) {
        $options = @('/target:exe', '/main:LumaPier.Tests') + $options + "$PSScriptRoot\Tests.cs"
    } else {
        $options = @('/target:winexe', "/win32icon:$build\LumaPier.ico") + $options
    }
    & $compiler @options
    if ($LASTEXITCODE) { throw 'LumaPier compilation failed.' }
}

if ($Package) { $Bundle = $true; $Test = $true }
if ($Bundle) { Expand-RustDeskRelease }
if ($Bundle -or $Test) {
    $tests = Join-Path $build 'LumaPier.Tests.exe'
    Build-LumaPier -Output $tests -Tests
    if ($Bundle) {
        & $tests 'runtime' $runtime
        if ($LASTEXITCODE) { throw 'RustDesk runtime verification failed.' }
    }
    if ($Test) {
        & $tests
        if ($LASTEXITCODE) { throw 'LumaPier tests failed.' }
    }
}

New-LumaPierIcon
Build-LumaPier -Output (Join-Path $appDir 'LumaPier.exe')
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'README.md') -Destination (Join-Path $appDir 'README.md')
Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\..\LICENCE') -Destination (Join-Path $appDir 'LICENCE')
Write-Output 'Built target\lumapierWindows\LumaPier.exe'

if ($Package) {
    # The live directory may also contain private profiles. Select only public artifacts.
    $name = 'LumaPier-Windows-x64.zip'
    $zip = Join-Path $build $name
    $temp = Join-Path $build ([guid]::NewGuid().ToString() + '.zip')
    $expected = @('LumaPier.exe', 'README.md', 'LICENCE') + @(Get-ChildItem -LiteralPath $runtime -File -Recurse | ForEach-Object {
        [IO.Path]::GetRelativePath($appDir, $_.FullName).Replace('\', '/')
    })
    $archive = [IO.Compression.ZipFile]::Open($temp, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($member in $expected) {
            [IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $appDir $member), $member) | Out-Null
        }
    } finally { $archive.Dispose() }
    $contents = [IO.Compression.ZipFile]::OpenRead($temp)
    try {
        $actual = @($contents.Entries | ForEach-Object { $_.FullName.Replace('\', '/') })
        if ($actual.Count -ne 107 -or (Compare-Object $expected $actual -CaseSensitive)) {
            throw 'Unexpected distribution contents.'
        }
    } finally { $contents.Dispose() }
    Move-Item -LiteralPath $temp -Destination $zip -Force
    $hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
    Set-Content -LiteralPath "$zip.sha256" -Value "$hash  $name" -Encoding ascii
    Write-Output "Verified $name and wrote its SHA-256 checksum."
    & (Join-Path $PSScriptRoot 'measure-package.ps1') -Path $zip
}
