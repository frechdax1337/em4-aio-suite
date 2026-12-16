<#
.SYNOPSIS
  Builds the release programs and the installer (setup) that carries them.

.DESCRIPTION
  The setup embeds em4-suite.exe and em4-suite-cli.exe, so they must exist before the
  setup is compiled; this script builds them first, then the setup, and copies the result
  to dist\em4-aio-suite-v<version>-setup.exe (the name the update check looks for).
#>
# Not 'Stop': Windows PowerShell 5.1 turns cargo's progress output on stderr into errors.
# Failures are caught through the exit codes below.
Set-Location (Split-Path $PSScriptRoot -Parent)

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"').Matches[0].Groups[1].Value

cargo build --release -p em4-suite
if ($LASTEXITCODE -ne 0) { throw 'building the suite failed' }
cargo build --release -p em4-setup
if ($LASTEXITCODE -ne 0) { throw 'building the setup failed' }

New-Item -ItemType Directory -Force dist | Out-Null
$target = "dist\em4-aio-suite-v$version-setup.exe"
Copy-Item target\release\em4-setup.exe $target -Force
$hash = (Get-FileHash $target -Algorithm SHA256).Hash.ToLower()
Write-Host "$target"
Write-Host "sha256 $hash"
