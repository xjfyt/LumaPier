param(
    [Parameter(Mandatory)][ValidateSet('x64', 'ARM64')][string]$Platform,
    [Parameter(Mandatory)][string]$Msi,
    [string]$BuildDirectory
)
$ErrorActionPreference = 'Stop'
$package = Get-Item -LiteralPath $Msi
$output = Join-Path $package.DirectoryName 'LumaPierSetup.exe'
$build = if ($BuildDirectory) { $BuildDirectory } else { Join-Path $PSScriptRoot "../../target/setup-$Platform" }

# Read the release MSI without starting Windows Installer or running its actions.
function Read-PackageProperties {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $db = $installer.OpenDatabase($package.FullName, 0)
    try {
        $summary = $db.SummaryInformation(0)
        if ($summary.Property(7) -ne "$Platform;2052") {
            throw "Expected a Simplified Chinese $Platform MSI"
        }
        $view = $db.OpenView('SELECT Property,Value FROM Property')
        $null = $view.Execute()
        $props = @{}
        while ($row = $view.Fetch()) {
            $props[$row.StringData(1)] = $row.StringData(2)
        }
        $null = $view.Close()
        return $props
    } finally {
        foreach ($object in $view, $summary, $db, $installer) {
            if ($null -ne $object) {
                [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($object)
            }
        }
    }
}

$properties = Read-PackageProperties
$version = $properties.ProductVersion
if ($properties.ProductName -cne 'LumaPier' -or $properties.Manufacturer -cne 'LumaPier' -or
    $properties.ProductLanguage -ne '2052' -or
    $version -notmatch '^\d+\.\d+\.\d+\.\d+$' -or $properties.ARPSYSTEMCOMPONENT -eq '1') {
    throw 'Expected a Chinese LumaPier MSI with a visible uninstall entry and a four-part version.'
}

cmake -S $PSScriptRoot -B $build -A $Platform "-DSETUP_VERSION=$version" "-DSETUP_MSI:FILEPATH=$($package.FullName)"
if ($LASTEXITCODE) { throw 'Installer configuration failed' }
cmake --build $build --config Release --clean-first
if ($LASTEXITCODE) { throw 'Installer build failed' }

# Check version information and hash the MSI data resource without executing setup.
$exe = Get-Item -LiteralPath "$build/Release/LumaPierSetup.exe"
if ($exe.VersionInfo.ProductName -cne 'LumaPier' -or $exe.VersionInfo.ProductVersion -ne $version) {
    throw 'Incorrect installer version information'
}

Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
public static class SetupResource {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr LoadLibraryEx(string path, IntPtr file, uint flags);
    [DllImport("kernel32.dll")]
    static extern bool FreeLibrary(IntPtr module);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindResource(IntPtr module, IntPtr name, IntPtr type);
    [DllImport("kernel32.dll")]
    static extern IntPtr LoadResource(IntPtr module, IntPtr resource);
    [DllImport("kernel32.dll")]
    static extern IntPtr LockResource(IntPtr handle);
    [DllImport("kernel32.dll")]
    static extern int SizeofResource(IntPtr module, IntPtr resource);
    public static string Hash(string path) {
        var module = LoadLibraryEx(path, IntPtr.Zero, 2); // LOAD_LIBRARY_AS_DATAFILE
        if (module == IntPtr.Zero) throw new Exception("Cannot load installer resources");
        try {
            var resource = FindResource(module, (IntPtr)101, (IntPtr)10); // RT_RCDATA
            if (resource == IntPtr.Zero) throw new Exception("Missing MSI resource");
            var data = LockResource(LoadResource(module, resource));
            var bytes = new byte[SizeofResource(module, resource)];
            Marshal.Copy(data, bytes, 0, bytes.Length);
            return Convert.ToHexString(SHA256.HashData(bytes));
        } finally {
            FreeLibrary(module);
        }
    }
}
'@
if ([SetupResource]::Hash($exe.FullName) -ne (Get-FileHash -LiteralPath $package.FullName).Hash) {
    throw 'Embedded installer does not match the standalone MSI'
}
Copy-Item -LiteralPath $exe.FullName -Destination $output -Force
Write-Host "Verified LumaPier $version ($Platform) installer and embedded MSI"
