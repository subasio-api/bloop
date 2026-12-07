# Bloop overnight runner (Windows PowerShell 5.1 or 7).
# Starts a fresh headless Claude Code session per task/chunk until PROGRESS.md says ALL DONE.
#
# Start from C:\Dev\Beam with:
#   powershell -ExecutionPolicy Bypass -File .\overnight.ps1
# Options:
#   -StopAt 08:00     stop starting new runs at this local time (default: no stop time)
#   -MaxRuns 300      upper limit on runs
#   -Model opus       Claude model alias to use (default: your Claude Code default)
#   -WaitMinutes 30   wait after a usage limit before trying again
#   -StuckLimit 3     stop after this many runs in a row with no commit and no usage limit
#
# Usage limits (including the 5-hour limit): the runner waits and retries automatically, for up to a day.
# To stop safely: run  New-Item STOP  in this folder (from any window). The runner finishes the current
# run (or wakes from a wait), then exits. Ctrl+C also works but can cut a run off mid-task.

param(
    [string]$StopAt = "",
    [int]$MaxRuns = 80,
    [string]$Model = "",
    [int]$WaitMinutes = 30,
    [int]$StuckLimit = 3
)

Set-Location -Path $PSScriptRoot
$logDir = Join-Path $PSScriptRoot "overnight-logs"
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
$log = Join-Path $PSScriptRoot "overnight-log.txt"

function Log($msg) {
    $line = "[{0}] {1}" -f (Get-Date -Format "yyyy-MM-dd HH:mm:ss"), $msg
    Write-Host $line
    Add-Content -Path $log -Value $line -Encoding UTF8
}

# Keep the PC awake (not the display) while this window is running.
try {
    Add-Type -Namespace V1 -Name Power -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint esFlags);' -ErrorAction Stop
    [V1.Power]::SetThreadExecutionState([uint32]2147483649) | Out-Null   # ES_CONTINUOUS | ES_SYSTEM_REQUIRED
} catch { Log "Could not request keep-awake; set Windows sleep to Never while this runs." }

function Get-Head { (git rev-parse HEAD 2>$null | Out-String).Trim() }
function Get-ProgressHash { (Get-FileHash -Path (Join-Path $PSScriptRoot "PROGRESS.md")).Hash }
function Is-AllDone { (Get-Content -Path (Join-Path $PSScriptRoot "PROGRESS.md") -Raw) -match "ALL DONE" }

# Stop app processes that this checkout started (never the daily app elsewhere).
function Stop-OwnProcesses {
    Get-Process -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($PSScriptRoot, [System.StringComparison]::OrdinalIgnoreCase) -and $_.Id -ne $PID } |
        ForEach-Object { try { Stop-Process -Id $_.Id -Force -ErrorAction Stop } catch {} }
}

$stop = $null
if ($StopAt -ne "") {
    $stop = [datetime]::ParseExact($StopAt, "HH:mm", $null)
    if ($stop -lt (Get-Date)) { $stop = $stop.AddDays(1) }
    Log "Starting. Will stop starting new runs at $stop."
} else {
    Log "Starting. No stop time; runs until ALL DONE, $MaxRuns runs, or stuck."
}

$basePrompt = "You are running unattended overnight with nobody watching. Follow the 'How to run' section of OVERNIGHT.md exactly: first check git status and finish and commit any uncommitted work from a previous run, then do the next unfinished task, verify it, commit on the overnight branch, update PROGRESS.md, then stop. Never ask questions."
$limitPattern = "(?i)usage limit reached|limit reached.{0,40}reset|hit your (usage |session |weekly )?limit|5-hour limit|weekly limit|API Error: (429|529)|overloaded_error|credit balance is too low"

$stuck = 0
$limitWaits = 0
for ($i = 1; $i -le $MaxRuns; $i++) {
    if (Test-Path (Join-Path $PSScriptRoot "STOP")) { Remove-Item (Join-Path $PSScriptRoot "STOP") -Force; Log "STOP file found. Stopped safely between runs."; break }
    if ($stop -and (Get-Date) -ge $stop) { Log "Stop time reached."; break }
    if (Is-AllDone) { Log "ALL DONE found in PROGRESS.md."; break }

    $prompt = $basePrompt
    if ($stuck -gt 0) {
        $prompt += " NOTE: the previous run made no commit. First find out why (git status, the end of PROGRESS.md, the last log in overnight-logs). If a task cannot progress, mark it BLOCKED with the reason and move to the next eligible task."
    }

    $headBefore = Get-Head
    $progBefore = Get-ProgressHash
    $runLog = Join-Path $logDir ("run-{0:D3}-{1}.txt" -f $i, (Get-Date -Format "yyyyMMdd-HHmm"))

    $claudeArgs = @("-p", $prompt, "--permission-mode", "acceptEdits")
    if ($Model -ne "") { $claudeArgs += @("--model", $Model) }

    Log "Run $i starting (log: $(Split-Path $runLog -Leaf))."
    & claude @claudeArgs 2>&1 | ForEach-Object { "$_" } | Out-File -FilePath $runLog -Encoding UTF8
    $code = $LASTEXITCODE
    Stop-OwnProcesses
    Log "Run $i finished (exit code $code)."

    $output = ""
    if (Test-Path $runLog) { $output = Get-Content -Path $runLog -Raw -ErrorAction SilentlyContinue }
    $tail = ""
    if ($output) { $tail = $output.Substring([Math]::Max(0, $output.Length - 3000)) }

    $progressed = ((Get-Head) -ne $headBefore) -or ((Get-ProgressHash) -ne $progBefore)
    if ($progressed) {
        $stuck = 0
        $limitWaits = 0
        continue
    }

    if ($tail -match $limitPattern) {
        $limitWaits++
        if ($limitWaits -gt 48) { Log "Still limited after 48 waits. Stopping."; break }
        Log "Usage limit or overload detected. Waiting $WaitMinutes minutes, then trying again."
        for ($w = 0; $w -lt ($WaitMinutes * 6); $w++) { if (Test-Path (Join-Path $PSScriptRoot "STOP")) { break }; Start-Sleep -Seconds 10 }
        $i--   # a limit wait does not use up a run
        continue
    }

    $stuck++
    $dirty = (git status --porcelain 2>$null | Out-String).Trim()
    if ($dirty) { Log "No commit this run, and there are uncommitted changes (the next run is told to finish them)." }
    else { Log "No commit this run and nothing changed." }
    if ($stuck -ge $StuckLimit) {
        Log "No progress $StuckLimit runs in a row without a usage limit. Stopping. Read the newest logs in overnight-logs."
        break
    }
    Start-Sleep -Seconds 60
}

try { [V1.Power]::SetThreadExecutionState([uint32]2147483648) | Out-Null } catch {}
Log "Runner finished."
