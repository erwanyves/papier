use crate::model::{ScanDevice, ScanSource};
use crate::report::{describe, scan_step as step};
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

/// Codes WIA (wiadef.h) : scanner occupé ou verrouillé.
const BUSY: [u32; 2] = [0x8021_0006, 0x8021_000D];
/// Bourrage, chargeur vide, problème de papier, intervention, capot, double page :
/// la méthode de secours échouerait de la même façon.
const ATTENTION: [u32; 6] = [0x8021_0002, 0x8021_0003, 0x8021_0004, 0x8021_0008, 0x8021_0016, 0x8021_0020];

/// Refus déjà expliqué à l'utilisateur : inutile d'essayer l'autre méthode.
#[derive(Debug)]
struct Refused(&'static str);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for Refused {}

/// Code Windows (HRESULT) d'une erreur : le message de Windows, traduit dans la
/// langue du PC, ne le contient pas toujours.
fn error_code(error: &anyhow::Error) -> Option<u32> {
    error.chain().find_map(|cause| cause.downcast_ref::<windows::core::Error>()).map(|e| e.code().0 as u32)
}

/// Sources (vitre, chargeur) des scanners déjà ouverts : la détection n'ouvre
/// pas les scanners, elle ne peut donc pas les connaître.
static SOURCES: std::sync::Mutex<Vec<(String, (bool, bool))>> = std::sync::Mutex::new(Vec::new());

/// Vitre et chargeur du scanner, s'il a déjà été ouvert.
pub fn known_sources(id: &str) -> Option<(bool, bool)> {
    SOURCES.lock().ok()?.iter().find(|(known, _)| known == id).map(|(_, sources)| *sources)
}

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
        AsyncStatus::Error => {
            let refused = crate::t!("WinRT operation refused during {step}", step = step);
            // GetResults rend l'erreur de Windows, avec son code.
            Err(match operation.GetResults() {
                Err(error) => anyhow::Error::new(error).context(refused),
                Ok(_) => anyhow::anyhow!(refused),
            })
        }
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
        AsyncStatus::Error => {
            let refused = crate::t!("WinRT operation refused during {step}", step = step);
            // GetResults rend l'erreur de Windows, avec son code.
            Err(match operation.GetResults() {
                Err(error) => anyhow::Error::new(error).context(refused),
                Ok(_) => anyhow::anyhow!(refused),
            })
        }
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
            step(format!("WinRT device: {name}{}", usb_ids(&id)));
            // Aucune ouverture du scanner pendant la détection : les deux
            // sources sont proposées tant que le scanner n'a pas été ouvert.
            let (flatbed, feeder) = known_sources(&id).unwrap_or((true, true));
            devices.push(ScanDevice { id, name, flatbed, feeder });
        }
        Ok(devices)
    })
}

/// « (VID_04B8&PID_012B) » : modèle exact d'un scanner USB, sans numéro de série.
fn usb_ids(id: &str) -> String {
    let id = id.to_ascii_uppercase();
    match id.find("VID_").and_then(|at| id.get(at..at + 17)) {
        Some(ids) if ids.contains("PID_") => format!(" ({ids})"),
        _ => String::new(),
    }
}

pub fn discover() -> Result<Vec<ScanDevice>> {
    crate::report::detection_started();
    match winrt_devices() {
        Ok(devices) if !devices.is_empty() => return Ok(devices),
        Ok(_) => step("WinRT detection: no scanner"),
        Err(error) => step(format!("WinRT detection failed: {}", with_code(&error))),
    }
    let devices = crate::platform::wia_scanners()?;
    step(format!("WIA detection: {} scanner(s)", devices.len()));
    for device in &devices {
        step(format!("WIA device: {}", device.name));
    }
    Ok(devices)
}

/// Erreur en anglais, sans donnée de l'utilisateur, suivie de son code Windows.
fn with_code(error: &anyhow::Error) -> String {
    let text = describe(&format!("{error:#}"));
    match error_code(error) {
        Some(code) => format!("{text} [0x{code:08X}]"),
        None => text,
    }
}

/// Le même scanner, vu par WIA Automation (son identifiant est différent).
fn wia_twin(name: &str) -> Option<ScanDevice> {
    let devices = match crate::platform::wia_scanners() {
        Ok(devices) => devices,
        Err(error) => {
            step(format!("WIA detection failed: {}", describe(&format!("{error:#}"))));
            return None;
        }
    };
    let name = name.trim().to_lowercase();
    let mut same = devices.into_iter().filter(|device| device.name.trim().to_lowercase() == name);
    // Deux scanners du même nom : impossible de savoir lequel utiliser.
    same.next().filter(|_| same.next().is_none())
}

fn scan_winrt(device: ScanDevice, source: ScanSource, folder: PathBuf) -> Result<Vec<PathBuf>> {
    scanner_thread(move || {
        let scanner = await_winrt(
            ImageScanner::FromIdAsync(&HSTRING::from(&device.id))?,
            crate::t!("the opening of the scanner"),
        )?;
        let flatbed = scanner.IsScanSourceSupported(ImageScannerScanSource::Flatbed)?;
        let feeder = scanner.IsScanSourceSupported(ImageScannerScanSource::Feeder)?;
        step(format!("Scanner opened: flatbed {flatbed}, feeder {feeder}"));
        if flatbed || feeder {
            if let Ok(mut known) = SOURCES.lock() {
                known.retain(|(id, _)| *id != device.id);
                known.push((device.id.clone(), (flatbed, feeder)));
            }
        }
        let source = match source {
            // Scanner à défilement : le chargeur est sa seule source.
            ScanSource::Flatbed if !flatbed && feeder => ScanSource::Feeder,
            ScanSource::Feeder if !feeder && flatbed => bail!(Refused(crate::t!(
                "This scanner has no document feeder. Choose the flatbed."
            ))),
            _ if !flatbed && !feeder => bail!(crate::t!("This source is not supported.")),
            source => source,
        };
        let scan_source = if source == ScanSource::Flatbed {
            ImageScannerScanSource::Flatbed
        } else {
            // Sans ce réglage, Windows s'arrête après la première page ; 0 : jusqu'au bout.
            if let Err(error) = scanner.FeederConfiguration()?.SetMaxNumberOfPages(0) {
                step(format!("Number of pages not set [0x{:08X}]", error.code().0));
            }
            ImageScannerScanSource::Feeder
        };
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
        let color = configuration.IsColorModeSupported(ImageScannerColorMode::Color)?;
        if color {
            configuration.SetColorMode(ImageScannerColorMode::Color)?;
        }
        let minimum = configuration.MinResolution()?;
        let maximum = configuration.MaxResolution()?;
        configuration.SetDesiredResolution(ImageScannerResolution {
            DpiX: 300.0_f32.clamp(minimum.DpiX, maximum.DpiX),
            DpiY: 300.0_f32.clamp(minimum.DpiY, maximum.DpiY),
        })?;
        step(format!(
            "Settings: {}, format {}, color {color}, resolution {}x{} to {}x{} dpi",
            if source == ScanSource::Flatbed { "flatbed" } else { "feeder" },
            match format {
                ImageScannerFormat::Png => "PNG",
                ImageScannerFormat::Jpeg => "JPEG",
                _ => "BMP",
            },
            minimum.DpiX,
            minimum.DpiY,
            maximum.DpiX,
            maximum.DpiY
        ));
        let target = await_winrt(
            StorageFolder::GetFolderFromPathAsync(&HSTRING::from(folder.as_os_str()))?,
            crate::t!("the preparation of the scan folder"),
        )?;
        step("Acquisition started");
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
        step(format!("Acquisition finished: {} file(s)", files.len()));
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
    step(format!(
        "Scan: {}, {}",
        device.name,
        if source == ScanSource::Flatbed { "flatbed" } else { "feeder" }
    ));
    if device.id.starts_with("WIA:") {
        return crate::platform::wia_scan(device, source, folder);
    }
    let error = match scan_winrt(device.clone(), source, folder.to_path_buf()) {
        Ok(files) => return Ok(files),
        Err(error) => error,
    };
    step(format!("WinRT scan failed: {}", with_code(&error)));
    if let Some(refused) = error.chain().find_map(|cause| cause.downcast_ref::<Refused>()) {
        bail!(refused.0);
    }
    let code = error_code(&error).unwrap_or_default();
    if BUSY.contains(&code) {
        bail!(crate::t!("The scanner is busy. Close the other scanning applications, then try again."));
    }
    if ATTENTION.contains(&code) {
        bail!(crate::t!(
            "The scanner needs attention: check the paper, the feeder and the cover, then try again ({code}).",
            code = format!("0x{code:08X}")
        ));
    }
    // Délai dépassé : le scanner est peut-être encore au travail.
    let timed_out = error.chain().any(|cause| cause.is::<std::sync::mpsc::RecvTimeoutError>());
    if !timed_out {
        match wia_twin(&device.name) {
            Some(twin) => {
                step("Trying WIA instead");
                match crate::platform::wia_scan(&twin, source, folder) {
                    Ok(files) => {
                        step(format!("WIA scan finished: {} file(s)", files.len()));
                        return Ok(files);
                    }
                    Err(second) => step(format!("WIA scan failed: {}", describe(&format!("{second:#}")))),
                }
            }
            None => step("No single WIA scanner with this name"),
        }
    }
    if code == 0x8021_0015 {
        bail!(crate::t!("Windows does not recognize this driver as a compatible WIA 2.0 scanner (0x80210015)."));
    }
    let details = match code {
        0 => format!("{error:#}"),
        code => format!("{error:#} (0x{code:08X})"),
    };
    bail!(crate::t!("The Windows scan did not succeed: {details}", details = details));
}
