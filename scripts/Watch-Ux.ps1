<#
.SYNOPSIS
Follow new UX markers in the current LeagueClient log until Ctrl+C.
Restart after changing sessions. Use -Replay to read once from the beginning.
.EXAMPLE
.\scripts\Watch-Ux.ps1 -Replay
.EXAMPLE
.\scripts\Watch-Ux.ps1 -Path 'D:\Logs\session_LeagueClient.log' -Replay
#>
[CmdletBinding()]
param([string]$Path, [switch]$Replay)

$ErrorActionPreference = 'Stop'
if (-not $Path) {
    $install = 'C:\Riot Games\League of Legends'
    $settings = Join-Path $env:ProgramData 'Riot Games\Metadata\league_of_legends.live\league_of_legends.live.product_settings.yaml'
    if (Test-Path -LiteralPath $settings) {
        foreach ($line in Get-Content -LiteralPath $settings) {
            if ($line -match '^\s*product_install_full_path:\s*(.+?)\s*$') {
                $install = $Matches[1].Trim('"').Trim("'")
                break
            }
        }
    }
    $folder = Join-Path $install 'Logs\LeagueClient Logs'
    $log = Get-ChildItem -LiteralPath $folder -File -Filter '*_LeagueClient.log' -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending | Select-Object -First 1
    $Path = $log.FullName
}
if (-not $Path -or -not (Test-Path -LiteralPath $Path -PathType Leaf)) {
    throw 'LeagueClient log not found. Specify -Path.'
}

# Never print raw text, names, IDs, arguments, or payloads.
$markers = [ordered]@{
    'BeginReadyCheck()' = 'ready'
    'Starting UX process' = 'start'
    'Unloading UX process' = 'close'
    'UX_PROCESS_REMOTING_CONNECTED' = 'connected'
    'UX_PROCESS_LOAD_COMPLETE' = 'loaded'
    'Ux state set to Quit' = 'quit-reported'
    'Failed to stop UX process gracefully' = 'timeout'
    'The UX process has stopped' = 'stopped'
    'OnEnterChampSelect' = 'select'
    'Showing ux timer' = 'show-timer'
    'EndReadyCheck()' = 'ready-end'
}
$matchMarker = [regex](($markers.Keys | ForEach-Object { [regex]::Escape($_) }) -join '|')
$read = @{ LiteralPath = $Path }
if (-not $Replay) {
    $read.Tail = 0
    $read.Wait = $true
}
$ready = $close = $null
Get-Content @read | ForEach-Object {
    $hit = $matchMarker.Match($_)
    if ($hit.Success -and $_ -match '^(\d{1,10})\.(\d{3})\|') {
        $ms = [long]$Matches[1] * 1000 + [long]$Matches[2]
        $event = $markers[$hit.Value]
        if ($event -eq 'ready') { $ready = $ms }
        if ($event -eq 'close') { $close = $ms }
        $elapsed = $null
        if ($event -in 'stopped','timeout' -and $null -ne $close) {
            $elapsed = $ms - $close
            if ($event -eq 'stopped') { $event = 'normal' }
            $close = $null
        }
        [pscustomobject]@{
            SessionMs = $ms
            SinceLastReadyMs = if ($null -ne $ready) { $ms - $ready }
            Event = $event
            CloseDurationMs = $elapsed
        }
    }
}
