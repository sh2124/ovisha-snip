# Makes the Microsoft Store package (MSIX) from a built ovisha-snip.exe. Needs the Windows SDK.
#   ./scripts/msix.ps1 src-tauri/target/release/ovisha-snip.exe out
# Upload the result to Partner Center as it is: the Store signs it.
param([Parameter(Mandatory)][string]$Exe, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$sdk = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\makeappx.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
if (-not $sdk) { throw 'The Windows SDK was not found' }
function Tool($name) {
  & (Join-Path $sdk.DirectoryName $name) @args | Out-Host
  if ($LASTEXITCODE) { throw "$name did not work" }
}

# The Store does not take a version that starts with 0 and keeps the last number for itself: 0.9.1 becomes 1.9.1.0, and 1.0.0 becomes 2.0.0.0.
$app = [version](Get-Content "$root/src-tauri/tauri.conf.json" -Raw | ConvertFrom-Json).version
$version = "$($app.Major + 1).$($app.Minor).$($app.Build).0"
$id = Get-Content "$root/store/identity.json" -Raw | ConvertFrom-Json

New-Item $Out -ItemType Directory -Force | Out-Null
$Out = (Resolve-Path $Out).Path
$dir = Join-Path $Out 'package'
if (Test-Path $dir) { Remove-Item $dir -Recurse -Force }
New-Item $dir -ItemType Directory | Out-Null
Copy-Item $Exe "$dir/ovisha-snip.exe"
Copy-Item "$root/store/Assets" $dir -Recurse
$xml = Get-Content "$root/store/AppxManifest.xml" -Raw
foreach ($w in @{ NAME = $id.name; PUBLISHER = $id.publisher; PUBLISHER_NAME = $id.publisherName; VERSION = $version }.GetEnumerator()) {
  $xml = $xml.Replace("@$($w.Key)@", [Security.SecurityElement]::Escape($w.Value))
}
[IO.File]::WriteAllText("$dir/AppxManifest.xml", $xml)

# The list of pictures for each size
Tool makepri.exe createconfig /cf "$Out/priconfig.xml" /dq en-US /o
Tool makepri.exe new /pr $dir /cf "$Out/priconfig.xml" /mn "$dir/AppxManifest.xml" /of "$dir/resources.pri" /o
$msix = Join-Path $Out "Ovisha-Snip-$app-store.msix"
Tool makeappx.exe pack /d $dir /p $msix /o
Write-Host "Made $msix (Store version $version)"
