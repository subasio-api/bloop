# Bloop overnight runner (Windows PowerShell 5.1 or 7).
# Starts a fresh headless Claude Code session per run until the top of PROGRESS.md says ALL WORK COMPLETE.
#
# Start from C:\Dev\Beam with:
#   powershell -ExecutionPolicy Bypass -File .\overnight.ps1
# Options:
#   -StopAt 08:00       stop starting new runs at this local time (default: no stop time)
#   -MaxRuns 80         upper limit on runs
#   -Model opus         use this model for every run (default: opus for [hard] items, sonnet for the rest)
#   -WaitMinutes 30     wait after a usage limit before trying again
#   -StuckLimit 3       stop after this many runs in a row with no commit and no usage limit
#   -MaxRunMinutes 180  safety net for a stuck run (not a work limit): end it, and everything it started
#
# Usage limits (including the 5-hour limit): the runner waits, then continues the interrupted session,
# for up to a day. That uses "claude -c" (the latest session in this folder), so don't use Claude Code
# in this folder yourself while the runner is going.
# To stop safely: run  New-Item STOP  in this folder (from any window). The runner finishes the current
# run (or wakes from a wait), then exits. Ctrl+C also works but can cut a run off mid-task.

param(
    [string]$StopAt = "",
    [int]$MaxRuns = 80,
    [string]$Model = "",
    [int]$WaitMinutes = 30,
    [int]$StuckLimit = 15,
    [int]$MaxRunMinutes = 240
)

Set-Location -Path $PSScriptRoot
$logDir = Join-Path $PSScriptRoot "overnight-logs"
New-Item -ItemType Directory -Force -Path $logDir | Out-Null
$log = Join-Path $PSScriptRoot "overnight-log.txt"
$env:CLAUDE_CONFIG_DIR = "$env:USERPROFILE\.claude-alt"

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

# Only the first lines count: the "FINAL" item further down quotes the phrase.
function Is-AllDone {
    $top = Get-Content -Path (Join-Path $PSScriptRoot "PROGRESS.md") -TotalCount 5
    [bool]($top -cmatch '^[#*\s]*ALL WORK COMPLETE')
}

# The item the next run starts on: the one in progress, else the first in Next that isn't [blocked].
function Get-TopItem {
    $section = ""
    foreach ($line in Get-Content -Path (Join-Path $PSScriptRoot "PROGRESS.md") -Encoding UTF8) {
        if ($line -match '^## (.+?)\s*$') { $section = $Matches[1]; continue }
        if ($section -ne "In progress" -and $section -ne "Next") { continue }
        if ($line -match '^\d+[a-z]?\.\s' -and $line -notmatch '\[blocked\]') { return $line }
    }
    return ""
}

# Stop app processes that this checkout started (never the daily app elsewhere).
function Stop-OwnProcesses {
    Get-Process -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -and $_.Path.StartsWith($PSScriptRoot, [System.StringComparison]::OrdinalIgnoreCase) -and $_.Id -ne $PID } |
        ForEach-Object { try { Stop-Process -Id $_.Id -Force -ErrorAction Stop } catch {} }
}

function Get-Processes { @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue) }

# Remember everything a run has started, so it can be ended even after its parent has gone.
# $seen maps process id to start time.
function Add-Descendants($seen, $procs) {
    $alive = @{}
    foreach ($p in $procs) { $alive[[int]$p.ProcessId] = $p.CreationDate }
    do {
        $grew = $false
        foreach ($p in $procs) {
            $id = [int]$p.ProcessId
            $parent = [int]$p.ParentProcessId
            if ($seen.ContainsKey($id) -or -not $seen.ContainsKey($parent)) { continue }
            # A reused process id is not the process we saw.
            if ($alive.ContainsKey($parent) -and $alive[$parent] -ne $seen[$parent]) { continue }
            if ($p.CreationDate -lt $seen[$parent]) { continue }
            $seen[$id] = $p.CreationDate
            $grew = $true
        }
    } while ($grew)
}

# Whether a process is something a run left behind. $alive holds the ids of all running processes.
function Test-Leftover($p, $seen, $alive) {
    $id = [int]$p.ProcessId
    if ($id -eq $PID) { return $false }
    $mine = $seen.ContainsKey($id) -and $seen[$id] -eq $p.CreationDate
    $orphan = -not $alive.ContainsKey([int]$p.ParentProcessId)
    $exe = [string]$p.ExecutablePath
    $command = ([string]$p.CommandLine).Replace('/', '\') -replace '\\+', '\' -replace '\\\.bin\\\.\.\\', '\'

    # Playwright's own Chromium, Firefox and WebKit.
    if ($exe -match '\\ms-playwright\\') { return ($mine -or $orphan) }
    # The user's installed browsers are never touched, except a copy a test started with a throwaway profile.
    if ($p.Name -match '^(chrome|msedge|brave|firefox)\.exe$') {
        if ($command -match '\\Temp\\bloop-') { return $true }
        return ($command -match '\\Temp\\playwright' -and ($mine -or $orphan))
    }
    if ($mine) { return ($p.Name -match '^(node|workerd|esbuild|cmd|bash|sh|powershell|pwsh|conhost|claude)\.exe$') }
    # Dev servers and test runners of this folder that slipped out of the run's process tree.
    $tools = [regex]::Escape("$PSScriptRoot\node_modules\") + '(vite\\|vitest\\|wrangler|workerd|miniflare|@cloudflare\\|@esbuild\\|playwright|@playwright\\)'
    return ($p.Name -match '^(node|workerd|esbuild)\.exe$' -and $command -match $tools)
}

function Stop-Leftovers($seen) {
    & cmd.exe /c "npm run stop >nul 2>&1"
    Stop-OwnProcesses
    # Twice: ending a test runner can leave its browsers without a parent.
    foreach ($pass in 1, 2) {
        $procs = Get-Processes
        Add-Descendants $seen $procs
        $alive = @{}
        foreach ($p in $procs) { $alive[[int]$p.ProcessId] = $true }
        foreach ($p in $procs) {
            if (Test-Leftover $p $seen $alive) { Stop-Process -Id $p.ProcessId -Force -ErrorAction SilentlyContinue }
        }
        Start-Sleep -Seconds 2
    }
}

# One Claude Code run with a time limit. The prompt goes in on stdin, so it needs no quoting.
function Invoke-Run($exe, $arguments, $prompt, $runLog) {
    $inFile = "$runLog.in"
    $errFile = "$runLog.err"
    Set-Content -Path $inFile -Value $prompt -Encoding ASCII
    $seen = @{}
    $timedOut = $false
    $p = Start-Process -FilePath $exe -ArgumentList $arguments -NoNewWindow -PassThru `
        -RedirectStandardInput $inFile -RedirectStandardOutput $runLog -RedirectStandardError $errFile
    if (-not $p) { Log "Could not start $exe."; return @{ TimedOut = $false; Code = -1 } }
    $null = $p.Handle   # without this, Windows PowerShell loses the exit code
    try {
        $seen[$p.Id] = (Get-CimInstance Win32_Process -Filter "ProcessId=$($p.Id)").CreationDate
        $deadline = (Get-Date).AddMinutes($MaxRunMinutes)
        while (-not $p.WaitForExit(10000)) {
            Add-Descendants $seen (Get-Processes)
            if ((Get-Date) -ge $deadline) { $timedOut = $true; break }
        }
    } finally {
        if (-not $p.HasExited) {
            & taskkill.exe /pid $p.Id /t /f 2>$null | Out-Null
            $p.WaitForExit(10000) | Out-Null
        }
        Stop-Leftovers $seen
        if (Test-Path $errFile) { Get-Content -Path $errFile -Encoding UTF8 | Add-Content -Path $runLog -Encoding UTF8 }
        Remove-Item -Path $inFile, $errFile -Force -ErrorAction SilentlyContinue
    }
    return @{ TimedOut = $timedOut; Code = $p.ExitCode }
}

$stop = $null
if ($StopAt -ne "") {
    $stop = [datetime]::ParseExact($StopAt, "HH:mm", $null)
    if ($stop -lt (Get-Date)) { $stop = $stop.AddDays(1) }
    Log "Starting. Will stop starting new runs at $stop."
} else {
    Log "Starting. No stop time; runs until ALL WORK COMPLETE, $MaxRuns runs, or stuck."
}

$claude = (Get-Command claude -CommandType Application -ErrorAction Stop | Select-Object -First 1).Source
$basePrompt = "You are running unattended overnight with nobody watching. Follow the 'How to run' section of OVERNIGHT.md exactly: first check git status and finish and commit any uncommitted work from a previous run, then do up to 4 related items from 'Next' in PROGRESS.md, committing each finished item on the overnight branch as soon as its tests pass, then stop. NEVER stop in the middle of an item: always finish it fully (code, tests, PROGRESS.md, commit). Only start another item if the run is under ~50 minutes. Accuracy and completeness always come before speed. Never ask questions."
$resumePrompt = "You were interrupted by a usage limit. Check git status and PROGRESS.md, then continue the in-progress item."
$hardPrompt = " This is a [hard] run: work only on items tagged [hard], in order, and end the run when the next unfinished item is not tagged [hard]."
$easyPrompt = " This is a normal run: work only on items NOT tagged [hard], in order, and end the run when the next unfinished item is tagged [hard]."
$limitPattern = "(?i)usage limit reached|limit reached.{0,40}reset|hit your (usage |session |weekly )?limit|5-hour limit|weekly limit|API Error: (429|529)|overloaded_error|credit balance is too low"

$stuck = 0
$limitWaits = 0
$resume = $false
$hard = $false
for ($i = 1; $i -le $MaxRuns; $i++) {
    if (Test-Path (Join-Path $PSScriptRoot "STOP")) { Remove-Item (Join-Path $PSScriptRoot "STOP") -Force; Log "STOP file found. Stopped safely between runs."; break }
    if (Is-AllDone) { Log "All work complete - stopping."; break }
    if ($stop -and (Get-Date) -ge $stop) { Log "Stop time reached."; break }

    # A continued session keeps the kind, and so the model, it started with.
    $topLine = Get-TopItem
    $itemNum = 0
    if ($topLine -match '^(\d+)[a-z]?\.') { $itemNum = [int]$Matches[1] }
    $uiMode = ($itemNum -ge 81) -or ($topLine -match '(C-wire|F1|F2|B1|B3|B4|B5|G:|L:|screenshot|UI|ui)')
    $altSettings = "$env:USERPROFILE\.claude-alt\settings.json"
    if (Test-Path $altSettings) {
        try {
            $cfg = Get-Content $altSettings -Raw | ConvertFrom-Json
            foreach ($k in @("impeccable@impeccable", "ui-ux-pro-max@ui-ux-pro-max-skill", "emil@emilkowalski")) {
                if ($cfg.enabledPlugins.PSObject.Properties[$k]) { $cfg.enabledPlugins.$k = $uiMode }
            }
            $cfg | ConvertTo-Json -Depth 10 | Set-Content $altSettings -Encoding UTF8
        } catch {}
    }
    if (-not $resume) {
        $hard = $topLine -match '^\d+[a-z]?\.\s+\[hard\]'
    }
    $runModel = if ($Model -ne "") { $Model } elseif ($hard) { "opus" } else { "sonnet" }
    $kindPrompt = if ($hard) { $hardPrompt } else { $easyPrompt }

    $prompt = $basePrompt
    if ($stuck -gt 0) {
        $prompt += " NOTE: the previous run made no commit. First find out why (git status, PROGRESS.md, the end of the last log in overnight-logs). If an item cannot progress, mark it [blocked] as OVERNIGHT.md says, commit, and take the next one."
    }
    $claudeArgs = @("-p", "--permission-mode", "acceptEdits", "--model", $runModel)
    if ($resume) {
        $prompt = $resumePrompt
        # stay on .claude-alt disk state without cross-profile -c
    }
    $prompt += $kindPrompt

    $headBefore = Get-Head
    $runLog = Join-Path $logDir ("run-{0:D3}-{1}.txt" -f $i, (Get-Date -Format "yyyyMMdd-HHmm"))

    Log "Run $i starting on $runModel$(if ($hard) { ' [hard]' })$(if ($resume) { ' (continuing the interrupted session)' }) (log: $(Split-Path $runLog -Leaf))."
    $result = Invoke-Run $claude $claudeArgs $prompt $runLog
    Get-ChildItem "E:\BeamScratch\tmp" -Force -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
    $tr = Join-Path $PSScriptRoot "test-results"
    if (Test-Path $tr) { Remove-Item $tr -Recurse -Force -ErrorAction SilentlyContinue }
    Get-ChildItem "E:\BeamScratch\tmp" -Force -ErrorAction SilentlyContinue | Remove-Item -Recurse -Force -ErrorAction SilentlyContinue
    $tr = Join-Path $PSScriptRoot "test-results"
    if (Test-Path $tr) { Remove-Item $tr -Recurse -Force -ErrorAction SilentlyContinue }
    if ($result.TimedOut) { Log "Run $i timed out." }
    else { Log "Run $i finished (exit code $($result.Code))." }

    $output = ""
    if (Test-Path $runLog) { $output = Get-Content -Path $runLog -Raw -ErrorAction SilentlyContinue }
    $tail = ""
    if ($output) { $tail = $output.Substring([Math]::Max(0, $output.Length - 3000)) }

    $committed = (Get-Head) -ne $headBefore
    if ($committed) {
        $stuck = 0
        $limitWaits = 0
    }
    $resume = $false

    # A run that succeeded and committed may mention limits without having hit one.
    if (-not $result.TimedOut -and $tail -match $limitPattern -and ($result.Code -ne 0 -or -not $committed)) {
        $limitWaits++
        if ($limitWaits -gt 200) { Log "Still limited after 48 waits. Stopping."; break }
        Log "Usage limit or overload detected. Waiting $WaitMinutes minutes, then trying again."
        for ($w = 0; $w -lt ($WaitMinutes * 6); $w++) { if (Test-Path (Join-Path $PSScriptRoot "STOP")) { break }; Start-Sleep -Seconds 10 }
        $resume = $true
        $i--   # a limit wait does not use up a run
        continue
    }
    if ($committed) { continue }

    $stuck++
    $dirty = (git status --porcelain 2>$null | Out-String).Trim()
    if ($dirty) { Log "No commit this run, and there are uncommitted changes (the next run is told to finish them)." }
    else { Log "No commit this run and nothing changed." }
    if ($stuck -ge $StuckLimit) {
        Log "No progress in $StuckLimit runs - stopping."
        break
    }
    Start-Sleep -Seconds 60
}

try { [V1.Power]::SetThreadExecutionState([uint32]2147483648) | Out-Null } catch {}
Log "Runner finished."





