# This test owns only the freshly provisioned Windows runner and its installed test app.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'Run this check on a disposable GitHub-hosted Windows runner.'
}
$exe = Join-Path $env:RUNNER_TEMP 'InstallTest/GitDash.exe'
$root = Join-Path $env:USERPROFILE 'Code'
if (Test-Path $root) { throw 'The test needs an unused scan directory.' }
$env:GIT_ALLOW_PROTOCOL = 'file'
foreach ($name in 'api-gateway', 'canvas-kit', 'cli-tools', 'docs-site', 'web-console', 'analytics', 'desktop', 'mobile-app', 'sync-service') {
    $repo = Join-Path $root $name
    git init --quiet --initial-branch=main $repo
    $org = if ($name -in 'analytics', 'desktop', 'mobile-app', 'sync-service') { 'orbit' } else { 'northstar' }
    git -C $repo remote add origin "https://git.example.org/$org/$name.git"
    "# $name" | Set-Content "$repo/README.md"
    git -C $repo add README.md
    git -C $repo -c user.name=Jamie -c user.email=demo@example.invalid commit --quiet -m 'Start project'
    git -C $repo update-ref refs/remotes/origin/main HEAD
    git -C $repo branch --set-upstream-to=origin/main
    if ($name -in 'api-gateway', 'docs-site', 'mobile-app') {
        git -C $repo -c user.name=Jamie -c user.email=demo@example.invalid commit --quiet --allow-empty -m 'Refresh docs'
        git -C $repo update-ref refs/remotes/origin/main HEAD
        git -C $repo update-ref refs/heads/main 'HEAD~1'
    }
    if ($name -in 'canvas-kit', 'analytics', 'sync-service') {
        git -C $repo -c user.name=Jamie -c user.email=demo@example.invalid commit --quiet --allow-empty -m 'Add shortcuts'
    }
    if ($name -in 'canvas-kit', 'web-console', 'docs-site') {
        '## Keyboard shortcuts' | Add-Content "$repo/README.md"
        '# Release notes' | Set-Content "$repo/CHANGELOG.md"
    }
    if ($LASTEXITCODE -ne 0) { throw "Could not prepare $name" }
}

$engine = Join-Path (Split-Path $exe) 'gitdash-engine.exe'
$rows = & $engine --root $root --json | ConvertFrom-Json
if ($LASTEXITCODE -ne 0 -or $rows.Count -ne 9) { throw 'Installed engine failed to scan the sample workspace.' }
$app = Start-Process $exe -PassThru
try {
    for ($i = 0; $i -lt 60; $i++) {
        Start-Sleep -Milliseconds 500
        $app.Refresh()
        if ($app.HasExited) { throw 'GitDash exited at startup.' }
        if ($app.MainWindowHandle -ne 0) { break }
    }
    Start-Sleep -Seconds 6
    $app.Refresh()
    if ($app.HasExited -or $app.MainWindowHandle -eq 0 -or !$app.Responding) { throw 'No responsive app window.' }
    Write-Output "Installed GitDash opened a responsive window. Engine found $($rows.Count) repositories."
    # PrintWindow targets only the window of the process this test just launched.
    Add-Type -AssemblyName System.Drawing
    Add-Type @'
using System;
using System.Runtime.InteropServices;
public class Capture {
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr window, out Rect rect);
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int left, top, right, bottom; }
}
'@
    $bounds = New-Object Capture+Rect
    $window = $app.MainWindowHandle
    if (![Capture]::GetClientRect($window, [ref]$bounds)) { throw 'Window bounds unavailable.' }
    $bitmap = [Drawing.Bitmap]::new($bounds.right, $bounds.bottom)
    $graphics = [Drawing.Graphics]::FromImage($bitmap)
    $dc = $graphics.GetHdc()
    try { $captured = [Capture]::PrintWindow($window, $dc, 3) }
    finally { $graphics.ReleaseHdc($dc); $graphics.Dispose() }
    if ($captured) { $bitmap.Save("$env:RUNNER_TEMP/windows.png", [Drawing.Imaging.ImageFormat]::Png) }
    $bitmap.Dispose()
} finally {
    if (!$app.HasExited) { Stop-Process -Id $app.Id }
}
