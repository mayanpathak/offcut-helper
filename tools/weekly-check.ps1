# Offcut Helper, the weekly real check (plan section 3: "a weekly real
# download on the founder's PC by one command, never in CI").
#
# Double-click weekly-check.cmd. It asks the helper for one real video's
# details, downloads 20 seconds of it, checks the file, and says PASS or
# FAIL. This is how the founder finds out that YouTube changed something
# before users do.
#
# The link comes from the variable OFFCUT_HELPER_CHECK_LINK, or from the
# first line of <kit>\weekly\link.txt (outside the repository). It is never
# printed and never written: the screen and the log hold error codes,
# versions, sizes and times only.
#
# By default the installed helper is used (it is started if it is not
# running). -Helper <offcut-helper.exe> uses a built one instead, with the
# tools in -Tools <folder>. -Fake (a developer's build only) starts that
# helper as the fake helper, so this script itself can be tested with the
# contract's scripted videos and no real call (tools/weekly-check-test.sh).
#
# One line is added to <kit>\weekly\log.txt each time.
#
# Windows PowerShell 5.1; plain ASCII on purpose.
param(
    [string]$Helper = "",
    [string]$Tools = "",
    [string]$Kit = "",
    [switch]$Fake,
    [switch]$NoPause
)

$ErrorActionPreference = "Continue"
if ($Kit -eq "") { $Kit = $env:OFFCUT_HELPER_KIT }
if (-not $Kit) { $Kit = "C:\Users\Mayan\offcut-helper-kit" }
$weekly = Join-Path $Kit "weekly"
$linkFile = Join-Path $weekly "link.txt"
$logFile = Join-Path $weekly "log.txt"
$routeProbe = Join-Path $Kit "route-probe\target\debug\route-probe.exe"
$origin = "https://offcut-one.vercel.app"
$ports = 38917, 41873, 46391
$installed = Join-Path $env:LOCALAPPDATA "Programs\Offcut Helper\offcut-helper.exe"
$failed = 0
$firstCode = "-"
$facts = @{}

function Check([string]$name, [bool]$ok, [string]$note = "") {
    if (-not $ok) { $script:failed++ }
    $mark = "FAIL  "
    if ($ok) { $mark = "ok    " }
    $tail = ""
    if ($note -ne "") { $tail = "  [" + $note + "]" }
    Write-Host ($mark + $name + $tail)
}

# One call as Offcut's page would make it. Returns the answer's text, "" on failure.
function Call([int]$port, [string]$method, [string]$path, [string]$body = "", [string]$outFile = "") {
    $curlArgs = @("-s", "--max-time", "300", "-X", $method, "-H", "Origin: $origin", "-H", "X-Offcut-Helper: 1")
    $tmp = ""
    if ($body -ne "") {
        $tmp = [System.IO.Path]::GetTempFileName()
        [System.IO.File]::WriteAllText($tmp, $body)
        $curlArgs += @("-H", "Content-Type: application/json", "--data-binary", "@$tmp")
    }
    if ($outFile -ne "") { $curlArgs += @("-o", $outFile, "-w", "%{http_code}") }
    $curlArgs += "http://127.0.0.1:$port$path"
    $answer = & curl.exe @curlArgs 2>$null
    if ($tmp -ne "") { Remove-Item $tmp -ErrorAction SilentlyContinue }
    return [string]($answer -join "")
}

# The contract's error code in an answer, or "".
function Code-Of([string]$text) {
    if ($text -notlike '*"error"*') { return "" }
    try { return [string](($text | ConvertFrom-Json).error.code) } catch { return "" }
}

function Keep-Code([string]$code) {
    if ($code -ne "" -and $script:firstCode -eq "-") { $script:firstCode = $code }
}

function Find-Helper([int[]]$where, [int]$seconds) {
    $until = (Get-Date).AddSeconds($seconds)
    while ($true) {
        foreach ($port in $where) {
            $text = Call $port "GET" "/v1/hello"
            if ($text -like '*"app":"offcut-helper"*') {
                $hello = $text | ConvertFrom-Json
                # The fake helper has no Deno: there, answering is enough.
                if ($Fake -or ($hello.tools.ytdlp -and $hello.tools.deno -and $hello.tools.ffmpeg)) {
                    return @{ Port = $port; Hello = $hello }
                }
            }
        }
        if ((Get-Date) -gt $until) { return $null }
        Start-Sleep -Milliseconds 500
    }
}

Write-Host ("Offcut Helper, weekly check, " + (Get-Date -Format "yyyy-MM-dd HH:mm"))

# The link: never shown.
$link = $env:OFFCUT_HELPER_CHECK_LINK
if (-not $link -and (Test-Path $linkFile)) {
    $link = (Get-Content -Path $linkFile -TotalCount 1)
}
if ($link) { $link = $link.Trim() }
$startedHere = $null
$usedPorts = $ports
$found = $null

if (-not $link) {
    Check "a link to check with is set" $false "put one video link on the first line of weekly\link.txt in the kit folder"
} else {
    if ($Helper -ne "") {
        # A built helper: its own port and lock, its tools named.
        $listener = New-Object System.Net.Sockets.TcpListener([System.Net.IPAddress]::Loopback, 0)
        $listener.Start()
        $free = $listener.LocalEndpoint.Port
        $listener.Stop()
        $usedPorts = @($free)
        if ($Tools -ne "") {
            $env:OFFCUT_HELPER_YTDLP = Join-Path $Tools "yt-dlp.exe"
            $env:OFFCUT_HELPER_DENO = Join-Path $Tools "deno.exe"
            $env:OFFCUT_HELPER_FFMPEG = Join-Path $Tools "ffmpeg.exe"
        }
        $helperArgs = @("--no-tray", "--port", "$free", "--instance", "OffcutHelperWeekly")
        if ($Fake) { $helperArgs += "--fake" }
        $startedHere = Start-Process -FilePath $Helper -ArgumentList $helperArgs -PassThru -WindowStyle Hidden
        $facts["build"] = "built"
        if ($Fake) { $facts["build"] = "fake" }
    } else {
        $facts["build"] = "installed"
        $found = Find-Helper $ports 1
        if (-not $found -and (Test-Path $installed)) {
            $startedHere = Start-Process -FilePath $installed -PassThru
        }
    }
    if (-not $found) { $found = Find-Helper $usedPorts 60 }
    $tools = ""
    if ($found) {
        $tools = "helper " + $found.Hello.version + ", yt-dlp " + $found.Hello.tools.ytdlp + ", Deno " + $found.Hello.tools.deno + ", ffmpeg " + $found.Hello.tools.ffmpeg
        $facts["helper"] = $found.Hello.version
        $facts["ytdlp"] = $found.Hello.tools.ytdlp
        $facts["deno"] = $found.Hello.tools.deno
        $facts["ffmpeg"] = $found.Hello.tools.ffmpeg
    }
    $why = $tools
    if (-not $found -and $Helper -eq "" -and -not (Test-Path $installed)) { $why = "Offcut Helper is not installed" }
    Check "the helper answers and its three tools run" ([bool]$found) $why
}

if ($found) {
    $port = $found.Port
    $t = Get-Date
    $probeText = Call $port "POST" "/v1/probe" (@{ url = $link } | ConvertTo-Json -Compress)
    $probe = $null
    if ($probeText -like '*"probe_id"*') { $probe = $probeText | ConvertFrom-Json }
    $code = Code-Of $probeText
    Keep-Code $code
    $secs = [math]::Round(((Get-Date) - $t).TotalSeconds, 1)
    $facts["probe_s"] = $secs
    Check "the video's details arrive" ([bool]$probe) ("$secs s " + $code)

    if ($probe) {
        $jobBody = (@{ probe_id = $probe.probe_id; height = 720; accept = @("avc1"); max_duration_ms = 14400000; part = @{ start_ms = 60000; end_ms = 80000 } } | ConvertTo-Json -Compress)
        $t = Get-Date
        $jobText = Call $port "POST" "/v1/jobs" $jobBody
        $job = $null
        if ($jobText -like '*"job_id"*') { $job = $jobText | ConvertFrom-Json }
        $state = "not started"
        $code = Code-Of $jobText
        $now = $null
        if ($job) {
            $until = (Get-Date).AddSeconds(300)
            while ((Get-Date) -lt $until) {
                $now = (Call $port "GET" ("/v1/jobs/" + $job.job_id)) | ConvertFrom-Json
                $state = $now.state
                if ($state -eq "ready" -or $state -eq "failed" -or $state -eq "cancelled") {
                    if ($now.error) { $code = [string]$now.error.code }
                    break
                }
                Start-Sleep -Seconds 1
            }
        }
        Keep-Code $code
        $secs = [math]::Round(((Get-Date) - $t).TotalSeconds, 1)
        $facts["job_s"] = $secs
        Check "20 seconds of it are downloaded and joined" ($state -eq "ready") ("$secs s " + $state + " " + $code)

        if ($state -eq "ready") {
            $out = Join-Path $env:TEMP ("offcut-helper-weekly-" + $PID + ".mp4")
            $status = Call $port "GET" ("/v1/jobs/" + $job.job_id + "/files/0") "" $out
            $size = 0
            $hash = ""
            if (Test-Path $out) {
                $size = (Get-Item $out).Length
                $hash = (Get-FileHash -Path $out -Algorithm SHA256).Hash.ToLower()
            }
            $facts["bytes"] = $size
            Check "the file arrives whole, with the checksum the helper gave" (($status -eq "200") -and ($hash -eq $now.files[0].sha256)) "$size bytes"
            if ((Test-Path $out) -and (Test-Path $routeProbe)) {
                $said = (& $routeProbe $out 2>$null) -join " "
                Check "Offcut's own file check accepts it" ($said -like "*ACCEPTED*")
            } elseif (Test-Path $out) {
                Write-Host "      Offcut's file check was skipped (route-probe is not in the kit)"
            }
            if (Test-Path $out) { Remove-Item $out }
            [void](Call $port "POST" ("/v1/jobs/" + $job.job_id + "/received"))
            $after = Call $port "GET" ("/v1/jobs/" + $job.job_id)
            Check "the helper's own copy is gone after the page confirms" ((Code-Of $after) -eq "not_found")
        } elseif ($job) {
            [void](Call $port "DELETE" ("/v1/jobs/" + $job.job_id))
        }
    }
}

# A helper this check started is asked to leave; one that was already running stays.
if ($startedHere) {
    if ($Helper -ne "") {
        $q = Start-Process -FilePath $Helper -ArgumentList @("--quit", "--instance", "OffcutHelperWeekly") -PassThru -WindowStyle Hidden
    } else {
        $q = Start-Process -FilePath $installed -ArgumentList "--quit-if-idle" -PassThru
    }
    $null = $q.Handle
    $q.WaitForExit(20000) | Out-Null
}

$result = "PASS"
if ($failed -ne 0) { $result = "FAIL" }
Write-Host ""
Write-Host ("RESULT: " + $result)
$line = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ") + " " + $result + " code=" + $firstCode
foreach ($key in @("build", "helper", "ytdlp", "deno", "ffmpeg", "probe_s", "job_s", "bytes")) {
    if ($facts.ContainsKey($key)) { $line += " " + $key + "=" + $facts[$key] }
}
try {
    if (-not (Test-Path $weekly)) { [void](New-Item -ItemType Directory -Path $weekly) }
    Add-Content -Path $logFile -Value $line -Encoding ASCII
    Write-Host ("Added to " + $logFile)
} catch {
    Write-Host "The log line could not be written."
}
if (-not $NoPause) {
    Write-Host ""
    Read-Host "Press Enter to close this window"
}
if ($failed -ne 0) { exit 1 }
