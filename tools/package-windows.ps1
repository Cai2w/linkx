# Builds the Windows exe and wraps it in the setup program (installer/LinkX.nsi):
#   dist\LinkX.exe          the portable exe
#   dist\linkx-windows-x64-setup.exe    the installer: installs to Program Files (or a chosen folder), can install the system
#                           service (with the virtual monitor driver, installer\vdd.env),
#                           updates an installed copy
#
# Needs Rust (MSVC toolchain), the Windows SDK (GPUI compiles its shaders with its fxc.exe; it
# comes with the Visual Studio C++ build tools) and NSIS 3 (https://nsis.sourceforge.io).
#   -SkipBuild   package the last build in target\release as it is
param([switch]$SkipBuild)
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path -Parent $PSScriptRoot)

$m = Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1
$version = $m.Matches[0].Groups[1].Value
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "unexpected version '$version' in Cargo.toml" }

if (-not $SkipBuild) {
  if (-not $env:RC -and -not (Get-Command rc.exe -ErrorAction SilentlyContinue)) {
    $sdk = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $compiler = Get-ChildItem "$sdk\10.*\x64\rc.exe" -File -ErrorAction SilentlyContinue |
        Sort-Object { [version]$_.Directory.Parent.Name } -Descending | Select-Object -First 1
    if (-not $compiler) { throw 'Windows SDK rc.exe not found. Use a VS Developer shell or set RC.' }
    $env:RC = $compiler.FullName
  }
  cargo build --locked --release -p linkx
  if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
}
New-Item -ItemType Directory -Force dist | Out-Null
$binary = Get-Item 'target\release\linkx.exe'
if ($binary.VersionInfo.ProductName -ne 'LinkX' -or $binary.VersionInfo.ProductVersion -ne $version) {
  throw 'Unexpected executable identity or version. Rebuild LinkX with the MSVC toolchain.'
}
Copy-Item $binary.FullName dist\LinkX.exe

# The virtual monitor driver, pinned in installer\vdd.env.
$pin = @{}
Get-Content installer\vdd.env | Where-Object { $_ -match '^(\w+)=(.+)$' } | ForEach-Object { $pin[$Matches[1]] = $Matches[2] }
$zip = "$PWD\dist\vdd.zip"
$want = $pin.VDD_SHA256.ToUpper()
if (-not (Test-Path $zip) -or (Get-FileHash $zip -Algorithm SHA256).Hash -ne $want) {
  Invoke-WebRequest -Uri $pin.VDD_URL -OutFile $zip -UseBasicParsing
}
if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $want) { throw 'Virtual Display Driver download: SHA-256 mismatch' }
$vdd = "$PWD\dist\vdd"
if (Test-Path $vdd) { Remove-Item -Recurse -Force $vdd }
Expand-Archive $zip -DestinationPath $vdd

$makensis = (Get-Command makensis -ErrorAction SilentlyContinue).Source
if (-not $makensis) {
  $makensis = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
  if (-not (Test-Path $makensis)) { throw 'makensis not found: install NSIS 3 (https://nsis.sourceforge.io)' }
}
& $makensis /V2 /WX /INPUTCHARSET UTF8 "/DVERSION=$version" "/DEXE=$PWD\dist\LinkX.exe" "/DVDD=$vdd" "/DOUTFILE=$PWD\dist\linkx-windows-x64-setup.exe" installer\LinkX.nsi
if ($LASTEXITCODE -ne 0) { throw 'makensis failed' }
"dist\LinkX.exe, dist\linkx-windows-x64-setup.exe $version"
