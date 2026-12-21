<#
.SYNOPSIS
Summarize startup milestones from a saved LeagueClient log, without reading processes.
.EXAMPLE
./scripts/Measure-LeagueStartup.ps1 -Path ./session_LeagueClient.log -ListPlugins
#>
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Path, [switch]$ListPlugins)

$ErrorActionPreference = 'Stop'
$plugins = [ordered]@{}
$firstSample = $null
$samples = 0
$uxStart = $null
$uxLoaded = $null
$initEnd = $null
Get-Content -LiteralPath $Path | ForEach-Object {
    if ($_ -notmatch '^(\d{1,10})\.(\d{3})\|') { return }
    $ms = [long]$Matches[1] * 1000 + [long]$Matches[2]
    if ($_ -match '\|\s*Plugin Manager\| Initialized plugin (rcp-be-[a-z0-9-]+)\s*$') {
        $name = $Matches[1]
        if (!$plugins.Contains($name)) { $plugins[$name] = $ms }
    } elseif ($_ -match '\|\s*perf\.primary\.memoryuse:\s*[0-9.]+\s*$') {
        $samples++
        if ($null -eq $firstSample) { $firstSample = $ms }
    } elseif ($null -eq $initEnd -and $_ -match '\|\s*Phase End - Initializing plugins') {
        $initEnd = $ms
    } elseif ($null -eq $uxStart -and $_ -match 'Starting UX process') {
        $uxStart = $ms
    } elseif ($null -eq $uxLoaded -and $_ -match 'UX_PROCESS_LOAD_COMPLETE') {
        $uxLoaded = $ms
    }
}
if ($ListPlugins) {
    foreach ($entry in $plugins.GetEnumerator()) {
        [pscustomobject]@{ Plugin = $entry.Key; InitializedMs = $entry.Value }
    }
    return
}
$ready = $null
if ($null -ne $firstSample) {
    $ready = @($plugins.Values | Where-Object { $_ -le $firstSample }).Count
}
[pscustomobject]@{
    UxStartMs = $uxStart
    FirstPrimaryMemoryUseMs = $firstSample
    PrimaryMemoryUseSamples = $samples
    PluginsAtFirstSample = $ready
    UniqueBackendPlugins = $plugins.Count
    PluginPhaseEndMs = $initEnd
    UxLoadedMs = $uxLoaded
}
