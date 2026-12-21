<#
.SYNOPSIS
Read phase and UX markers from a saved LeagueClient log. No process access.
.EXAMPLE
./scripts/Measure-LeagueSession.ps1 -Path ./session_LeagueClient.log
#>
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Path)

$ErrorActionPreference = 'Stop'
$game = 0
$inGame = $false
$exitMs = $null
$startMs = $null
$ux = 'unknown'
$pattern = "Starting UX process|The UX process has stopped|Failed to stop UX process gracefully|LogStateExit 'Gameflow::(?:GameStart|InProgress)'|BeginReadyCheck\(\)|OnEnterLobby|UX_PROCESS_LOAD_COMPLETE"
Get-Content -LiteralPath $Path | ForEach-Object {
    $line = $_
    if ($line -notmatch $pattern) { return }
    $marker = $Matches[0]
    if ($line -notmatch '^(\d{1,10})\.(\d{3})\|') { return }
    $ms = [long]$Matches[1] * 1000 + [long]$Matches[2]
    $delta = $null
    switch ($marker) {
        "LogStateExit 'Gameflow::GameStart'" {
            $inGame = $true
            $exitMs = $null
            $event = 'game-start-exit'
        }
        "LogStateExit 'Gameflow::InProgress'" {
            if ($inGame) { $game++ }
            $inGame = $false
            $exitMs = $ms
            $event = 'in-progress-exit'
        }
        'Starting UX process' {
            $startMs = $ms
            $ux = 'starting'
            $event = 'ux-start'
            if ($null -ne $exitMs) {
                $delta = $ms - $exitMs
                $exitMs = $null
            }
        }
        'UX_PROCESS_LOAD_COMPLETE' { $event = 'ux-loaded'; $ux = 'loaded' }
        'The UX process has stopped' {
            $event = 'ux-stop'
            $ux = 'stopped'
            if ($null -ne $startMs) { $delta = $ms - $startMs }
            $startMs = $null
        }
        'Failed to stop UX process gracefully' {
            $event = 'ux-timeout'
            $ux = 'unknown'
            $startMs = $null
        }
        'BeginReadyCheck()' { $event = 'ready' }
        'OnEnterLobby' { $event = 'lobby' }
    }
    [pscustomobject]@{
        SessionMs = $ms
        GameIntervals = $game
        Event = $event
        LastUxMarker = $ux
        ExitToUxStartMs = if ($event -eq 'ux-start') { $delta }
        UxStartToStopMs = if ($event -eq 'ux-stop') { $delta }
    }
}
