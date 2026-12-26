# Windows: a portable folder as .tar.gz (also what an update downloads), a .zip, and the checksums.
#   powershell -ExecutionPolicy Bypass -File package.ps1 [-Out folder] [-Features ui-system,field]
# Needs: Rust (https://rustup.rs, MSVC tools) and Perl + NASM for the OpenSSL that c4-core uses, or
# OPENSSL_DIR with a static build (then OPENSSL_STATIC=1). Nothing is uploaded or installed.
# NOT TRIED YET: there was no Windows computer when this was written.
param([string]$Out = "", [string]$Features = "")
$ErrorActionPreference = "Stop"
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$package = Split-Path -Parent $here; $app = Split-Path -Parent $package; $native = Split-Path -Parent $app
$target = if ($env:CARGO_TARGET_DIR) { "$env:CARGO_TARGET_DIR\package" } else { "$native\target-field\package" }
if (-not $Out) { $Out = "$target\dist" }
$text = Get-Content "$app\Cargo.toml" -Raw
if ($text -notmatch '(?s)\[workspace\.package\].*?version = "(\d+\.\d+\.\d+)"') { throw "the version in app\Cargo.toml has to be three numbers" }
$version = $Matches[1]
function Run { & $args[0] $args[1..($args.Length - 1)]; if ($LASTEXITCODE -ne 0) { throw "$($args -join ' ') failed" } }
# The C runtime goes into the program, so no "Visual C++ Redistributable" is needed.
$env:RUSTFLAGS = "-C target-feature=+crt-static --remap-path-prefix=$app=app --remap-path-prefix=$native=native --remap-path-prefix=$env:USERPROFILE=home"
$env:CARGO_PROFILE_RELEASE_STRIP = "debuginfo"
$f = @(); if ($Features) { $f = @("--no-default-features", "--features", $Features) }
$env:CARGO_TARGET_DIR = $target;            Run cargo build --release --locked --manifest-path "$app\Cargo.toml" -p composer --bin composer @f
$env:CARGO_TARGET_DIR = "$target\launcher"; Run cargo build --release --manifest-path "$package\launcher\Cargo.toml"
$name = "composer-$version"; $stage = "$target\stage"; $dir = "$stage\$name"
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
New-Item -ItemType Directory -Force "$dir\app", $Out | Out-Null
Copy-Item "$target\release\composer.exe" "$dir\app\composer-app.exe"
Copy-Item "$target\launcher\release\composer-launcher.exe" "$dir\composer.exe"
[IO.File]::WriteAllText("$dir\app\VERSION", "$version`n")
$tar = "$name-windows-x86_64.tar.gz"; $zip = "$name-windows-x86_64.zip"
Run tar -C $stage -czf "$Out\$tar" $name
if (Test-Path "$Out\$zip") { Remove-Item "$Out\$zip" }
Compress-Archive -Path $dir -DestinationPath "$Out\$zip"
$sums = foreach ($n in $tar, $zip) { "$((Get-FileHash "$Out\$n" -Algorithm SHA256).Hash.ToLower())  $n" }
[IO.File]::WriteAllText("$Out\SHA256SUMS", ($sums -join "`n") + "`n")
Get-ChildItem $Out
