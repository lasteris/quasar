param([switch]$Release, [switch]$Check)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot -Parent)
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (Test-Path -LiteralPath $vswhere) {
    $installation = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if ($installation) {
        $cmakeDirectory = Join-Path $installation 'Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin'
        if (Test-Path -LiteralPath $cmakeDirectory) { $env:PATH = $cmakeDirectory + ';' + $env:PATH }
    }
}
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '4' }
if ($Check) {
    & cargo fmt --check
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    & cargo test --locked
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    & cargo clippy --locked --all-targets -- -D warnings
    exit $LASTEXITCODE
}
$buildArgs = @('build','--locked')
if ($Release) { $buildArgs += '--release' }
& cargo @buildArgs
exit $LASTEXITCODE
