# Builds dist\Hikyaku-Setup-<version>.exe and dist\Hikyaku-Portable-<version>.exe.
# Both are the same program: its name says what it does.
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location $root
try {
    python tools/notices.py --check
    if ($LASTEXITCODE) { throw 'The licence texts are out of date.' }
    # The variable takes the place of the flags in .cargo\config.toml, so those are read from
    # there. The name of whoever built it stays out of the program.
    $config = Get-Content -Raw .cargo\config.toml
    $flags = [regex]::Matches($config.Substring($config.IndexOf('rustflags')), '"([^"]+)"') | ForEach-Object { $_.Groups[1].Value }
    $env:CARGO_ENCODED_RUSTFLAGS = @($flags) + "--remap-path-prefix=$env:USERPROFILE=~", "--remap-path-prefix=$root=." -join [char]0x1f
    cargo build --release --locked --offline --target x86_64-pc-windows-msvc --target-dir target\release-build
    if ($LASTEXITCODE) { throw 'Hikyaku did not build.' }
    $exe = "$root\target\release-build\x86_64-pc-windows-msvc\release\Hikyaku-Windows.exe"
    $bytes = [IO.File]::ReadAllBytes($exe)
    foreach ($text in [Text.Encoding]::Latin1.GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes), [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1)) {
        if ($text -match '(?i)vcruntime140|api-ms-win-crt') { throw 'Hikyaku needs the Visual C++ runtime.' }
        if ($text -match '(?i)users[\\/]+' + [regex]::Escape($env:USERNAME)) { throw 'Hikyaku contains the name of whoever built it.' }
    }
    if ((Start-Process $exe '--self-check' -Wait -PassThru).ExitCode) { throw 'Hikyaku does not start.' }
    $version = (Select-String Cargo.toml -Pattern '^version = "(.+)"').Matches[0].Groups[1].Value
    New-Item -ItemType Directory -Force dist | Out-Null
    foreach ($kind in 'Setup', 'Portable') { Copy-Item $exe "dist\Hikyaku-$kind-$version.exe" }
    Get-FileHash "dist\Hikyaku-*-$version.exe" | Format-List Path, Hash
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $null
    Pop-Location
}
