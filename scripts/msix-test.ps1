# Installs the Store package on this computer, the way the Store would, and checks that the app works from there.
# For the Windows machines of GitHub: it makes this computer trust a certificate made for the test.
#   ./scripts/msix-test.ps1 out/Ovisha-Snip-0.9.0-store.msix out/check
param([Parameter(Mandatory)][string]$Msix, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
New-Item $Out -ItemType Directory -Force | Out-Null
$Out = (Resolve-Path $Out).Path
$id = Get-Content "$root/store/identity.json" -Raw | ConvertFrom-Json
$failed = @()
# PowerShell 7 cannot always use this module by itself.
Import-Module Appx -UseWindowsPowerShell -WarningAction Ignore
function Check($what, $ok) { Write-Host "$(if ($ok) { 'ok    ' } else { 'FAILED' }) $what"; if (-not $ok) { $script:failed += $what } }
function WaitFor($what) { foreach ($i in 1..60) { if (& $what) { return $true }; Start-Sleep -Milliseconds 500 }; return $false }
function Picture($name) {
  Add-Type -AssemblyName System.Windows.Forms, System.Drawing
  $b = [Windows.Forms.Screen]::PrimaryScreen.Bounds
  $p = New-Object Drawing.Bitmap $b.Width, $b.Height
  [Drawing.Graphics]::FromImage($p).CopyFromScreen($b.Location, [Drawing.Point]::Empty, $b.Size)
  $p.Save("$Out/$name.png")
}

# A signed copy. The one for the Store stays unsigned.
$copy = "$Out/signed.msix"
Copy-Item $Msix $copy -Force
$cert = New-SelfSignedCertificate -Type Custom -Subject $id.publisher -KeyUsage DigitalSignature -CertStoreLocation Cert:\CurrentUser\My -TextExtension '2.5.29.37={text}1.3.6.1.5.5.7.3.3', '2.5.29.19={text}'
Export-Certificate -Cert $cert -FilePath "$Out/test.cer" | Out-Null
Import-Certificate "$Out/test.cer" -CertStoreLocation Cert:\LocalMachine\TrustedPeople | Out-Null
$tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\signtool.exe" | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
& $tool sign /fd SHA256 /sha1 $cert.Thumbprint $copy | Out-Host
if ($LASTEXITCODE) { throw 'The test copy could not be signed' }

Add-AppxPackage $copy
$pkg = Get-AppxPackage $id.name
Check 'installs' ($null -ne $pkg)
$files = "$env:LOCALAPPDATA\Packages\$($pkg.PackageFamilyName)\LocalState"
$usual = "$env:LOCALAPPDATA\com.ovishatech.snip"
$before = Test-Path $usual

Start-Process "shell:AppsFolder\$($pkg.PackageFamilyName)!OvishaSnip"
Check 'opens its window' (WaitFor { Get-Process ovisha-snip -ErrorAction Ignore | Where-Object MainWindowHandle -NE 0 })
Start-Sleep 6
Picture 'library'
$run = @(Get-Process ovisha-snip -ErrorAction Ignore)
Check 'keeps running, from the package' ($run.Count -eq 1 -and $run[0].Path -like "$($pkg.InstallLocation)*")
Write-Host "Files: $((Get-ChildItem $files -ErrorAction Ignore).Name -join ', ')"
Check 'keeps its history in the folder of the package' (@(Get-ChildItem $files -Filter *.db -ErrorAction Ignore).Count -gt 0)
Check 'keeps nothing in the folder of the installer version' ((Test-Path $usual) -eq $before -and -not (Test-Path "$env:LOCALAPPDATA\Packages\$($pkg.PackageFamilyName)\LocalCache\Local\com.ovishatech.snip"))
$task = "HKCU:\Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\$($pkg.PackageFamilyName)\OvishaSnipStart"
Check 'starts with Windows' ((Get-ItemProperty $task -ErrorAction Ignore).State -eq 2)

# A copied text has to arrive in the history of the package.
Set-Clipboard 'Copied for the Store test'
$db = { Get-ChildItem $files -Filter *.db* | ForEach-Object { $s = [IO.File]::Open($_.FullName, 'Open', 'Read', 'ReadWrite'); $r = New-Object IO.StreamReader $s; $r.ReadToEnd(); $r.Close() } }
Check 'remembers a copied text' (WaitFor { (& $db) -match 'Copied for the Store test' })

Stop-Process -Name ovisha-snip -Force
Start-Sleep 2
Remove-AppxPackage $pkg.PackageFullName
Check 'removes itself and its files' (-not (Get-AppxPackage $id.name) -and -not (Test-Path $files))
Remove-Item $copy, "$Out/test.cer", $cert.PSPath, "Cert:\LocalMachine\TrustedPeople\$($cert.Thumbprint)" -Force
# The test that Microsoft runs on packages sent to the Store
$kit = "${env:ProgramFiles(x86)}\Windows Kits\10\App Certification Kit\appcert.exe"
& $kit reset | Out-Null
& $kit test -appxpackagepath $Msix -reportoutputpath "$Out/kit.xml" | Out-Null
$kitSays = ([xml](Get-Content "$Out/kit.xml")).REPORT
$kitSays.SelectNodes('//TEST') | Where-Object { $_.RESULT.InnerText -ne 'PASS' } | ForEach-Object { Write-Host "       $($_.RESULT.InnerText): $($_.NAME)$(if ($_.OPTIONAL -eq 'TRUE') { ' (optional)' })" }
Check 'passes the Windows App Certification Kit' ($kitSays.OVERALL_RESULT -eq 'PASS')
if ($failed) { throw "$($failed.Count) checks failed" }
