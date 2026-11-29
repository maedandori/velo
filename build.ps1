$msvcCandidates = @(
    "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Tools\MSVC\14.44.35207",
    "C:\Program Files\Microsoft Visual Studio\18\Community\VC\Tools\MSVC\14.51.36231"
)
$sdk = "C:\Program Files (x86)\Windows Kits\10"
$sdkver = "10.0.26100.0"

$msvc = $msvcCandidates | Where-Object { Test-Path $_ } | Select-Object -First 1
if ($msvc -and (Test-Path "$sdk\Lib\$sdkver")) {
    $env:LIB = "$msvc\lib\x64;$sdk\Lib\$sdkver\um\x64;$sdk\Lib\$sdkver\ucrt\x64"
    $env:INCLUDE = "$msvc\include;$sdk\Include\$sdkver\ucrt;$sdk\Include\$sdkver\um;$sdk\Include\$sdkver\shared"
    $env:PATH = "$msvc\bin\HostX64\x64;$env:PATH"
}

Write-Host "Running cargo test..."
cargo test
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "Building velo (release)..."
cargo build --release
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
Write-Host "Done: target\release\velo.exe"
