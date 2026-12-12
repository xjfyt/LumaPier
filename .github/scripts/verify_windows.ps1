$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted' -or $env:GITHUB_ACTIONS -ne 'true' -or
    $env:RUNNER_OS -ne 'Windows' -or $env:GITHUB_REF -ne 'refs/heads/master') {
    throw 'This smoke test only runs on disposable GitHub-hosted Windows runners.'
}

function Test-LumaPierWindowCycle([System.Diagnostics.Process]$Application) {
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

$folder = Join-Path $env:RUNNER_TEMP 'unpacked/rustdesk'
$exe = (Get-Item -LiteralPath (Join-Path $folder 'rustdesk.exe')).FullName
if (Get-Process -Name rustdesk -ErrorAction SilentlyContinue) { throw 'An instance already exists.' }
$config = Join-Path ([Environment]::GetFolderPath('ApplicationData')) 'RustDesk/config'
if (Test-Path -LiteralPath $config) { throw 'Expected a fresh profile.' }
$null = New-Item -ItemType Directory -Path $config
Set-Content -LiteralPath (Join-Path $config 'RustDesk2.toml') -Encoding utf8 -Value @"
[options]
custom-rendezvous-server = '127.0.0.1'
"@
Set-Content -LiteralPath (Join-Path $config 'RustDesk_local.toml') -Encoding utf8 -Value @"
[options]
enable-check-update = 'N'
"@

$rules = @()
$child = $null
try {
    if ((Get-Service -Name MpsSvc).Status -ne 'Running') { throw 'Firewall unavailable.' }
    $active = @(Get-NetFirewallProfile -PolicyStore ActiveStore | Where-Object Enabled -eq 'True')
    if ($active.Count -ne 3) { throw 'Firewall must be enabled on all profiles.' }
    foreach ($direction in 'Outbound', 'Inbound') {
        $name = "LumaPier-$direction-$([guid]::NewGuid())"
        $rules += New-NetFirewallRule -Name $name -DisplayName $name -Direction $direction -Profile Any -Action Block -Program $exe
        $effective = Get-NetFirewallRule -PolicyStore ActiveStore -Name $name
        if ($effective.Enabled -ne 'True' -or $effective.Action -ne 'Block' -or
            ($effective | Get-NetFirewallApplicationFilter).Program -ne $exe) {
            throw 'Application network isolation unavailable.'
        }
    }

    $out = Join-Path $env:RUNNER_TEMP 'version.txt'
    $err = Join-Path $env:RUNNER_TEMP 'version.err'
    $child = Start-Process -FilePath $exe -ArgumentList '--version' -WorkingDirectory $folder -WindowStyle Hidden -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
    if (-not $child.WaitForExit(20000) -or $child.ExitCode -ne 0 -or
        (Get-Content -LiteralPath $out) -notcontains $env:ENGINE_VERSION) {
        throw 'Version check failed.'
    }
    Write-Output "Checked Windows $env:ENGINE_VERSION."

    $child = Start-Process -FilePath $exe -ArgumentList '--no-server' -WorkingDirectory $folder -PassThru -RedirectStandardOutput $out -RedirectStandardError $err
    $deadline = [DateTime]::UtcNow.AddSeconds(45)
    do {
        Start-Sleep -Milliseconds 500
        $child.Refresh()
        if ($child.HasExited) { throw 'The app closed before showing its window.' }
        if ($child.MainWindowHandle -ne 0 -and $child.MainWindowTitle -eq 'RustDesk' -and $child.Responding) {
            Start-Sleep -Seconds 3
            $child.Refresh()
            if (-not $child.HasExited -and $child.MainWindowHandle -ne 0 -and $child.Responding) {
                Write-Output 'The offline RustDesk main window is visible and responding.'
                if ($env:WINDOWS_UI -eq 'true') { Test-LumaPierWindowCycle $child }
                return
            }
        }
    } while ([DateTime]::UtcNow -lt $deadline)
    throw 'Timed out waiting for an interactive RustDesk window.'
} finally {
    if ($child -and -not $child.HasExited) {
        $null = $child.CloseMainWindow()
        if (-not $child.WaitForExit(5000)) {
            $child.Kill($true)
            $child.WaitForExit()
        }
    }
    foreach ($rule in $rules) {
        Remove-NetFirewallRule -Name $rule.Name
    }
}
