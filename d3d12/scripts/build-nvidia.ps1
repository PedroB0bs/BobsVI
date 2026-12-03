# Builds the layer the way scripts\play-nvidia.ps1 expects it (the diag profile with diagnostics: the F1 menu,
# the F3 panel and several NVIDIA settings are diagnostics switches).
#   scripts\build-nvidia.ps1            with DLSS when nvidia-sdk\DLSS is there (Get-NVIDIA-DLSS.cmd fetches it),
#                                       without it otherwise
#   scripts\build-nvidia.ps1 -NoDlss    without DLSS even then
#   scripts\build-nvidia.ps1 -DlssSdk <your checkout of github.com/NVIDIA/DLSS>
#   scripts\build-nvidia.ps1 -Profile play   the same code optimized across crates (Cargo.toml's `play`: thin LTO,
#                                       one code generation unit per crate), into target\play; it takes far longer to
#                                       build than diag. play-nvidia.ps1 -Build play starts it.
#   scripts\build-nvidia.ps1 -Profile pgo    BobsVI turbo, step 1: the play build instrumented to record which code the
#                                       title runs (-Cprofile-generate), into target\pgo. Play it once
#                                       (play-nvidia.ps1 -Build pgo, ten minutes or so): it writes target\pgo-data.
#   scripts\build-nvidia.ps1 -Profile turbo  step 2: merges that record (llvm-profdata, from rustup's llvm-tools) and
#                                       builds the play build from it (-Cprofile-use), into target\turbo.
#   Both are compiled for this PC's processor (-TargetCpu, native by default: the build may not start on another
#   processor) and leave out the diagnostics build's counting allocator (feature lean-alloc).
# A build with DLSS links NVIDIA's loader library: it is for your own use, not for passing on.
param(
    [string]$DlssSdk,
    [switch]$NoDlss,
    [ValidateSet('diag', 'play', 'pgo', 'turbo')][string]$Profile = 'diag',
    [string]$TargetCpu = 'native'
)
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
# rustup puts cargo in %USERPROFILE%\.cargo\bin; a window opened before it was installed does not have that on PATH.
$cargoBin = if ($env:CARGO_HOME) { Join-Path $env:CARGO_HOME 'bin' } else { Join-Path $env:USERPROFILE '.cargo\bin' }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue) -and (Test-Path (Join-Path $cargoBin 'cargo.exe'))) {
    $env:Path = "$cargoBin;$env:Path"
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    Write-Host 'No cargo: building the runtime needs Rust and Visual Studio''s C++ build tools.'
    Write-Host 'Setup.bat in the repository''s folder checks this PC and installs them.'
    exit 1
}
if (-not $DlssSdk) { $DlssSdk = Join-Path $root 'nvidia-sdk\DLSS' }
# mimalloc is the process allocator: with the system heap a quarter of the submitting thread's running time was
# in the heap (profile of 2026-11-27), and the same view took 95 ms a frame against 78 with it.
$features = 'diagnostics,mimalloc'
if (-not $NoDlss -and (Test-Path (Join-Path $DlssSdk 'lib\Windows_x86_64\x64\nvsdk_ngx_d.lib'))) {
    $env:LEONIDA_DLSS_SDK = (Resolve-Path $DlssSdk).Path
    $features = 'diagnostics,dlss,mimalloc'
    Write-Host "Building with DLSS (SDK: $env:LEONIDA_DLSS_SDK)"
} else {
    Write-Host 'Building without DLSS (Get-NVIDIA-DLSS.cmd fetches its files; without them the picture is stretched to the screen)'
}
# BobsVI turbo: the code generation flags go to the layer's crates only. With an explicit --target, RUSTFLAGS do not
# reach build scripts and procedural macros (which would be instrumented and write records of the build itself);
# the result lands in target\<triple>\<profile> and is copied to target\<profile>, where the start scripts look.
$pgoData = Join-Path $root 'target\pgo-data'
$triple = 'x86_64-pc-windows-msvc'
$cargoTarget = @()
$oldRustFlags = $env:RUSTFLAGS
if ($Profile -in 'pgo', 'turbo') {
    $features = "$features,lean-alloc"
    $flags = "-Ctarget-cpu=$TargetCpu"
    if ($Profile -eq 'pgo') {
        $features = "$features,pgo-dump"
        New-Item -ItemType Directory -Force $pgoData | Out-Null
        $flags = "$flags -Cprofile-generate=$pgoData"
    } else {
        $sysroot = (& rustc --print sysroot).Trim()
        $profdata = Join-Path $sysroot "lib\rustlib\$triple\bin\llvm-profdata.exe"
        if (-not (Test-Path $profdata)) {
            Write-Host 'No llvm-profdata: rustup component add llvm-tools (in the d3d12 folder), then this again.'
            exit 1
        }
        $raw = @(Get-ChildItem $pgoData -Filter *.profraw -ErrorAction SilentlyContinue)
        if (-not $raw) {
            Write-Host "No record in $pgoData yet: build -Profile pgo and play it once (play-nvidia.ps1 -Build pgo) first."
            exit 1
        }
        $merged = Join-Path $pgoData 'merged.profdata'
        & $profdata merge -o $merged $raw.FullName
        if ($LASTEXITCODE -ne 0) { Write-Host 'llvm-profdata could not merge the record.'; exit 1 }
        Write-Host "Record merged: $($raw.Count) file(s), $([math]::Round(($raw | Measure-Object Length -Sum).Sum / 1MB)) MB -> $merged"
        $flags = "$flags -Cprofile-use=$merged"
    }
    $env:RUSTFLAGS = $flags
    $cargoTarget = @('--target', $triple)
    Write-Host "Code generation: $flags (features $features)"
}
Push-Location $root
try { cargo build --locked --profile $Profile -p leonida --features $features @cargoTarget } finally { Pop-Location; $env:RUSTFLAGS = $oldRustFlags }
if ($LASTEXITCODE -eq 0 -and $cargoTarget) {
    $out = Join-Path $root "target\$Profile"
    New-Item -ItemType Directory -Force $out | Out-Null
    foreach ($f in 'leonida.exe', 'leonida.pdb') { Copy-Item (Join-Path $root "target\$triple\$Profile\$f") $out -Force }
}
if ($LASTEXITCODE -eq 0) { Set-Content -Path (Join-Path $root "target\$Profile\built-with.txt") -Value $features -Encoding ascii }
if ($LASTEXITCODE -eq 0) { Write-Host "Built: $(Join-Path $root "target\$Profile\leonida.exe"). Next: scripts\play-nvidia.ps1 -Exe <your copy's executable>$(if ($Profile -ne 'diag') { " -Build $Profile" })" }
