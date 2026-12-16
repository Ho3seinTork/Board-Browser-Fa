# CI only: puts the built exe, the self-test reports and screenshots on a
# branch of their own (one commit, replaced every run).
param([string]$Branch, [string]$Exe, [string]$Results, [string]$Token)
$ErrorActionPreference = "Continue"
$dir = Join-Path ([IO.Path]::GetTempPath()) ("publish-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force $dir | Out-Null
if (Test-Path $Exe) { Copy-Item $Exe $dir }
if (Test-Path $Results) { Copy-Item -Recurse $Results (Join-Path $dir "results") }
Set-Content -Path (Join-Path $dir "SOURCE.txt") -Value "commit $env:GITHUB_SHA`nrun $env:GITHUB_SERVER_URL/$env:GITHUB_REPOSITORY/actions/runs/$env:GITHUB_RUN_ID"
Push-Location $dir
git init -q
git checkout -q -b $Branch
git add -A
git -c user.name="ci" -c user.email="ci@users.noreply.github.com" commit -q -m "CI results for $env:GITHUB_SHA"
git push -q -f "https://x-access-token:$Token@github.com/$env:GITHUB_REPOSITORY.git" "${Branch}:${Branch}"
Pop-Location
