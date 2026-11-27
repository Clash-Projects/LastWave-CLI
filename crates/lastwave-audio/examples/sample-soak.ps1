[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$PlaybackLog,
    [Parameter(Mandatory)][string]$Output
)
$ErrorActionPreference = 'Stop'
$taskStarted = Get-Content -LiteralPath $PlaybackLog -TotalCount 1 | ConvertFrom-Json
if ($taskStarted.event -ne 'started') { throw 'Playback log does not begin with a started record.' }
$taskSoak = Get-Process -Id $taskStarted.parent_pid -ErrorAction Stop
$taskMpv = Get-Process -Id $taskStarted.mpv_pid -ErrorAction Stop
$taskStart = $taskSoak.StartTime
$taskRecords = [System.Collections.Generic.List[object]]::new()
while (-not $taskSoak.HasExited) {
    $taskSoak.Refresh()
    $taskMpv.Refresh()
    $taskRecord = [pscustomobject]@{
        event = 'resources'
        seconds = [int]((Get-Date) - $taskStart).TotalSeconds
        parent_pid = $taskSoak.Id
        parent_cpu_seconds = $taskSoak.TotalProcessorTime.TotalSeconds
        parent_working_set = $taskSoak.WorkingSet64
        parent_private_bytes = $taskSoak.PrivateMemorySize64
        mpv_pid = $taskMpv.Id
        mpv_exited = $taskMpv.HasExited
        mpv_cpu_seconds = if ($taskMpv.HasExited) { $null } else { $taskMpv.TotalProcessorTime.TotalSeconds }
        mpv_working_set = if ($taskMpv.HasExited) { $null } else { $taskMpv.WorkingSet64 }
        mpv_private_bytes = if ($taskMpv.HasExited) { $null } else { $taskMpv.PrivateMemorySize64 }
    }
    $taskRecords.Add($taskRecord)
    $taskRecord | ConvertTo-Json -Compress | Add-Content -LiteralPath $Output -Encoding utf8
    Start-Sleep -Seconds 10
}
# Retain the original Process object so a reused PID cannot be mistaken for this child.
$taskMpv.Refresh()
$taskComplete = Get-Content -LiteralPath $PlaybackLog -Tail 1 | ConvertFrom-Json
[pscustomobject]@{
    event = 'finished'
    playback_completed = $taskComplete.event -eq 'complete'
    playback_seconds = $taskComplete.seconds
    mpv_exited = $taskMpv.HasExited
    samples = $taskRecords.Count
    parent_peak_working_set = ($taskRecords | Measure-Object -Property parent_working_set -Maximum).Maximum
    mpv_peak_working_set = ($taskRecords | Measure-Object -Property mpv_working_set -Maximum).Maximum
} | ConvertTo-Json -Compress | Add-Content -LiteralPath $Output -Encoding utf8
if ($taskComplete.event -ne 'complete' -or -not $taskMpv.HasExited) { exit 1 }
