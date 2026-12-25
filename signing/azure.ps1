# Signs one file with Azure Artifact Signing. Tauri calls it for luka.exe, the uninstaller and the installer:
#   npx tauri build --config signing/tauri.azure.conf.json
# Needs, once: winget install -e --id Microsoft.Azure.ArtifactSigningClientTools
#              winget install -e --id Microsoft.AzureCLI, then az login
#              %USERPROFILE%\.luka-azure\metadata.json (or the file LUKA_AZURE_METADATA names) with
#              {"Endpoint": "https://<region>.codesigning.azure.net", "CodeSigningAccountName": "<account>", "CertificateProfileName": "<profile>"}
# The account needs the role "Artifact Signing Certificate Profile Signer". No key and no password is stored on this PC.
param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = 'Stop'

function Find-Newest([string[]]$Folders, [string]$Name) {
  $found = foreach ($folder in $Folders) {
    if ($folder -and (Test-Path $folder)) { Get-ChildItem $folder -Recurse -Filter $Name -File -ErrorAction SilentlyContinue | Where-Object { $_.DirectoryName -match '\\x64(\\|$)' } }
  }
  $found | Sort-Object { try { [version]$_.VersionInfo.FileVersionRaw } catch { [version]'0.0' } } | Select-Object -Last 1 -ExpandProperty FullName
}

$metadata = if ($env:LUKA_AZURE_METADATA) { $env:LUKA_AZURE_METADATA } else { Join-Path $env:USERPROFILE '.luka-azure\metadata.json' }
if (-not (Test-Path $metadata)) { throw "Azure signing is not set up: no $metadata" }
$settings = Get-Content $metadata -Raw | ConvertFrom-Json
foreach ($name in 'Endpoint', 'CodeSigningAccountName', 'CertificateProfileName') {
  if (-not $settings.$name) { throw "Azure signing: $name is missing in $metadata" }
}
$tools = @("$env:LOCALAPPDATA\Microsoft\MicrosoftArtifactSigningClientTools", "$env:ProgramFiles\Microsoft\ArtifactSigningClientTools", $env:LUKA_AZURE_TOOLS)
$library = Find-Newest $tools 'Azure.CodeSigning.Dlib.dll'
if (-not $library) { throw 'Azure signing: Azure.CodeSigning.Dlib.dll not found. Install Microsoft.Azure.ArtifactSigningClientTools, or set LUKA_AZURE_TOOLS to its folder.' }
$signtool = Find-Newest ($tools + "${env:ProgramFiles(x86)}\Windows Kits\10\bin") 'signtool.exe'
if (-not $signtool) { throw 'Azure signing: signtool.exe not found (Windows SDK)' }

& $signtool sign /v /fd SHA256 /tr 'http://timestamp.acs.microsoft.com' /td SHA256 /d 'luka launcher' /du 'https://client.luka.wtf' /dlib $library /dmdf $metadata $File
if ($LASTEXITCODE -ne 0) { throw "signtool ended with $LASTEXITCODE for $File" }
$signature = Get-AuthenticodeSignature $File
if ($signature.Status -ne 'Valid') { throw "$File is not signed: $($signature.StatusMessage)" }
