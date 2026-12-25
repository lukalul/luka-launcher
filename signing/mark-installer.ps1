# Writes "NSIS installer" into the launcher's bundle mark, as Tauri does while packing. Usage: mark-installer.ps1 <luka.exe>
param([Parameter(Mandatory)][string]$Program)
$ErrorActionPreference = 'Stop'
$path = (Resolve-Path $Program).Path
$latin = [Text.Encoding]::GetEncoding(28591)
$text = $latin.GetString([IO.File]::ReadAllBytes($path))
$old = '__TAURI_BUNDLE_TYPE_VAR_UNK'
$new = '__TAURI_BUNDLE_TYPE_VAR_NSS'
$at = $text.IndexOf($old, [StringComparison]::Ordinal)
if ($at -lt 0) {
  if ($text.IndexOf($new, [StringComparison]::Ordinal) -ge 0) { 'already marked'; exit 0 }
  throw "no bundle mark in $path"
}
if ($text.IndexOf($old, $at + 1, [StringComparison]::Ordinal) -ge 0) { throw "more than one bundle mark in $path" }
$file = [IO.File]::OpenWrite($path)
try { $file.Position = $at; $file.Write($latin.GetBytes($new), 0, $new.Length) } finally { $file.Dispose() }
'marked'
