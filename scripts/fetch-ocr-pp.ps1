$ErrorActionPreference = "Stop"
Push-Location (Join-Path $PSScriptRoot "..")
try {
    python -I -B -X utf8 scripts/pp_pack.py fetch
    if ($LASTEXITCODE) { throw "PP model verification failed" }
    cargo fetch --locked
    if ($LASTEXITCODE) { throw "Locked dependency fetch failed" }
} finally {
    Pop-Location
}
