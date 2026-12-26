# Shows where programs crashed on Windows, which says no more than a number by itself.
# With -Keep, before they run: has Windows keep what a crash leaves behind.
param([switch]$Keep)

$dumps = "$PSScriptRoot\..\out\dumps"
if ($Keep) {
  $key = "HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps"
  New-Item -Force $key | Out-Null
  New-Item -Force -ItemType Directory $dumps | Out-Null
  Set-ItemProperty $key DumpFolder (Resolve-Path $dumps).Path
  exit 0
}
$env:_NT_SYMBOL_PATH = "srv*C:\symbols*https://msdl.microsoft.com/download/symbols"
$cdb = "C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe"
foreach ($d in Get-ChildItem $dumps -Filter *.dmp -ErrorAction SilentlyContinue | Select-Object -First 3) {
  "######## $($d.Name)"
  # The thread that crashed, then all of them.
  & $cdb -z $d.FullName -c ".ecxr; kn 80; ~*kn 60; q"
}
exit 0
