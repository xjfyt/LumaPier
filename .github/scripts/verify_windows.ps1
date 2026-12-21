$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_ACTIONS -ne 'true' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:GITHUB_REF -ne 'refs/heads/master') {
    throw 'This smoke test only runs on disposable GitHub-hosted Windows runners.'
}

if ($env:WINDOWS_UI -eq 'true') {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class LumaPierTestWindow {
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint owner);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] public static extern bool IsIconic(IntPtr window);
    [DllImport("user32.dll")] public static extern bool ShowWindowAsync(IntPtr window, int command);
    public static bool BelongsTo(IntPtr window, uint pid) {
        uint owner;
        return GetWindowThreadProcessId(window, out owner) != 0 && owner == pid;
    }
}
'@
}

function Test-LumaPierWindowCycle([System.Diagnostics.Process]$Application) {
    $handle = $Application.MainWindowHandle
    # SW_SHOWMINNOACTIVE and SW_SHOWNOACTIVATE avoid switching to another window.
    foreach ($command in 7, 4) {
        if ($Application.HasExited -or -not [LumaPierTestWindow]::BelongsTo($handle, $Application.Id) -or
            -not [LumaPierTestWindow]::ShowWindowAsync($handle, $command)) {
            throw 'Unable to change the test window state.'
        }
        $ready = $false
        for ($attempt = 0; $attempt -lt 50; $attempt++) {
            Start-Sleep -Milliseconds 200
            $Application.Refresh()
            if ($Application.HasExited -or -not [LumaPierTestWindow]::BelongsTo($handle, $Application.Id)) {
                throw 'Test window disappeared or changed owner.'
            }
            if ([LumaPierTestWindow]::IsIconic($handle) -ne ($command -eq 7)) { continue }
            if ($command -eq 4 -and (-not [LumaPierTestWindow]::IsWindowVisible($handle) -or
                $Application.MainWindowHandle -ne $handle -or -not $Application.Responding)) { continue }
            $ready = $true
            break
        }
        if (-not $ready) { throw 'The test window did not minimize or restore within ten seconds.' }
    }
    Write-Output 'The same offline Windows window minimized, restored and responded.'
}

function Invoke-LumaPierSetup([string]$File, [string]$Arguments) {
    $process = Start-Process -FilePath $File -ArgumentList $Arguments -WindowStyle Hidden -PassThru
    if (-not $process.WaitForExit(150000)) {
        $process.Kill($true)
        throw "Timed out waiting for $File."
    }
    if ($process.ExitCode -ne 0) { throw "$File returned $($process.ExitCode)." }
}

function Get-LumaPierProductCode([string]$Package) {
    $installer = New-Object -ComObject WindowsInstaller.Installer
    $database = $installer.OpenDatabase($Package, 0)
    $view = $database.OpenView('SELECT `Property`, `Value` FROM `Property`')
    try {
        $null = $view.Execute()
        $properties = @{}
        while ($record = $view.Fetch()) {
            $properties[$record.StringData(1)] = $record.StringData(2)
        }
    } finally {
        $null = $view.Close()
        foreach ($com in @($view, $database, $installer)) {
            [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($com)
        }
    }
    if ($properties.ProductName -cne 'LumaPier' -or $properties.ProductLanguage -ne '2052' -or
        $properties.ProductCode -notmatch '^\{[0-9a-f-]{36}\}$') {
        throw 'Expected a Simplified Chinese LumaPier MSI.'
    }
    return $properties.ProductCode
}

function Test-LumaPierProfile([string]$Path, [string]$Expected) {
    # Compare parsed values without logging the generated config or device identity.
    $Expected | python -c @'
import json, pathlib, sys, tomllib
profile = json.load(sys.stdin)
options = tomllib.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8-sig")).get("options", {})
for field, key in (("host", "custom-rendezvous-server"), ("relay", "relay-server"),
                   ("api", "api-server"), ("key", "key")):
    if field not in profile:
        continue
    value = profile[field].removesuffix("/") if field == "api" else profile[field]
    if options.get(key) != value:
        sys.exit("Unexpected connection setting: " + key)
'@ $Path
    if ($LASTEXITCODE) { throw 'Connection profile verification failed.' }
}

function Test-LumaPierLaunch([string]$Exe, [switch]$FirstLaunch) {
    $folder = Split-Path -Parent $Exe
    $info = (Get-Item -LiteralPath $Exe).VersionInfo
    if ($info.ProductName -cne 'LumaPier' -or $info.OriginalFilename -cne 'LumaPier.exe' -or
        $info.InternalName -cne 'LumaPier' -or $info.FileDescription -cne 'LumaPier Remote Desktop') {
        throw 'Unexpected Windows application identity.'
    }
    $out = Join-Path $env:RUNNER_TEMP 'version.txt'
    $err = Join-Path $env:RUNNER_TEMP 'version.err'
    $child = $null
    try {
        if (-not $FirstLaunch) {
            $child = Start-Process -FilePath $Exe -ArgumentList '--version' -WorkingDirectory $folder -WindowStyle Hidden -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
            if (-not $child.WaitForExit(20000) -or $child.ExitCode -ne 0 -or
                (Get-Content -LiteralPath $out) -notcontains $env:ENGINE_VERSION) {
                throw 'Version check failed.'
            }
            Write-Output "Checked Windows $env:ENGINE_VERSION."
        }

        $child = Start-Process -FilePath $Exe -ArgumentList '--no-server' -WorkingDirectory $folder -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
        $deadline = [DateTime]::UtcNow.AddSeconds(45)
        do {
            Start-Sleep -Milliseconds 500
            $child.Refresh()
            if ($child.HasExited) { throw 'The app closed before showing its window.' }
            if ($child.MainWindowHandle -ne 0 -and $child.MainWindowTitle -ceq 'LumaPier' -and $child.Responding) {
                Start-Sleep -Seconds 3
                $child.Refresh()
                if (-not $child.HasExited -and $child.MainWindowHandle -ne 0 -and $child.Responding) {
                    Write-Output "The offline LumaPier window is visible and responding ($Exe)."
                    if ($env:WINDOWS_UI -eq 'true') { Test-LumaPierWindowCycle $child }
                    return
                }
            }
        } while ([DateTime]::UtcNow -lt $deadline)
        throw 'Timed out waiting for an interactive LumaPier window.'
    } finally {
        if ($child -and -not $child.HasExited) {
            $null = $child.CloseMainWindow()
            if (-not $child.WaitForExit(5000)) {
                $child.Kill($true)
                $child.WaitForExit()
            }
        }
    }
}

if ($env:TARGET -notin 'windows-x64', 'windows-arm64' -or $env:SOURCE_COMMIT -notmatch '^[a-f0-9]{40}$') {
    throw 'Expected validated Windows package inputs.'
}
$portable = (Get-Item -LiteralPath (Join-Path $env:RUNNER_TEMP 'unpacked/LumaPier/LumaPier.exe')).FullName
$installed = Join-Path $env:ProgramFiles 'LumaPier\LumaPier.exe'
$group = "LumaPier-$env:TARGET-installers"
$base = Join-Path $env:RUNNER_TEMP "packages/$group/$group-$($env:SOURCE_COMMIT.Substring(0,12))"
$setup = (Get-Item -LiteralPath "$base.exe").FullName
$msi = (Get-Item -LiteralPath "$base.msi").FullName
$product = Get-LumaPierProductCode $msi
$registration = "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$product"
$config = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'LumaPier/config'
if ((Get-Process -Name LumaPier -ErrorAction SilentlyContinue) -or
    (Get-Service -Name LumaPier -ErrorAction SilentlyContinue) -or
    (Test-Path -LiteralPath (Split-Path -Parent $installed)) -or
    (Test-Path -LiteralPath $registration) -or (Test-Path -LiteralPath $config)) {
    throw 'Expected a fresh machine and profile.'
}
$settings = Join-Path $config 'LumaPier2.toml'
$expected = $env:EXPECTED_SITE_PROFILE
$env:EXPECTED_SITE_PROFILE = $null

$rules = @()
try {
    if ((Get-Service -Name MpsSvc).Status -ne 'Running') { throw 'Firewall unavailable.' }
    $active = @(Get-NetFirewallProfile -PolicyStore ActiveStore | Where-Object Enabled -eq 'True')
    if ($active.Count -ne 3) { throw 'Firewall must be enabled on all profiles.' }
    foreach ($exe in $portable, $installed, $setup) {
        foreach ($direction in 'Outbound', 'Inbound') {
            $name = "LumaPier-$direction-$([guid]::NewGuid())"
            $rules += New-NetFirewallRule -Name $name -DisplayName $name -Direction $direction -Profile Any -Action Block -Program $exe
            $effective = Get-NetFirewallRule -PolicyStore ActiveStore -Name $name
            $program = ($effective | Get-NetFirewallApplicationFilter).Program
            if ($effective.Enabled -ne 'True' -or $effective.Action -ne 'Block' -or
                [Environment]::ExpandEnvironmentVariables($program) -ne $exe) {
                throw 'Application network isolation unavailable.'
            }
        }
    }
    if ($expected) {
        Test-LumaPierLaunch $portable -FirstLaunch
        Test-LumaPierProfile $settings $expected
        Write-Output 'Verified the embedded public profile on first offline launch.'
    }
    $null = New-Item -ItemType Directory -Path $config -Force
    Set-Content -LiteralPath $settings -Encoding utf8 -Value @"
[options]
custom-rendezvous-server = '127.0.0.1'
"@
    Set-Content -LiteralPath (Join-Path $config 'LumaPier_local.toml') -Encoding utf8 -Value @"
[options]
enable-check-update = 'N'
"@
    Test-LumaPierLaunch $portable
    Test-LumaPierProfile $settings '{"host":"127.0.0.1"}'

    try {
        Invoke-LumaPierSetup $setup '/quiet /norestart'
        if ((Get-ItemProperty -LiteralPath $registration).DisplayName -cne 'LumaPier' -or
            (Get-FileHash -LiteralPath $installed).Hash -ne (Get-FileHash -LiteralPath $portable).Hash) {
            throw 'Setup did not register and install the matching LumaPier application.'
        }
        $service = Get-CimInstance -ClassName Win32_Service -Filter "Name='LumaPier'"
        if ($service.PathName -ne ('"{0}" --service' -f $installed)) {
            throw 'Unexpected LumaPier service registration.'
        }
        # A new machine service has a separate profile. Its settings are the
        # source of truth for connected GUIs, including --no-server clients.
        Test-LumaPierLaunch $installed
        if ($expected) {
            Test-LumaPierProfile $settings $expected
            Write-Output 'Verified the new Windows service supplied its own public profile.'
        }
        # Use the installed application's supported configuration path. A
        # different address makes stale portable data distinguishable.
        Invoke-LumaPierSetup $installed '--option custom-rendezvous-server 127.0.0.2'
        Test-LumaPierLaunch $installed
        Test-LumaPierProfile $settings '{"host":"127.0.0.2"}'
        Write-Output 'Verified custom site selection on installed application relaunch.'
    } finally {
        if (Test-Path -LiteralPath $registration) {
            Invoke-LumaPierSetup (Join-Path $env:SystemRoot 'System32\msiexec.exe') ('/x "{0}" /qn /norestart' -f $msi)
        }
    }
    if ((Test-Path -LiteralPath $registration) -or (Test-Path -LiteralPath $installed) -or
        (Get-Service -Name LumaPier -ErrorAction SilentlyContinue)) {
        throw 'MSI uninstall left the application, product or service registered.'
    }
    Write-Output 'Verified LumaPier EXE setup, installed app, Chinese MSI and uninstallation.'
} finally {
    # Never release isolation while an unsuccessful uninstall could leave the service active.
    if (-not (Test-Path -LiteralPath $installed) -and -not (Get-Process -Name LumaPier -ErrorAction SilentlyContinue)) {
        foreach ($rule in $rules) { Remove-NetFirewallRule -Name $rule.Name }
    }
}
