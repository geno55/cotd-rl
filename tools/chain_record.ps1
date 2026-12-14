# Record a whole movie in Mesen as chained chunks (oracle/record.lua SAVE/LOAD) and parity-check each
# chunk against the Rust sim as it lands. Each Mesen run stays under the harness's ~290 s cap.
#   powershell -File tools\chain_record.ps1 -Movie out\explore3\movie.bin -Out out\chain_explore3
# Writes OUT\cNN\{rec.bin,end.mss,end.mss.meta,prg.cdl} and OUT\summary.txt; rec.bin is deleted after
# a chunk matches unless -Keep. Stops at the first mismatch or fault.
param(
    [Parameter(Mandatory = $true)][string]$Movie,
    [Parameter(Mandatory = $true)][string]$Out,
    [int]$Nmis = 50000,
    [int]$From = 0,
    [switch]$Keep
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
$harness = if ($env:MESEN_HARNESS) { $env:MESEN_HARNESS } else { 'mesen_run.py' }
$mesen = if ($env:MESEN_EXE) { $env:MESEN_EXE } else { 'Mesen.exe' }
New-Item -ItemType Directory -Force $Out | Out-Null
$movieAbs = (Resolve-Path $Movie).Path
$mv = $movieAbs -replace '\\', '/'
$frames = (Get-Item $movieAbs).Length
$summary = Join-Path $Out 'summary.txt'
$i = $From
while ($true) {
    $dir = Join-Path $Out ('c{0:D2}' -f $i)
    $args = @('-I', $harness, '--rom', '.game_data\rom\cotd.nes', '--mesen', $mesen, '--set', 'CONSOLE=nes',
        '--timeout', '288', '--set', 'BOT=movie', '--set', "MOVIE=$mv", '--set', "NMIS=$Nmis", '--set', 'SAVE=1',
        '--set', 'EXEC_HOOK=0xC8A5')
    if ($i -gt 0) {
        $prev = Join-Path $Out ('c{0:D2}' -f ($i - 1))
        $ld = ((Resolve-Path (Join-Path $prev 'end.mss')).Path) -replace '\\', '/'
        $args += @('--set', "LOAD=$ld")
    }
    $args += 'oracle\record.lua'
    $t0 = Get-Date
    & python @args | Out-Null
    if (Test-Path $dir) { Remove-Item -Recurse -Force $dir }
    Move-Item out\record $dir
    $log = Get-Content (Join-Path $dir 'run.log') -ErrorAction SilentlyContinue
    $par = & .\target\release\parity.exe --rec (Join-Path $dir 'rec.bin') --mask parity_mask.txt --movie $movieAbs 2>&1 | ForEach-Object { "$_" }
    $ok = ($par | Select-String -Pattern '^OK:').Count -gt 0
    $saved = ($log | Select-String -Pattern 'saved at frameCount \d+ \(movie index (\d+)\)')
    $idx = if ($saved) { [int]$saved.Matches[0].Groups[1].Value } else { -1 }
    $line = '{0} chunk {1}: {2} (movie index {3}/{4}, {5:N0}s)' -f (Get-Date -Format s), $i, ($par | Select-Object -Last 1), $idx, $frames, ((Get-Date) - $t0).TotalSeconds
    Add-Content $summary $line
    Write-Output $line
    if (-not $ok) {
        Add-Content $summary ($par -join "`n")
        Write-Output ($par | Select-Object -First 30)
        break
    }
    if (-not $Keep) { Remove-Item (Join-Path $dir 'rec.bin') }
    if ($idx -lt 0 -or $idx + 2 -ge $frames) { break }
    $i++
}
