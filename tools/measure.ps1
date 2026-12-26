# Measures one start of the app: time to window, then private memory and CPU of the app plus its player.
param(
    [Parameter(Mandatory)][string]$Exe,
    [int]$Settle = 15,
    [int]$Seconds = 20
)

function Get-Family([int]$Root) {
    $all = Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId
    $ids = @($Root)
    for ($i = 0; $i -lt $ids.Count; $i++) {
        $ids += @($all | Where-Object { $_.ParentProcessId -eq $ids[$i] } | ForEach-Object { [int]$_.ProcessId })
    }
    Get-Process -Id $ids -ErrorAction SilentlyContinue
}

$clock = [Diagnostics.Stopwatch]::StartNew()
$app = Start-Process $Exe -PassThru
while (-not $app.HasExited -and $app.MainWindowHandle -eq 0) { Start-Sleep -Milliseconds 10; $app.Refresh() }
$window = $clock.ElapsedMilliseconds
Start-Sleep $Settle

$before = Get-Family $app.Id
$cpu = ($before | Measure-Object -Property CPU -Sum).Sum
$clock.Restart()
Start-Sleep $Seconds
$family = Get-Family $app.Id
$used = ($family | Measure-Object -Property CPU -Sum).Sum - $cpu
$elapsed = $clock.Elapsed.TotalSeconds

[pscustomobject]@{
    WindowMs = $window
    AppMB    = [math]::Round((Get-Process -Id $app.Id).PrivateMemorySize64 / 1MB, 1)
    TotalMB  = [math]::Round(($family | Measure-Object -Property PrivateMemorySize64 -Sum).Sum / 1MB, 1)
    CpuPercentOfOneCore = [math]::Round(100 * $used / $elapsed, 2)
    Processes = $family.Count
    ExeMB    = [math]::Round((Get-Item $Exe).Length / 1MB, 1)
}
$family | Stop-Process -Force -ErrorAction SilentlyContinue
