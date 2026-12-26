# Temporary: runs test programs many times, counts the crashes and prints the stacks of all threads.
$dumps = "$pwd\dumps"; $stacks = "$pwd\stacks"
New-Item -ItemType Directory -Force $dumps, $stacks, out | Out-Null
$key = "HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps"
New-Item -Force $key | Out-Null
Set-ItemProperty $key DumpFolder $dumps
Set-ItemProperty $key DumpCount 30 -Type DWord
# Threads, stacks and what they point to, without all of the memory.
Set-ItemProperty $key DumpType 0 -Type DWord
Set-ItemProperty $key CustomDumpFlags 0x1040 -Type DWord

$programs = @{}
Get-Content build.log | Select-String 'tests.(\w+)\.rs \((.+\.exe)\)' | ForEach-Object {
  $programs[$_.Matches[0].Groups[1].Value] = (Resolve-Path $_.Matches[0].Groups[2].Value).Path
}
$programs | Format-Table -AutoSize | Out-String -Width 250

$cdb = "C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe"
"cdb is there: $(Test-Path $cdb)"
$env:_NT_SYMBOL_PATH = "srv*C:\symbols*https://msdl.microsoft.com/download/symbols"
$env:_NO_DEBUG_HEAP = "1"
$env:RUST_BACKTRACE = "1"

# Runs a program for some seconds, three copies at a time.
function Repeat($name, $what, $seconds, $arguments) {
  $end = (Get-Date).AddSeconds($seconds)
  $runs = 0; $codes = @{}
  while ((Get-Date) -lt $end) {
    $all = 1..3 | ForEach-Object {
      $log = "$pwd\stacks\run-$_"
      $p = Start-Process $programs[$name] -ArgumentList $arguments -PassThru -NoNewWindow `
        -WorkingDirectory "$pwd\crates\liquid-rust" -RedirectStandardOutput "$log.out" -RedirectStandardError "$log.err"
      $null = $p.Handle
      $p
    }
    foreach ($p in $all) {
      if (-not $p.WaitForExit(120000)) { $p.Kill(); $p.WaitForExit() }
      $runs += 1
      $code = "0x{0:x8}" -f $p.ExitCode
      $codes[$code] += 1
    }
    foreach ($i in 0..2) {
      if ($all[$i].ExitCode -ne 0 -and $all[$i].ExitCode -ne 101) {
        "--- $name $what ended with 0x{0:x8}, and said last:" -f $all[$i].ExitCode
        Get-Content "$pwd\stacks\run-$($i + 1).out" -Tail 6
        Get-Content "$pwd\stacks\run-$($i + 1).err" -Tail 12
      }
    }
  }
  "=== $name $what`: $runs runs, exit codes: " + (($codes.GetEnumerator() | ForEach-Object { "$($_.Key) x $($_.Value)" }) -join ", ")
}

$many = "--test-threads=16"
Repeat newcomer "as usual" 180 "--test-threads=4"
Repeat newcomer "many threads" 120 $many
Repeat look "many threads" 90 $many
Repeat controls "many threads" 90 $many
# Which part of the graphics it depends on.
foreach ($backend in "dx12", "vulkan", "gl") {
  $env:WGPU_BACKEND = $backend
  Repeat newcomer "with $backend only" 75 $many
}
Remove-Item Env:WGPU_BACKEND

if (Test-Path $cdb) {
  $show = ".lines -e; .ecxr; r; kn 80; .echo ======== all threads; ~*kn 60; .echo ======== modules; lmf; q"
  $found = @(Get-ChildItem $dumps -Filter *.dmp)
  "$($found.Count) dumps"
  foreach ($d in ($found | Select-Object -First 5)) {
    "################ $($d.Name)"
    & $cdb -z $d.FullName -lines -c $show 2>&1 | Tee-Object "$stacks\$($d.BaseName).txt"
  }
  # Dumps can be switched off for a program by the one that starts it. Then it has to crash
  # while the debugger watches.
  $end = (Get-Date).AddSeconds($(if ($found.Count) { 0 } else { 420 }))
  $caught = 0; $runs = 0
  while ((Get-Date) -lt $end -and $caught -lt 3) {
    $runs += 1
    Push-Location crates\liquid-rust
    $out = & $cdb -g -G -lines -c ".lines -e; r; kn 80; .echo ======== all threads; ~*kn 60; q" $programs["newcomer"] $many 2>&1
    Pop-Location
    if ($out -match "Access violation") {
      $caught += 1
      $out | Tee-Object "$stacks\live-$caught.txt"
    }
  }
  "caught $caught in $runs runs with the debugger"
}
exit 0
