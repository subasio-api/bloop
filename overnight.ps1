# Bloop overnight runner.
# Runs Claude Code headless, one task per run, until PROGRESS.md says ALL DONE,
# the stop time is reached, or MaxRuns is used up. If a run makes no progress
# (for example a usage limit was hit), it waits and tries again.
#
# Start it from C:\Dev\Bloop with:
#   powershell -ExecutionPolicy Bypass -File .\overnight.ps1

param(
    [int]$MaxRuns = 25,
    [string]$StopAt = "07:30",      # local time to stop starting new runs
    [int]$WaitMinutes = 30          # wait after a run that made no progress
)

Set-Location -Path $PSScriptRoot
$log = Join-Path $PSScriptRoot "overnight-log.txt"
$prompt = "You are running unattended overnight. Follow the 'How to run' section of OVERNIGHT.md exactly: do the next unfinished task, verify it, commit on the overnight branch, update PROGRESS.md, then stop."

function Log($msg) {
    $line = "[{0}] {1}" -f (Get-Date -Format "yyyy-MM-dd HH:mm:ss"), $msg
    Write-Host $line
    Add-Content -Path $log -Value $line
}

$stop = [datetime]::ParseExact($StopAt, "HH:mm", $null)
if ($stop -lt (Get-Date)) { $stop = $stop.AddDays(1) }
Log "Starting. Will stop starting new runs at $stop."

$noProgress = 0
for ($i = 1; $i -le $MaxRuns; $i++) {
    if ((Get-Date) -ge $stop) { Log "Stop time reached."; break }
    if ((Get-Content PROGRESS.md -Raw) -match "ALL DONE") { Log "ALL DONE found."; break }

    $before = (Get-FileHash PROGRESS.md).Hash
    Log "Run $i starting."
    claude -p $prompt --permission-mode acceptEdits *>> $log
    Log "Run $i finished (exit code $LASTEXITCODE)."
    $after = (Get-FileHash PROGRESS.md).Hash

    if ($before -eq $after) {
        $noProgress++
        if ($noProgress -ge 4) { Log "No progress 4 times in a row. Stopping."; break }
        Log "No progress (maybe a usage limit). Waiting $WaitMinutes minutes."
        Start-Sleep -Seconds ($WaitMinutes * 60)
    } else {
        $noProgress = 0
    }
}
Log "Runner finished."
