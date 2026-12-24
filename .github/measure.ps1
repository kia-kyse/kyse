# Temporary: Kyse just started, with the logs of an AI agent to read.
param([string]$exe)
$projects = "$env:USERPROFILE\.claude\projects\demo"
New-Item -ItemType Directory -Force $projects, "$env:APPDATA\Kyse" | Out-Null
"welcomed = true" | Set-Content "$env:APPDATA\Kyse\config.toml"
$old = (Get-Date).AddDays(-20)
foreach ($i in 1..3000) {
    $f = "$projects\old$i.jsonl"
    [IO.File]::WriteAllText($f, "{}`n")
    [IO.File]::SetLastWriteTime($f, $old)
}
$pad = 'x' * 4000
$now = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ")
$w = [IO.StreamWriter]::new("$projects\today.jsonl")
foreach ($i in 1..12000) {
    $w.Write("{""cwd"":""C:\\code\\demo"",""timestamp"":""$now"",""text"":""$pad"",""message"":{""id"":""msg_$i"",""model"":""claude-sonnet"",""usage"":{""input_tokens"":10,""output_tokens"":20}}}`n")
}
$w.Close()
"today.jsonl: {0:N0} MB" -f ((Get-Item "$projects\today.jsonl").Length / 1MB)

$p = Start-Process $exe -PassThru
$clock = [Diagnostics.Stopwatch]::StartNew()
foreach ($s in 1..85) {
    Start-Sleep 1
    $p.Refresh()
    if ($p.HasExited) { "MEASURE`tKyse closed by itself"; break }
    if ($s -in 5, 20, 50, 60, 70, 85) {
        "MEASURE`t{0} s`tprivate {1:N2} MB`tpeak {2:N2} MB`tcpu {3:N2} s" -f [int]$clock.Elapsed.TotalSeconds, ($p.PrivateMemorySize64 / 1MB), ($p.PeakPagedMemorySize64 / 1MB), $p.TotalProcessorTime.TotalSeconds
    }
    if ($s -eq 25) {
        $c = Get-Counter "\Thread(kyse*)\Context Switches/sec" -SampleInterval 20 -ErrorAction SilentlyContinue
        $c.CounterSamples | Sort-Object CookedValue -Descending | ForEach-Object { "MEASURE`t{0}`t{1:N2} wakes/s" -f $_.InstanceName, $_.CookedValue }
        "MEASURE`ttotal`t{0:N2} wakes/s" -f ($c.CounterSamples | Measure-Object CookedValue -Sum).Sum
    }
}
Stop-Process $p -ErrorAction SilentlyContinue
Get-Content "$env:LOCALAPPDATA\Kyse\kyse.log" | Select-Object -Last 15
exit 0
