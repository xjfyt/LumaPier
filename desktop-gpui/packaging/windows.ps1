#Requires -Version 7.2
# Packaging only. Neither the client nor the installer is executed.
param([ValidateSet('debug', 'release')][string]$Profile = 'release')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$client = Get-Item -LiteralPath "$root/target/$Profile/LumaPier.exe"
& python -X utf8 "$PSScriptRoot/check_client.py" $client.FullName
if ($LASTEXITCODE) { throw 'Desktop client preflight failed' }
$icon = Get-Item -LiteralPath "$root/../res/icon.ico"
$license = Get-Item -LiteralPath "$root/../LICENCE"
$version = (cargo metadata --manifest-path "$root/Cargo.toml" --locked --no-deps --format-version 1 | ConvertFrom-Json).packages[0].version
$info = $client.VersionInfo
if (!$version -or $info.ProductName -cne 'LumaPier' -or $info.FileDescription -cne 'LumaPier' -or
    $info.InternalName -cne 'LumaPier' -or $info.OriginalFilename -cne 'LumaPier.exe' -or
    $info.ProductVersion -ne $version -or $info.FileVersion -ne $version) {
    throw 'Windows name or version mismatch'
}
@'
import pathlib, struct, sys
ico, exe = (pathlib.Path(name).read_bytes() for name in sys.argv[1:])
count, = struct.unpack_from("<H", ico, 4)
assert count > 0
for index in range(count):
    size, offset = struct.unpack_from("<II", ico, 6 + index * 16 + 8)
    assert size and offset + size <= len(ico) and ico[offset:offset + size] in exe, index
'@ | python - $icon.FullName $client.FullName
if ($LASTEXITCODE) { throw 'Missing Windows application icon' }

$work = New-Item -ItemType Directory -Path "$root/target/wix" -Force
$dest = New-Item -ItemType Directory -Path "$root/target/packages/$Profile" -Force

# Use the same versions as the existing WiX toolchain. Verify NuGet bytes
# before extracting the compiler, whether restored locally or downloaded.
function Get-WixPackage([string]$Id, [string]$Hash) {
    $name = "$Id.4.0.5.nupkg"
    $cache = $env:NUGET_PACKAGES ?? "$HOME/.nuget/packages"
    $source = "$cache/$Id/4.0.5/$name"
    if (!(Test-Path -LiteralPath $source)) {
        $source = "$work/$name"
        if (!(Test-Path -LiteralPath $source)) {
            Invoke-WebRequest -Uri "https://api.nuget.org/v3-flatcontainer/$Id/4.0.5/$name" -OutFile $source
        }
    }
    if ((Get-FileHash -LiteralPath $source -Algorithm SHA256).Hash -ne $Hash) {
        throw "Unexpected hash for $name"
    }
    $directory = "$work/$Id"
    [IO.Compression.ZipFile]::ExtractToDirectory($source, $directory, $true)
    return $directory
}
$sdk = Get-WixPackage 'wixtoolset.sdk' '917009BEF10F430EE72C4401F70FFCB36562A53F41EA027B8DCACBA5E9886A6F'
$ui = Get-WixPackage 'wixtoolset.ui.wixext' '313CC0A9B2C2E90661A6AB56F46A08CE551ED64673CBEF95CEAB6508690147A1'
$rtf = "$work/license.rtf"
$lines = [IO.File]::ReadAllLines($license.FullName) | ForEach-Object { $_.Replace('\','\\').Replace('{','\{').Replace('}','\}') }
[IO.File]::WriteAllText($rtf, ('{\rtf1\ansi\fs18 ' + ($lines -join '\par ') + '}'), [Text.Encoding]::ASCII)
$msi = "$dest/LumaPier.msi"
& "$sdk/tools/net472/x64/wix.exe" build "$PSScriptRoot/windows.wxs" -arch x64 -culture zh-CN `
    -ext "$ui/wixext4/WixToolset.UI.wixext.dll" -pdbtype none -o $msi `
    -d "Version=$version.0" -d "Client=$($client.FullName)" -d "Icon=$($icon.FullName)" `
    -d "License=$($license.FullName)" -d "LicenseRtf=$rtf"
if ($LASTEXITCODE) { throw 'WiX package build failed' }

# Read the MSI tables without running installer actions on the build machine.
function Test-DesktopPackage([string]$Path) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $installer.OpenDatabase((Get-Item -LiteralPath $Path).FullName, 0)
    try {
        foreach ($query in @(
            "SELECT Name FROM _Tables WHERE Name='ServiceInstall' OR Name='ServiceControl'",
            "SELECT * FROM Property WHERE Property='ALLUSERS'"
        )) {
            $view = $db.OpenView($query)
            $null = $view.Execute()
            if ($view.Fetch()) { throw 'Expected a per-user package without service actions' }
            $null = $view.Close()
        }
        $view = $db.OpenView('SELECT * FROM File')
        $null = $view.Execute()
        $names = while ($row = $view.Fetch()) { $row.StringData(3) }
        $null = $view.Close()
        if (($names | Sort-Object) -join ',' -cne 'LICENCE,LumaPier.exe') {
            throw 'Unexpected files in the desktop MSI'
        }
        $view = $db.OpenView("SELECT * FROM Control WHERE Dialog_='WelcomeEulaDlg' AND Control='InstallNoShield'")
        $null = $view.Execute()
        $button = $view.Fetch()
        $null = $view.Close()
        if (!$button -or $button.StringData(10) -notlike '安装*') {
            throw 'Missing localized per-user install action'
        }
        $view = $db.OpenView('SELECT * FROM Registry')
        $null = $view.Execute()
        $command = $null
        $protocol = $false
        while ($row = $view.Fetch()) {
            if ($row.StringData(2) -ne '1') { throw 'Expected only per-user registry entries' }
            $key = $row.StringData(3)
            if ($key -eq 'Software\Classes\lumapier-desktop\shell\open\command') {
                $command = $row.StringData(5)
            }
            if ($key -eq 'Software\Classes\lumapier-desktop' -and $row.StringData(4) -eq 'URL Protocol') {
                $protocol = $true
            }
        }
        $null = $view.Close()
        if (!$protocol -or $command -cne '"[#LumaPierExe]" "%1"') { throw 'Incorrect desktop protocol' }
    } finally {
        foreach ($object in $view, $db, $installer) {
            if ($null -ne $object) {
                [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($object)
            }
        }
    }
}
Test-DesktopPackage $msi
& "$root/../res/setup/build.ps1" -Platform x64 -Msi $msi -BuildDirectory "$root/target/setup-x64-$Profile"
if ($LASTEXITCODE) { throw 'Setup build failed' }
$setup = "$dest/LumaPierSetup.exe"
$zip = "$dest/LumaPier-windows-x64.zip"
Compress-Archive -LiteralPath $client.FullName, $license.FullName -DestinationPath $zip -Force
$digests = foreach ($path in @($setup, $msi, $zip)) {
    $hash = (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $(Split-Path $path -Leaf)"
}
$digests | Set-Content -LiteralPath "$dest/SHA256SUMS" -Encoding ascii
Write-Host "LumaPier $version ($Profile)  $dest"
