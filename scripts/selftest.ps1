# Runs BoardBrowser's built-in self-test. Each phase is a separate start of
# the exe on the same data folder, so phase 2 checks what phase 1 saved.
param(
  [string]$Exe = "target\release\BoardBrowser.exe",
  [string]$Out = "selftest-out",
  [string]$Phases = "1,2",
  [int]$TimeoutMinutes = 20
)
$ErrorActionPreference = "Stop"
$Exe = (Resolve-Path $Exe).Path
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$data = Join-Path ([IO.Path]::GetTempPath()) ("bb-selftest-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force $data | Out-Null
$env:BB_DATA_DIR = $data
$env:BB_SLEEP_UNIT_SECS = "1"
"data folder: $data"
$fail = 0
foreach ($p in $Phases.Split(",")) {
  "=== phase $p ==="
  $proc = Start-Process -FilePath $Exe -ArgumentList @("--selftest", "`"$Out`"", "--phase", $p) -PassThru
  $null = $proc.Handle
  if (-not $proc.WaitForExit($TimeoutMinutes * 60 * 1000)) {
    "phase $p timed out"
    $proc.Kill()
    $fail = 1
  }
  $report = Join-Path $Out "report-phase$p.md"
  if (Test-Path $report) { Get-Content $report -Encoding UTF8 } else { "no report for phase $p"; $fail = 1 }
  "phase $p exit code: $($proc.ExitCode)"
  if ($proc.ExitCode -ne 0) { $fail = 1 }
}
Copy-Item (Join-Path $data "workspace.json") $Out -ErrorAction SilentlyContinue
exit $fail
