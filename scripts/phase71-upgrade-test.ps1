param(
    [Parameter(Mandatory)][string]$EarlierInstaller,
    [Parameter(Mandatory)][string]$EarlierExecutable,
    [Parameter(Mandatory)][string]$NewerInstaller,
    [Parameter(Mandatory)][string]$NewerExecutable
)
$ErrorActionPreference = 'Stop'
$name = 'Pigeon QA Upgrade'
$out = (Resolve-Path -LiteralPath 'test-results/phase-7.1').Path
$destination = Join-Path $out 'installed-qa-upgrade'
$evidence = Join-Path $out 'upgrade'
$app = Join-Path $destination 'pigeon.exe'
$uninstall = Join-Path $destination 'uninstall.exe'
$registry = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$name"
$machine = "HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$name"
$shortcutName = "$name.lnk"
$programFolders = @([Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('CommonPrograms'))
function Get-UpgradeShortcut {
    foreach ($folder in $programFolders) {
        if ($folder -and (Test-Path -LiteralPath $folder)) {
            Get-ChildItem -LiteralPath $folder -Filter $shortcutName -File -Recurse
        }
    }
}
if ((Test-Path -LiteralPath $registry) -or (Test-Path -LiteralPath $machine) -or
    (Test-Path -LiteralPath $destination) -or (Get-UpgradeShortcut)) {
    throw 'An existing QA installation or test destination would overlap. Preserving it.'
}
New-Item -ItemType Directory -Path $evidence -Force | Out-Null
$expectedOld = (Get-FileHash -LiteralPath $EarlierExecutable).Hash
$expectedNew = (Get-FileHash -LiteralPath $NewerExecutable).Hash
$report = [ordered]@{
    installMode = 'Per-user version-changing NSIS upgrade using separately packaged QA binaries on the development workstation'
    earlierInstallerSha256 = (Get-FileHash -LiteralPath $EarlierInstaller).Hash
    newerInstallerSha256 = (Get-FileHash -LiteralPath $NewerInstaller).Hash
    earlierExecutableSha256 = $expectedOld
    newerExecutableSha256 = $expectedNew
    earlierInstalled = $false
    upgraded = $false
    oldShortcutVerified = $false
    newShortcutVerified = $false
    licenseNoticeInstalled = $false
    qaSetupRemoved = $false
}
function Assert-Installation($version, $expectedHash) {
    $metadata = Get-ItemProperty -LiteralPath $registry
    if ($metadata.DisplayVersion -ne $version -or (Get-FileHash -LiteralPath $app).Hash -ne $expectedHash) {
        throw "The installed executable or registry version does not match $version."
    }
    $links = @(Get-UpgradeShortcut)
    if ($links.Count -ne 1) { throw 'Expected one QA Start Menu shortcut.' }
    $target = (New-Object -ComObject WScript.Shell).CreateShortcut($links[0].FullName).TargetPath
    if ($target -ne $app) {throw 'The Start Menu path did not match the QA install directory.'}
}
function Run-Installer($file, $arguments) {
    $installer = (Resolve-Path -LiteralPath $file).Path
    $result = Start-Process -FilePath $installer -ArgumentList $arguments -PassThru -Wait -WindowStyle Hidden
    if ($result.ExitCode -ne 0) { throw "NSIS exited with code $($result.ExitCode)." }
}

try {
    Run-Installer $EarlierInstaller @('/S', "/D=$destination")
    Assert-Installation '0.1.0-dev' $expectedOld
    $report.earlierInstalled = $true
    $report.oldShortcutVerified = $true
    node scripts/phase71-upgrade-profile.mjs seed $app $evidence
    if ($LASTEXITCODE -ne 0) {throw 'Seeding from the earlier installed executable failed.'}

    # Allow the new installer to discover and update the registered earlier path.
    Run-Installer $NewerInstaller @('/S')
    Assert-Installation '0.1.1-dev' $expectedNew
    $report.upgraded = $true
    $report.newShortcutVerified = $true
    $installedNotice = Join-Path $destination 'THIRD_PARTY_NOTICES.txt'
    $report.licenseNoticeInstalled = (Test-Path -LiteralPath $installedNotice) -and
        ((Get-FileHash -LiteralPath $installedNotice).Hash -eq (Get-FileHash -LiteralPath 'THIRD_PARTY_NOTICES.txt').Hash)
    node scripts/phase71-upgrade-profile.mjs verify $app $evidence
    if ($LASTEXITCODE -ne 0) {throw 'Verifying the upgraded synthetic workspace failed.'}
} finally {
    if ((Test-Path -LiteralPath $uninstall) -and (Test-Path -LiteralPath $app) -and
        ((Get-FileHash -LiteralPath $app).Hash -in @($expectedOld, $expectedNew))) {
        if ((Test-Path -LiteralPath (Join-Path $evidence 'private-upgrade-state')) -and
            -not (Test-Path -LiteralPath (Join-Path $evidence 'upgrade-data.json'))) {
            node scripts/phase71-upgrade-profile.mjs cleanup $app $evidence
            $report.failedTestCredentialCleanup = $LASTEXITCODE -eq 0
        }
        Run-Installer $uninstall @('/S')
        $report.qaSetupRemoved = -not (Test-Path -LiteralPath $app) -and -not (Test-Path -LiteralPath $registry) -and -not (Get-UpgradeShortcut)
    }
    $report | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $evidence 'upgrade-installation.json') -Encoding utf8
}
if (-not ($report.upgraded -and $report.qaSetupRemoved)) { exit 1 }
