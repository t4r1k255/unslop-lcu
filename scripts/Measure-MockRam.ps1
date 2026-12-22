param(
    [Parameter(Mandatory)] [string] $MockExe,
    [Parameter(Mandatory)] [string] $UiExe,
    [ValidateSet('mock-lcu', 'unslop-service')] [string] $ServiceProcessName = 'mock-lcu',
    [ValidateSet(450, 2400)] [int] $QueueId = 2400,
    [ValidateSet('--mock-lockfile', '--service-lockfile')] [string] $UiFlag = '--mock-lockfile'
)

$ErrorActionPreference = 'Stop'
$mockPath = (Resolve-Path -LiteralPath $MockExe).Path
$uiPath = (Resolve-Path -LiteralPath $UiExe).Path
$mockLockfile = Join-Path ([IO.Path]::GetTempPath()) ("unslop-bench-{0}.lockfile" -f [guid]::NewGuid())
$mockProcess = $null
$uiProcess = $null
$fields = @()

$scenarioArg = if ($ServiceProcessName -eq 'unslop-service') {
    $s = if ($QueueId -eq 450) { 'aram' } else { 'mayhem' }
    " --scenario $s"
} else {
    ''
}

try {
    $mockProcess = Start-Process -FilePath $mockPath -ArgumentList "--lockfile `"$mockLockfile`" --port 0$scenarioArg" -WindowStyle Hidden -PassThru
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    do {
        if ($mockProcess.HasExited) { throw 'Service process exited during startup.' }
        if (Test-Path -LiteralPath $mockLockfile) {
            $lockfileContent = [string](Get-Content -LiteralPath $mockLockfile -Raw)
            $fields = $lockfileContent.Trim().Split(':')
            if ($fields.Count -eq 5 -and $fields[0] -eq $ServiceProcessName -and $fields[1] -eq $mockProcess.Id) { break }
        }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($fields.Count -ne 5 -or $fields[0] -ne $ServiceProcessName -or $fields[1] -eq '' -or $fields[1] -ne $mockProcess.Id) {
        throw "The benchmark discovery lockfile for $ServiceProcessName could not be verified."
    }
    $mockPort = [uint16] $fields[2]
    if ($mockPort -eq 0) { throw 'The service did not bind a port.' }

    $uiProcess = Start-Process -FilePath $uiPath -ArgumentList "$UiFlag `"$mockLockfile`"" -WindowStyle Normal -PassThru
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        $uiProcess.Refresh()
        if ($uiProcess.HasExited) { throw 'Unslop exited during startup.' }
        if ($uiProcess.MainWindowTitle -ne '') { break }
        Start-Sleep -Milliseconds 100
    } while ([DateTime]::UtcNow -lt $deadline)
    if ($uiProcess.MainWindowTitle -eq '') { throw 'The Unslop window did not open.' }

    $mockBase = "https://127.0.0.1:$mockPort"
    $phaseUrl = "$mockBase/__mock/advance"
    $mockUser = "riot:$($fields[3])"
    $lobby = "{`"queueId`":$QueueId}" | & curl.exe --disable --noproxy '*' --insecure --silent --show-error --fail --max-time 5 --user $mockUser --header 'Content-Type: application/json' --data-binary '@-' "$mockBase/lol-lobby/v2/lobby"
    if ($LASTEXITCODE -ne 0 -or ($lobby | ConvertFrom-Json).gameConfig.queueId -ne $QueueId) { throw "The queue $QueueId lobby was not created." }
    foreach ($phase in @('Lobby', 'Matchmaking', 'ReadyCheck', 'ChampSelect', 'GameStart', 'InProgress', 'WaitingForStats', 'PreEndOfGame', 'EndOfGame')) {
        if ($phase -eq 'ChampSelect') {
            & curl.exe --disable --noproxy '*' --insecure --silent --show-error --fail --max-time 5 --user $mockUser --request POST "$mockBase/lol-matchmaking/v1/ready-check/accept" | Out-Null
            if ($LASTEXITCODE -ne 0) { throw 'The ready check was not accepted.' }
        }
        if ($phase -ne 'Lobby' -and ($phase -ne 'ChampSelect' -or $ServiceProcessName -eq 'mock-lcu')) {
            $response = & curl.exe --disable --noproxy '*' --insecure --silent --show-error --fail --max-time 5 --user $mockUser --request POST $phaseUrl
            if ($LASTEXITCODE -ne 0 -or ($response | ConvertFrom-Json) -ne $phase) { throw "Service did not enter $phase." }
        }

        foreach ($sampleIndex in 1..8) {
            Start-Sleep -Milliseconds 250
            $uiProcess.Refresh()
            $mockProcess.Refresh()
            if ($uiProcess.HasExited -or $mockProcess.HasExited) { throw "A benchmark process exited during $phase." }
            [pscustomobject]@{
                QueueId = $QueueId
                Service = $ServiceProcessName
                Phase = $phase
                Sample = $sampleIndex
                UiWorkingSetMiB = [math]::Round($uiProcess.WorkingSet64 / 1MB, 2)
                MockWorkingSetMiB = [math]::Round($mockProcess.WorkingSet64 / 1MB, 2)
                TotalWorkingSetMiB = [math]::Round(($uiProcess.WorkingSet64 + $mockProcess.WorkingSet64) / 1MB, 2)
                TotalPrivateBytesMiB = [math]::Round(($uiProcess.PrivateMemorySize64 + $mockProcess.PrivateMemorySize64) / 1MB, 2)
            }
        }
    }
} finally {
    foreach ($ownedProcess in @($uiProcess, $mockProcess)) {
        if ($null -ne $ownedProcess) {
            if (-not $ownedProcess.HasExited) { Stop-Process -InputObject $ownedProcess }
            $ownedProcess.Dispose()
        }
    }
    if (Test-Path -LiteralPath $mockLockfile) { Remove-Item -LiteralPath $mockLockfile }
}
