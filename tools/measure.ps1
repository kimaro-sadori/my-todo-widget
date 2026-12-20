# Measures the real size / memory / CPU of the release build.
# Close any running my-todo-widget first (a second copy would exit immediately), then:
#   powershell -ExecutionPolicy Bypass -File tools\measure.ps1
$exe = Join-Path $PSScriptRoot '..\target\release\my-todo-widget.exe'
if (-not (Test-Path $exe)) { Write-Host 'Build first: cargo build --release'; exit 1 }
'{0}  {1:N2} MB' -f 'EXE size:', ((Get-Item $exe).Length / 1MB)
$p = Start-Process $exe -PassThru
Start-Sleep -Seconds 8                      # let it start and go idle
$p.Refresh()
'{0}  {1:N1} MB (working set)  /  {2:N1} MB (private)' -f 'RAM idle:', ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB)
$c1 = $p.TotalProcessorTime; Start-Sleep -Seconds 10; $p.Refresh(); $c2 = $p.TotalProcessorTime
'{0}  {1:N2} %' -f 'CPU idle (10 s):', (($c2 - $c1).TotalSeconds / 10 / [Environment]::ProcessorCount * 100)
Stop-Process -Id $p.Id
