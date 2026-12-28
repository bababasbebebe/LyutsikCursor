# Dot-source from PowerShell for a session using the project-local toolchain.
$root = Split-Path -Parent $PSScriptRoot
$bin = Join-Path $root 'target\rust\bin'
if (Test-Path -LiteralPath "$bin\rustc.exe") {
    $env:PATH = "$bin;$env:PATH"
    $env:CARGO_HOME = Join-Path $root 'target\cargo'
}
