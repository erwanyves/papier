use crate::model::{ScanDevice, ScanSource};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use windows::core::Interface as _;
use windows::core::{RuntimeType, HSTRING};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Scanners::{
    ImageScanner, ImageScannerColorMode, ImageScannerFormat, ImageScannerResolution,
    ImageScannerScanSource,
};
use windows::Storage::StorageFolder;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows_future::{
    AsyncOperationCompletedHandler, AsyncOperationWithProgressCompletedHandler, AsyncStatus,
    IAsyncOperation, IAsyncOperationWithProgress,
};

const BUSY: &str = "0x80210006";

fn scanner_thread<F, T>(operation: F) -> Result<T>
where
    F: FnOnce() -> Result<T> + Send + 'static,
    T: Send + 'static,
{
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if initialized.is_err() {
            let _ = sender.send(Err(anyhow::anyhow!(crate::t!(
                "Could not initialize COM: {error}",
                error = format!("{initialized:?}")
            ))));
            return;
        }
        // Tous les objets WinRT sont créés, utilisés et détruits dans ce thread COM.
        let result = operation();
        unsafe { CoUninitialize() };
        let _ = sender.send(result);
    });
    receiver
        .recv()
        .context(crate::t!("The scanning thread stopped."))?
}

fn await_winrt<T>(operation: IAsyncOperation<T>, step: &'static str) -> Result<T>
where
    T: RuntimeType,
{
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    operation.SetCompleted(&AsyncOperationCompletedHandler::new(
        move |_completed, status| {
            let _ = sender.send(status);
            Ok(())
        },
    ))?;
    let status = receiver
        .recv_timeout(std::time::Duration::from_secs(240))
        .with_context(|| crate::t!("Timed out during {step}", step = step))?;
    match status {
        AsyncStatus::Completed => operation
            .GetResults()
            .with_context(|| crate::t!("Failure during {step}", step = step)),
        AsyncStatus::Error => Err(anyhow::anyhow!(crate::t!("WinRT operation refused during {step}", step = step))),
        _ => Err(anyhow::anyhow!(crate::t!("WinRT operation cancelled during {step}", step = step))),
    }
}

fn await_winrt_with_progress<T>(
    operation: IAsyncOperationWithProgress<T, u32>,
    step: &'static str,
) -> Result<T>
where
    T: RuntimeType,
{
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    operation.SetCompleted(&AsyncOperationWithProgressCompletedHandler::new(
        move |_completed, status| {
            let _ = sender.send(status);
            Ok(())
        },
    ))?;
    let status = receiver
        .recv_timeout(std::time::Duration::from_secs(240))
        .with_context(|| crate::t!("Timed out during {step}", step = step))?;
    match status {
        AsyncStatus::Completed => operation
            .GetResults()
            .with_context(|| crate::t!("Failure during {step}", step = step)),
        AsyncStatus::Error => Err(anyhow::anyhow!(crate::t!("WinRT operation refused during {step}", step = step))),
        _ => Err(anyhow::anyhow!(crate::t!("WinRT operation cancelled during {step}", step = step))),
    }
}

fn winrt_devices() -> Result<Vec<ScanDevice>> {
    scanner_thread(|| {
        let selector = HSTRING::from(
            "System.Devices.InterfaceClassGuid:=\"{6bdd1fc6-810f-11d0-bec7-08002be2092f}\" AND System.Devices.InterfaceEnabled:=System.StructuredQueryType.Boolean#True",
        );
        let information = await_winrt(
            DeviceInformation::FindAllAsyncAqsFilter(&selector)?,
            crate::t!("the scanner detection"),
        )?;
        let mut devices = Vec::new();
        for device in &information {
            let id = device.Id()?.to_string();
            if id.to_ascii_uppercase().contains("MS_COMP_MTP") {
                continue;
            }
            let name = device.Name()?.to_string();
            eprintln!("Scanner Windows détecté : {name}");
            // Aucune ouverture du scanner pendant la détection.
            devices.push(ScanDevice {
                id,
                name,
                flatbed: true,
                feeder: false,
            });
        }
        Ok(devices)
    })
}

pub fn discover() -> Result<Vec<ScanDevice>> {
    match winrt_devices() {
        Ok(devices) if !devices.is_empty() => Ok(devices),
        Ok(_) => crate::platform::wia_scanners(),
        Err(error) => {
            eprintln!("Détection WinRT impossible : {error:#}");
            crate::platform::wia_scanners()
        }
    }
}

fn scan_winrt(device: ScanDevice, source: ScanSource, folder: PathBuf) -> Result<Vec<PathBuf>> {
    scanner_thread(move || {
        let scanner = await_winrt(
            ImageScanner::FromIdAsync(&HSTRING::from(&device.id))?,
            crate::t!("the opening of the scanner"),
        )?;
        let scan_source = if source == ScanSource::Flatbed {
            ImageScannerScanSource::Flatbed
        } else {
            ImageScannerScanSource::Feeder
        };
        if !scanner.IsScanSourceSupported(scan_source)? {
            bail!(crate::t!("This source is not supported."));
        }
        let configuration = if source == ScanSource::Flatbed {
            scanner
                .FlatbedConfiguration()?
                .cast::<windows::Devices::Scanners::IImageScannerSourceConfiguration>()?
        } else {
            scanner
                .FeederConfiguration()?
                .cast::<windows::Devices::Scanners::IImageScannerSourceConfiguration>()?
        };
        let format = if configuration.IsFormatSupported(ImageScannerFormat::Png)? {
            ImageScannerFormat::Png
        } else if configuration.IsFormatSupported(ImageScannerFormat::Jpeg)? {
            ImageScannerFormat::Jpeg
        } else if configuration.IsFormatSupported(ImageScannerFormat::DeviceIndependentBitmap)? {
            ImageScannerFormat::DeviceIndependentBitmap
        } else {
            bail!(crate::t!("No compatible image format."));
        };
        configuration.SetFormat(format)?;
        if configuration.IsColorModeSupported(ImageScannerColorMode::Color)? {
            configuration.SetColorMode(ImageScannerColorMode::Color)?;
        }
        let minimum = configuration.MinResolution()?;
        let maximum = configuration.MaxResolution()?;
        configuration.SetDesiredResolution(ImageScannerResolution {
            DpiX: 300.0_f32.clamp(minimum.DpiX, maximum.DpiX),
            DpiY: 300.0_f32.clamp(minimum.DpiY, maximum.DpiY),
        })?;
        let target = await_winrt(
            StorageFolder::GetFolderFromPathAsync(&HSTRING::from(folder.as_os_str()))?,
            crate::t!("the preparation of the scan folder"),
        )?;
        eprintln!("Acquisition EPSON en cours…");
        let result = await_winrt_with_progress(
            scanner.ScanFilesToFolderAsync(scan_source, &target)?,
            crate::t!("the acquisition of the page"),
        )?;
        let mut files = Vec::new();
        for file in &result.ScannedFiles()? {
            let path = PathBuf::from(file.Path()?.to_string());
            if path.is_file() {
                files.push(path);
            }
        }
        drop(result);
        drop(target);
        drop(configuration);
        drop(scanner);
        if files.is_empty() {
            bail!(crate::t!("The scanner produced no image."));
        }
        Ok(files)
    })
}

pub fn scan(device: &ScanDevice, source: ScanSource, folder: &Path) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(folder)?;
    if device.id.starts_with("WIA:") {
        return crate::platform::wia_scan(device, source, folder);
    }
    match scan_winrt(device.clone(), source, folder.to_path_buf()) {
        Ok(files) => Ok(files),
        Err(error) => {
            let details = format!("{error:#}");
            if details.contains(BUSY) || details.contains("scanner est occupé") {
                bail!(crate::t!("The scanner is busy. Close the other scanning applications, then try again."));
            }
            if details.contains("0x80210015") {
                bail!(crate::t!("Windows does not recognize this driver as a compatible WIA 2.0 scanner (0x80210015)."));
            }
            bail!(crate::t!("The Windows scan did not succeed: {details}", details = details));
        }
    }
}
