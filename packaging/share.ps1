# Builds dist\Rusty-Player.exe, the one file people download. The remapped paths keep your Windows user name out of it.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$target = 'x86_64-pc-windows-msvc'
$exe = "$root\dist\Rusty-Player.exe"
python "$PSScriptRoot\notices.py" $target "$root\app\assets\licences.txt"
if ($LASTEXITCODE) { exit $LASTEXITCODE }
Push-Location "$root\app"
try {
    cargo build --release --locked --config "target.$target.rustflags=['--remap-path-prefix=$env:USERPROFILE=home', '-Clink-arg=/PDBALTPATH:%_PDB%']"
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    $built = (cargo metadata --format-version 1 --no-deps --locked | ConvertFrom-Json).target_directory
} finally { Pop-Location }
New-Item -ItemType Directory -Force "$root\dist" | Out-Null
Copy-Item "$built\release\rusty-player.exe" $exe
"{0}  {1:N1} MB" -f $exe, ((Get-Item $exe).Length / 1MB)
