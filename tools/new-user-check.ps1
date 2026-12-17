# Offcut Helper on a new Windows user (plan H13, D-15).
#
# Run it signed in as the new user, by double-clicking new-user-check.cmd in
# the same folder. That folder also holds the setup file. The script installs
# Offcut Helper for this user, asks it which tools it found, optionally
# downloads 20 seconds of one video, starts it through its link, uninstalls
# it, and checks that nothing is left. The result is written to result.txt
# beside the script. No link, video name or user name is written there.
#
# Windows PowerShell 5.1; plain ASCII on purpose.
param(
    [string]$Link = "ASK",
    [switch]$NoPause
)

$ErrorActionPreference = "Continue"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$setup = Get-ChildItem -Path $here -Filter "OffcutHelperSetup-*.exe" | Where-Object { $_.Name -notlike "*FAKE*" } | Select-Object -First 1
$resultFile = Join-Path $here "result.txt"
$origin = "https://offcut-one.vercel.app"
$ports = 38917, 41873, 46391
$app = Join-Path $env:LOCALAPPDATA "Programs\Offcut Helper"
$data = Join-Path $env:LOCALAPPDATA "OffcutHelper"
$exe = Join-Path $app "offcut-helper.exe"
$linkKey = "HKCU:\Software\Classes\offcut-helper"
$uninstallKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\{1DAFEA6C-F422-4C80-890A-2B7C9175397E}_is1"
$silent = "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"
$lines = New-Object System.Collections.ArrayList
$failed = 0

function Note([string]$text) {
    [void]$lines.Add($text)
    Write-Host $text
}

function Check([string]$name, [bool]$ok, [string]$note = "") {
    if (-not $ok) { $script:failed++ }
    $mark = "FAIL  "
    if ($ok) { $mark = "ok    " }
    $tail = ""
    if ($note -ne "") { $tail = "  [" + $note + "]" }
    Note ($mark + $name + $tail)
}

# One call as Offcut's page would make it. Returns the answer's text, "" on failure.
function Call([int]$port, [string]$method, [string]$path, [string]$body = "", [string]$outFile = "") {
    $curlArgs = @("-s", "--max-time", "180", "-X", $method, "-H", "Origin: $origin", "-H", "X-Offcut-Helper: 1")
    if ($body -ne "") {
        $tmp = [System.IO.Path]::GetTempFileName()
        [System.IO.File]::WriteAllText($tmp, $body)
        $curlArgs += @("-H", "Content-Type: application/json", "--data-binary", "@$tmp")
    }
    if ($outFile -ne "") { $curlArgs += @("-o", $outFile, "-w", "%{http_code}") }
    $curlArgs += "http://127.0.0.1:$port$path"
    $answer = & curl.exe @curlArgs 2>$null
    if ($body -ne "") { Remove-Item $tmp -ErrorAction SilentlyContinue }
    return [string]($answer -join "")
}

# Waits for the helper; returns its port and hello, or $null.
function Find-Helper([int]$seconds, [bool]$wantTools) {
    $until = (Get-Date).AddSeconds($seconds)
    while ($true) {
        foreach ($port in $ports) {
            $text = Call $port "GET" "/v1/hello"
            if ($text -like '*"app":"offcut-helper"*') {
                $hello = $text | ConvertFrom-Json
                if ((-not $wantTools) -or ($hello.tools.ytdlp -and $hello.tools.deno -and $hello.tools.ffmpeg)) {
                    return @{ Port = $port; Hello = $hello }
                }
            }
        }
        if ((Get-Date) -gt $until) { return $null }
        Start-Sleep -Milliseconds 500
    }
}

function Test-HelperRuns { return [bool](Get-Process -Name "offcut-helper" -ErrorAction SilentlyContinue) }

Note ("Offcut Helper, new-user check, " + (Get-Date -Format "yyyy-MM-dd HH:mm"))
Note ("Windows " + [System.Environment]::OSVersion.Version.ToString())
$odd = ($env:LOCALAPPDATA -match '[^\x00-\x7F]')
Note ("this user's folder has non-English letters: " + $odd)
$admin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Note ("running with admin rights: " + $admin)

if (-not $setup) {
    Check "the setup file is beside this script" $false
} elseif ((Test-Path $app) -or (Test-HelperRuns)) {
    Check "Offcut Helper is not yet installed or running for this user" $false "uninstall it first; nothing was changed"
} else {
    $started = Get-Date
    # Not "-Wait": that would also wait for the helper, which setup starts.
    $p = Start-Process -FilePath $setup.FullName -ArgumentList $silent -PassThru
    $null = $p.Handle
    $p.WaitForExit()
    $took = [math]::Round(((Get-Date) - $started).TotalSeconds, 1)
    Check "setup ends with 0, with no admin prompt" ($p.ExitCode -eq 0) "$took s"
    Check "the program and its three tools are in this user's own folder" ((Test-Path $exe) -and (Test-Path (Join-Path $app "tools\yt-dlp.exe")) -and (Test-Path (Join-Path $app "tools\deno.exe")) -and (Test-Path (Join-Path $app "tools\ffmpeg.exe")))
    $command = (Get-ItemProperty -Path "$linkKey\shell\open\command" -ErrorAction SilentlyContinue).'(default)'
    Check "the start link is registered for this user" ($command -eq ('"' + $exe + '" "%1"'))

    $found = Find-Helper 60 $true
    $tools = ""
    if ($found) { $tools = "yt-dlp " + $found.Hello.tools.ytdlp + ", Deno " + $found.Hello.tools.deno + ", ffmpeg " + $found.Hello.tools.ffmpeg }
    Check "setup started the helper and all three tools run" ([bool]$found) $tools

    if ($found -and $Link -eq "ASK") {
        Write-Host ""
        Write-Host "Optional: paste a YouTube link to also download 20 seconds of it, then press Enter."
        $Link = Read-Host "Or just press Enter to skip"
    }
    if ($found -and $Link -ne "" -and $Link -ne "ASK") {
        $port = $found.Port
        $probeBody = (@{ url = $Link } | ConvertTo-Json -Compress)
        $t = Get-Date
        $probeText = Call $port "POST" "/v1/probe" $probeBody
        $probe = $null
        if ($probeText -like '*"probe_id"*') { $probe = $probeText | ConvertFrom-Json }
        $code = ""
        if (-not $probe -and $probeText -like '*"code"*') { $code = ($probeText | ConvertFrom-Json).code }
        Check "a real video's details arrive" ([bool]$probe) (([math]::Round(((Get-Date) - $t).TotalSeconds, 1)).ToString() + " s " + $code)
        if ($probe) {
            $jobBody = (@{ probe_id = $probe.probe_id; height = 720; accept = @("avc1"); max_duration_ms = 14400000; part = @{ start_ms = 60000; end_ms = 80000 } } | ConvertTo-Json -Compress)
            $job = $null
            $jobText = Call $port "POST" "/v1/jobs" $jobBody
            if ($jobText -like '*"job_id"*') { $job = $jobText | ConvertFrom-Json }
            $state = "not started"
            $errorCode = ""
            if ($job) {
                $until = (Get-Date).AddSeconds(300)
                while ((Get-Date) -lt $until) {
                    $now = (Call $port "GET" ("/v1/jobs/" + $job.job_id)) | ConvertFrom-Json
                    $state = $now.state
                    if ($state -eq "ready" -or $state -eq "failed" -or $state -eq "cancelled") {
                        if ($now.error) { $errorCode = $now.error.code }
                        break
                    }
                    Start-Sleep -Seconds 1
                }
            } elseif ($jobText -like '*"code"*') { $errorCode = ($jobText | ConvertFrom-Json).code }
            Check "20 seconds of it are downloaded and joined" ($state -eq "ready") ($state + " " + $errorCode)
            if ($state -eq "ready") {
                $out = Join-Path $env:TEMP "offcut-helper-check.mp4"
                $status = Call $port "GET" ("/v1/jobs/" + $job.job_id + "/files/0") "" $out
                $size = 0
                $hash = ""
                if (Test-Path $out) {
                    $size = (Get-Item $out).Length
                    $hash = (Get-FileHash -Path $out -Algorithm SHA256).Hash.ToLower()
                    Remove-Item $out
                }
                Check "the file arrives whole, with the checksum the helper gave" (($status -eq "200") -and ($hash -eq $now.files[0].sha256)) "$size bytes"
                [void](Call $port "POST" ("/v1/jobs/" + $job.job_id + "/received"))
            }
        }
    } elseif ($found) {
        Note "      no link given: the real download was skipped"
    }

    if (Test-Path $exe) {
        $q = Start-Process -FilePath $exe -ArgumentList "--quit" -Wait -PassThru
        Start-Sleep -Seconds 1
        Check "the helper quits when asked" (($q.ExitCode -eq 0) -and (-not (Test-HelperRuns)))
        Start-Process "offcut-helper://start"
        $again = Find-Helper 20 $false
        Check "opening offcut-helper://start starts it" ([bool]$again)

        $u = Start-Process -FilePath (Join-Path $app "unins000.exe") -ArgumentList $silent -Wait -PassThru
        $until = (Get-Date).AddSeconds(20)
        while (((Test-Path $app) -or (Test-HelperRuns)) -and ((Get-Date) -lt $until)) { Start-Sleep -Milliseconds 500 }
        Check "the uninstall ends with 0 while the helper runs" ($u.ExitCode -eq 0)
        Check "nothing is left: program folder, data folder, start link, uninstall entry" ((-not (Test-Path $app)) -and (-not (Test-Path $data)) -and (-not (Test-Path $linkKey)) -and (-not (Test-Path $uninstallKey)) -and (-not (Test-HelperRuns)))
    }
}

if ($failed -eq 0) { Note "RESULT: all checks passed" } else { Note ("RESULT: " + $failed + " check(s) failed") }
try {
    [System.IO.File]::WriteAllLines($resultFile, [string[]]$lines)
    Write-Host ""
    Write-Host ("Saved to " + $resultFile)
} catch {
    Write-Host ""
    Write-Host "The result could not be saved beside the script. Please copy the lines above."
}
if (-not $NoPause) {
    Write-Host ""
    Read-Host "Press Enter to close this window"
}
if ($failed -ne 0) { exit 1 }
