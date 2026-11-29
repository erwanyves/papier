param([string]$DeviceId, [int]$Source, [string]$Folder, [switch]$Discover)
$ErrorActionPreference = 'Stop'
$scanner = $null
$config = $null
$target = $null
$result = $null
Add-Type -AssemblyName System.Runtime.WindowsRuntime

function Await($Operation, $Type) {
  $method = [System.WindowsRuntimeSystemExtensions].GetMethods() |
    Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 } |
    Select-Object -First 1
  $task = $method.MakeGenericMethod($Type).Invoke($null, @($Operation))
  while (-not $task.IsCompleted) { [System.Threading.Thread]::Sleep(25) }
  if ($task.IsFaulted) { throw $task.Exception.InnerException }
  if ($task.IsCanceled) { throw 'Opération Windows annulée.' }
  return $task.Result
}

function IsBusy($ErrorRecord) {
  $error = $ErrorRecord.Exception
  while ($null -ne $error) {
    if ($error.HResult -eq -2147418110) { return $true } # 0x80210006
    if ($error.Message -match 'périphérique est occupé') { return $true }
    $error = $error.InnerException
  }
  return $false
}

try {
  [void][Windows.Devices.Scanners.ImageScanner,Windows.Devices.Scanners,ContentType=WindowsRuntime]
  [void][Windows.Storage.StorageFolder,Windows.Storage,ContentType=WindowsRuntime]
  [Console]::Error.WriteLine('WINRT_STEP: ouverture')
  $scanner = Await ([Windows.Devices.Scanners.ImageScanner]::FromIdAsync($DeviceId)) ([Windows.Devices.Scanners.ImageScanner])
  [Console]::Error.WriteLine('WINRT_STEP: appareil ouvert')

  $scanSource = if ($Source -eq 0) {
    [Windows.Devices.Scanners.ImageScannerScanSource]::Flatbed
  } else {
    [Windows.Devices.Scanners.ImageScannerScanSource]::Feeder
  }
  if (-not $scanner.IsScanSourceSupported($scanSource)) {
    throw "Cette source n'est pas prise en charge."
  }
  $config = if ($Source -eq 0) { $scanner.FlatbedConfiguration } else { $scanner.FeederConfiguration }
  $format = $null
  foreach ($candidate in @(
    [Windows.Devices.Scanners.ImageScannerFormat]::Png,
    [Windows.Devices.Scanners.ImageScannerFormat]::Jpeg,
    [Windows.Devices.Scanners.ImageScannerFormat]::DeviceIndependentBitmap
  )) {
    if ($config.IsFormatSupported($candidate)) { $format = $candidate; break }
  }
  if ($null -eq $format) { throw 'Aucun format image compatible.' }
  $config.Format = $format
  if ($config.IsColorModeSupported([Windows.Devices.Scanners.ImageScannerColorMode]::Color)) {
    $config.ColorMode = [Windows.Devices.Scanners.ImageScannerColorMode]::Color
  }
  $resolution = New-Object Windows.Devices.Scanners.ImageScannerResolution
  $resolution.DpiX = [Math]::Min([Math]::Max(300, $config.MinResolution.DpiX), $config.MaxResolution.DpiX)
  $resolution.DpiY = [Math]::Min([Math]::Max(300, $config.MinResolution.DpiY), $config.MaxResolution.DpiY)
  $config.DesiredResolution = $resolution
  $target = Await ([Windows.Storage.StorageFolder]::GetFolderFromPathAsync($Folder)) ([Windows.Storage.StorageFolder])
  Write-Output ('CONFIGURATION:' + $config.Format + ':' + $config.DesiredResolution.DpiX)

  [Console]::Error.WriteLine('WINRT_STEP: acquisition')
  $result = Await ($scanner.ScanFilesToFolderAsync($scanSource, $target)) ([Windows.Devices.Scanners.ImageScannerScanResult])
  [Console]::Error.WriteLine('WINRT_STEP: acquisition terminée')
  foreach ($file in $result.ScannedFiles) { Write-Output ('PAGE:' + $file.Path) }
} catch {
  if (IsBusy $_) {
    [Console]::Error.WriteLine('SCANNER_BUSY: le périphérique est déjà utilisé par une autre application.')
  } else {
    [Console]::Error.WriteLine(('WINRT_ERROR_HRESULT: 0x{0:X8}' -f $_.Exception.HResult))
    [Console]::Error.WriteLine($_.Exception.ToString())
  }
  exit 1
} finally {
  $result = $null
  $target = $null
  $config = $null
  $scanner = $null
  [GC]::Collect()
  [GC]::WaitForPendingFinalizers()
}
