# Builds what gets released: target\commandeasel.exe, and target\commandeasel.cab with the
# same file packed for downloading.
#
# A plain `cargo build --release` works as well and gives the same program at about twice the
# size. This one also compiles the standard library, for size and without messages for
# panics, and leaves out the start-up code of the C runtime (feature `small`).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$triple = 'x86_64-pc-windows-msvc'
$out = Join-Path $root 'target'

rustup component add rust-src
if ($LASTEXITCODE) { throw 'The source of the standard library is needed (rustup component add rust-src).' }

$before = $env:RUSTC_BOOTSTRAP, $env:RUSTFLAGS
try {
    # Lets the stable compiler take the options that start with -Z.
    $env:RUSTC_BOOTSTRAP = '1'
    # These replace the flags in .cargo/config.toml.
    $env:RUSTFLAGS = '-Ctarget-feature=+crt-static -Zlocation-detail=none -Zfmt-debug=none -Zunstable-options -Cpanic=immediate-abort'
    cargo build --release --locked --manifest-path (Join-Path $root 'Cargo.toml') --target-dir $out --target $triple `
        --features small '-Zbuild-std=std,panic_abort' '-Zbuild-std-features=optimize_for_size'
    if ($LASTEXITCODE) { throw 'The build failed.' }
} finally {
    $env:RUSTC_BOOTSTRAP, $env:RUSTFLAGS = $before
}

$exe = Join-Path $out 'commandeasel.exe'
Copy-Item (Join-Path $out "$triple\release\commandeasel.exe") $exe -Force
& "$env:SystemRoot\System32\makecab.exe" /V1 /D CompressionType=LZX /D CompressionMemory=21 $exe (Join-Path $out 'commandeasel.cab') | Out-Null
if ($LASTEXITCODE) { throw 'Packing failed.' }
Get-Item $exe, (Join-Path $out 'commandeasel.cab') | ForEach-Object { Write-Host "$($_.FullName)  $($_.Length) bytes" }
