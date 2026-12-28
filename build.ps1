param([switch]$Offline, [switch]$Test)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    . "$PSScriptRoot\tools\env.ps1"
    $flags = @('--locked')
    if ($Offline) { $flags += '--offline' }
    if ($Test) {
        cargo test @flags --all-targets
        if ($LASTEXITCODE) {throw 'Tests failed'}
    }
    cargo build @flags --release --bin lyutsik
    if ($LASTEXITCODE) {throw 'Build failed'}
    python -B -X utf8 tools/package.py
    if ($LASTEXITCODE) {throw 'Packaging failed'}
} finally {Pop-Location}
