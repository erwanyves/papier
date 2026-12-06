# Ajoute « version<TAB>notes » en tete de historique.txt (affiche dans l'aide de Papier).
param([Parameter(Mandatory = $true)][string]$Version, [string]$Notes = '')
$ErrorActionPreference = 'Stop'
$path = Join-Path $PSScriptRoot '..\historique.txt'
$old = @()
if (Test-Path $path) { $old = [IO.File]::ReadAllLines($path, [Text.Encoding]::UTF8) }
$notes = ($Notes -split '\s+' | Where-Object { $_ }) -join ' '
# Ligne deja traduite pour cette version (« en: ...<TAB>fr: ... ») : on la garde.
$translated = $old | Where-Object { ($_.Split("`t")[0].Trim() -eq $Version) -and ($_ -match "`ten: ") } | Select-Object -First 1
$first = if ($translated) { $translated.TrimEnd() } else { "$Version`t$notes" }
$lines = @($first) + ($old | Where-Object { $_.Trim() -and ($_.Split("`t")[0].Trim() -ne $Version) })
[IO.File]::WriteAllText($path, (($lines -join "`n") + "`n"), (New-Object Text.UTF8Encoding($false)))
