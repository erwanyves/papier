# Ajoute « version<TAB>notes » en tete de historique.txt (affiche dans l'aide de Papier).
param([Parameter(Mandatory = $true)][string]$Version, [string]$Notes = '')
$ErrorActionPreference = 'Stop'
$path = Join-Path $PSScriptRoot '..\historique.txt'
$old = @()
if (Test-Path $path) { $old = [IO.File]::ReadAllLines($path, [Text.Encoding]::UTF8) }
$notes = ($Notes -split '\s+' | Where-Object { $_ }) -join ' '
$lines = @("$Version`t$notes") + ($old | Where-Object { $_.Trim() -and ($_.Split("`t")[0].Trim() -ne $Version) })
[IO.File]::WriteAllText($path, (($lines -join "`n") + "`n"), (New-Object Text.UTF8Encoding($false)))
