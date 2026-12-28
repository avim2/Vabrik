# Builds the Vabrik phone APK: the app for arm64 Android phones (Rust, NDK linker), packed and signed by
# pack\ (no JDK, no Android build-tools). Output: out\vabrik-phone.apk. The debug signing key is made once in keys\.
# Usage: powershell -ExecutionPolicy Bypass -File D:\Vabrik\desk\android\build-apk.ps1
# -Lab: a screen for trying what the phone does for the app (src\lab.rs) in place of the app: out\lab.apk
param([string]$Keys, [switch]$Lab)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
# another folder's signing key: an update must have the key the phone already knows
if (-not $Keys) { $Keys = Join-Path $here 'keys' }
$env:RUSTUP_HOME = 'D:\Vabrik\runtime\rust\rustup'
$env:CARGO_HOME = 'D:\Vabrik\runtime\rust\cargo'
$env:PATH = "D:\Vabrik\runtime\rust\cargo\bin;$env:PATH"
$sdk = 'D:\Android\Sdk'
$ndk = Get-ChildItem "$sdk\ndk" -Directory | Sort-Object Name -Descending | Select-Object -First 1
if (-not $ndk) { throw "no NDK under $sdk\ndk" }
$bin = Join-Path $ndk.FullName 'toolchains\llvm\prebuilt\windows-x86_64\bin'
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = Join-Path $bin 'aarch64-linux-android26-clang.cmd'
$env:CC_aarch64_linux_android = Join-Path $bin 'aarch64-linux-android26-clang.cmd'
$env:AR_aarch64_linux_android = Join-Path $bin 'llvm-ar.exe'

Push-Location $here
try {
    # no folder names of this PC in the app: the main folder is called "od" in it, as in the setup file (installer\make.py)
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=D:\Vabrik=od"
    $more = if ($Lab) { @('--features', 'lab') } else { @() }
    cargo build --release --offline -j 8 --lib --target aarch64-linux-android @more
    Remove-Item Env:CARGO_ENCODED_RUSTFLAGS
    if ($LASTEXITCODE -ne 0) { throw 'app build failed' }
    cargo build --release --offline -j 8 --manifest-path pack\Cargo.toml
    if ($LASTEXITCODE -ne 0) { throw 'packer build failed' }
    $so = Join-Path $here 'target\aarch64-linux-android\release\libvabrik_phone.so'
    $out = Join-Path $here $(if ($Lab) { 'out\lab.apk' } else { 'out\vabrik-phone.apk' })
    & (Join-Path $here 'pack\target\release\od-apk-pack.exe') --so $so --out $out --keys $Keys --platform "$sdk\platforms\android-34" --src (Join-Path $here 'src')
    if ($LASTEXITCODE -ne 0) { throw 'packing failed' }
    # beside it what the PC app tells a phone about it (src\phone.rs, phone_app)
    if (-not $Lab) {
        $v = [regex]::Match([IO.File]::ReadAllText((Join-Path $here 'Cargo.toml')), '(?m)^version = "([^"]+)"').Groups[1].Value
        [IO.File]::WriteAllText(($out -replace '\.apk$', '.json'), "{`"version`": `"$v`", `"bytes`": $((Get-Item -LiteralPath $out).Length)}`n")
    }
} finally {
    Pop-Location
}
