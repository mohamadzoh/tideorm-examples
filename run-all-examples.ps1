# Run every example in examples/, stopping at the first failure.
# Pass cargo options through, e.g. `.\run-all-examples.ps1 --release`.
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Cargo and `.env` loading resolve against the current directory.
Push-Location $PSScriptRoot
try {
    $names = @(
        Get-ChildItem examples -Filter *.rs -File | ForEach-Object { $_.BaseName }
        Get-ChildItem examples -Directory | Where-Object { Test-Path (Join-Path $_.FullName 'main.rs') } | ForEach-Object { $_.Name }
    ) | Sort-Object

    & cargo build --examples @args
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    foreach ($name in $names) {
        Write-Host "=> cargo run --example $name"
        & cargo run -q --example $name @args
        if ($LASTEXITCODE -ne 0) {
            Write-Error "Example failed: $name"
            exit $LASTEXITCODE
        }
    }
}
finally {
    Pop-Location
}

Write-Host 'All examples completed successfully.'
