# Compila Navaja para Windows y Linux desde Windows. Requiere LLVM-MinGW en el PATH y Python.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$tc = '+stable-x86_64-pc-windows-gnullvm'
if (-not (Test-Path .tools\Scripts\cargo-zigbuild.exe)) {
    python -m venv .tools
    .tools\Scripts\python -m pip install ziglang cargo-zigbuild
}
$env:CARGO_ZIGBUILD_ZIG_PATH = "$PSScriptRoot\.tools\Lib\site-packages\ziglang\zig.exe"
$env:PATH = "$PSScriptRoot\.tools\Scripts;$env:PATH"
New-Item -ItemType Directory -Force dist | Out-Null
# Sin esto, los mensajes de error internos guardan la carpeta de usuario de quien compila.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$HOME\.cargo" }
$remap = foreach ($target in 'x86_64-pc-windows-gnullvm', 'x86_64-unknown-linux-gnu') {
    '--config', "target.$target.rustflags=['--remap-path-prefix=$cargoHome=cargo', '--remap-path-prefix=$PSScriptRoot=navaja']"
}
# Un programa abierto no se puede sobrescribir, pero sí cambiar de nombre.
Remove-Item dist\*.anterior -ErrorAction SilentlyContinue
if (Test-Path dist\navaja.exe) { Move-Item -Force dist\navaja.exe dist\navaja.exe.anterior }
cargo $tc build @remap --release --target x86_64-pc-windows-gnullvm --target-dir target/winrel
if ($LASTEXITCODE) { exit 1 }
cargo $tc zigbuild @remap --release --target x86_64-unknown-linux-gnu.2.31 --target-dir target/linux
if ($LASTEXITCODE) { exit 1 }
Copy-Item target\winrel\x86_64-pc-windows-gnullvm\release\navaja.exe dist\navaja.exe
Copy-Item target\linux\x86_64-unknown-linux-gnu\release\navaja dist\navaja-linux-x86_64
Get-FileHash dist\navaja* | Format-Table Hash, Path
