use crate::model::{OcrLanguage, ScanDevice, ScanSource};
use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub(crate) fn powershell_command() -> Command {
    #[allow(unused_mut)] // modifiée seulement sous Windows
    let mut command = Command::new("powershell.exe");
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command
}

fn powershell(script: &str) -> Result<Output> {
    powershell_command()
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .output()
        .context(crate::t!("Windows PowerShell is needed to access the scanner and Windows recognition."))
}

pub(crate) fn script_file(name: &str, content: &str) -> Result<PathBuf> {
    let folder = std::env::temp_dir().join("papier-outils");
    std::fs::create_dir_all(&folder)?;
    let path = folder.join(name);
    // PowerShell 5.1 uses the console's code page and needs a BOM to read accented scripts.
    let mut encoded = b"\xEF\xBB\xBF".to_vec();
    // BOM then param (which must remain the first statement), then UTF-8 console setup.
    let utf8_header = "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\n$OutputEncoding = [System.Text.Encoding]::UTF8\n";
    let insertion = content
        .find("\nparam(")
        .and_then(|start| content[start + 1..].find('\n').map(|end| start + 1 + end + 1))
        .unwrap_or(0);
    encoded.extend_from_slice(&content.as_bytes()[..insertion]);
    encoded.extend_from_slice(utf8_header.as_bytes());
    encoded.extend_from_slice(&content.as_bytes()[insertion..]);
    if std::fs::read(&path).ok().as_deref() == Some(encoded.as_slice()) {
        return Ok(path);
    }
    // PowerShell peut conserver le script précédent mappé après sa fermeture :
    // ne jamais écraser ce fichier, notamment entre deux pages OCR.
    let unique = format!("{}-{}.ps1", path.file_stem().and_then(|value| value.to_str()).unwrap_or("script"), uuid::Uuid::new_v4());
    let path = folder.join(unique);
    std::fs::write(&path, encoded)?;
    Ok(path)
}

pub fn wia_scanners() -> Result<Vec<ScanDevice>> {
    let script = script_file(
        "scanners.ps1",
        r#"
$ErrorActionPreference = 'Stop'
try {
  $manager = New-Object -ComObject WIA.DeviceManager
  foreach ($info in $manager.DeviceInfos) {
    if ($info.Type -eq 1) { Write-Output ($info.DeviceID + '|' + $info.Properties['Name'].Value) }
  }
} catch { Write-Error $_; exit 1 }
"#,
    )?;
    let output = powershell(script.to_string_lossy().as_ref())?;
    if !output.status.success() {
        bail!(crate::t!(
            "Could not query the WIA scanners: {error}",
            error = String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let (id, name) = line.trim().split_once('|')?;
            Some(ScanDevice {
                id: format!("WIA:{id}"),
                name: name.to_string(),
                flatbed: true,
                feeder: true,
            })
        })
        .collect())
}

pub fn wia_scan(device: &ScanDevice, source: ScanSource, folder: &Path) -> Result<Vec<PathBuf>> {
    let temporary = std::env::temp_dir().join("papier-scans-wia");
    std::fs::create_dir_all(&temporary)?;
    std::fs::create_dir_all(folder)?;
    let script = script_file(
        "scan.ps1",
        r#"
param([string]$DeviceId, [int]$Feeder, [string]$Folder)
$ErrorActionPreference = 'Stop'
try {
  $dialog = New-Object -ComObject WIA.CommonDialog
  $manager = New-Object -ComObject WIA.DeviceManager
  $device = $null
  foreach ($info in $manager.DeviceInfos) { if ($info.DeviceID -eq $DeviceId) { $device = $info.Connect(); break } }
  if ($null -eq $device) { throw 'PAPIER_NOT_FOUND' }
  Write-Output ('CONNEXION:' + $device.Properties['Name'].Value)
  if ($Feeder -ne 0) { try { $device.Properties['Document Handling Select'].Value = $Feeder } catch { throw 'PAPIER_NO_FEEDER' } }
  $format = '{B96B3CAB-0728-11D3-9D7B-0000F81EF32E}' # BMP, conversion en JPEG après acquisition
  # Le secours WIA conserve les valeurs du pilote : aucune propriété non vérifiée
  # n'est écrite avant l'acquisition.
  for ($i = 1; $i -le 50; $i++) {
    $path = Join-Path $Folder ('scan-' + [guid]::NewGuid().ToString() + '.bmp')
    try {
      $item = $device.Items.Item(1)
      Write-Output 'TRANSFERT'
      try { $image = $dialog.ShowTransfer($item, $format, $false) }
      catch {
        # Chargeur vide après la dernière page : pas de fenêtre de Windows.
        if ($i -gt 1) { throw }
        Write-Output ('TRANSFERT_DIALOGUE:' + $_.Exception.Message)
        try { $image = $item.Transfer($format) }
        catch {
          Write-Output ('TRANSFERT_DIRECT:' + $_.Exception.Message)
          $image = $dialog.ShowAcquireImage(1,0,0,$format,$false,$false,$false)
        }
      }
      if ($null -eq $image) { break }
      Write-Output 'ENREGISTREMENT'
      $image.SaveFile($path)
      Write-Output ('PAGE:' + $path)
    } catch {
      if ($i -eq 1) { throw }
      break
    }
    if ($Feeder -eq 0) { break }
  }
} catch { Write-Error ($_.Exception.Message + ' [HRESULT 0x' + $_.Exception.HResult.ToString('X8') + ']'); exit 1 }
"#,
    )?;
    let output = powershell_command()
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(&script)
        .arg("-DeviceId")
        .arg(device.id.strip_prefix("WIA:").unwrap_or(&device.id))
        .arg("-Feeder")
        .arg(if source == ScanSource::Feeder {
            "1"
        } else {
            "0"
        })
        .arg("-Folder")
        .arg(&temporary)
        .output()?;
    if !output.status.success() {
        let details = String::from_utf8_lossy(&output.stderr);
        if details.contains("PAPIER_NOT_FOUND") {
            bail!(crate::t!("The selected scanner is no longer connected. Refresh the list."));
        }
        if details.contains("PAPIER_NO_FEEDER") {
            bail!(crate::t!("This scanner has no document feeder. Choose the flatbed."));
        }
        if details.contains("0x80070005") {
            bail!(crate::t!("The scanner is detected, but its WIA driver refuses the acquisition (0x80070005). Close the other scanning programs and try scanning from the Windows settings. If the problem persists, reinstall the scanner's driver or use the manufacturer's software, then import the image into Papier."));
        }
        bail!(crate::t!(
            "The scan did not succeed: {details}\nWIA log: {log}",
            details = details,
            log = String::from_utf8_lossy(&output.stdout)
        ));
    }
    let files = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().strip_prefix("PAGE:"))
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect::<Vec<_>>();
    if files.is_empty() {
        bail!(crate::t!("No page was scanned."));
    }
    Ok(files)
}

/// Un Tesseract utilisable : l'exécutable, son dossier de langues éventuel et sa provenance.
#[derive(Clone, Debug)]
struct Tesseract {
    program: PathBuf,
    tessdata: Option<PathBuf>,
    origin: &'static str,
    /// Langues installées (codes Tesseract : fra, eng…). Vide si la liste n'a pas pu être lue.
    languages: Vec<String>,
}

fn program_files_folders() -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|name| std::env::var_os(name).map(PathBuf::from))
        .collect();
    folders.push(PathBuf::from(r"C:\Program Files"));
    folders.push(PathBuf::from(r"C:\Program Files (x86)"));
    let mut unique: Vec<PathBuf> = Vec::new();
    for folder in folders {
        if !unique.iter().any(|known| known.as_os_str().eq_ignore_ascii_case(folder.as_os_str())) {
            unique.push(folder);
        }
    }
    unique
}

/// Ce que les Préférences affichent d'un Tesseract trouvé.
#[derive(Clone, Debug)]
pub struct TesseractInfo {
    pub program: PathBuf,
    pub origin: String,
    pub version: Option<String>,
    pub languages: Vec<String>,
    /// Possède les langues de reconnaissance choisies.
    pub usable: bool,
}

/// Page officielle de téléchargement adaptée au système.
pub fn tesseract_download_page() -> &'static str {
    if cfg!(windows) {
        // Installeur Windows maintenu par la bibliothèque universitaire de Mannheim,
        // recommandé par la documentation officielle de Tesseract.
        "https://github.com/UB-Mannheim/tesseract/wiki"
    } else {
        "https://tesseract-ocr.github.io/tessdoc/Installation.html"
    }
}

/// Conseils d'installation adaptés au système.
pub fn tesseract_install_hint() -> &'static str {
    if cfg!(windows) {
        crate::t!("Download the 64-bit installer (tesseract-ocr-w64-setup…exe). During installation, expand “Additional language data (download)” and tick “French”: without it, only English is installed. Keep the proposed folder: Papier will find it on its own.")
    } else if cfg!(target_os = "macos") {
        crate::t!("With Homebrew: brew install tesseract tesseract-lang (tesseract-lang adds French).")
    } else {
        crate::t!("Debian, Ubuntu: sudo apt install tesseract-ocr tesseract-ocr-fra. Fedora: sudo dnf install tesseract tesseract-langpack-fra.")
    }
}

/// L'OCR Windows sert de secours quand aucun Tesseract ne convient.
pub fn has_fallback_ocr() -> bool {
    cfg!(windows)
}

/// Mode test (variable PAPIER_SANS_TESSERACT ou option --sans-tesseract) :
/// les Tesseract installés sont ignorés, comme sur un PC qui n'en a pas.
pub fn tesseract_ignored() -> bool {
    std::env::var_os("PAPIER_SANS_TESSERACT").is_some()
}

/// Exécutable choisi à la main dans les Préférences (prioritaire).
static CHOSEN: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);
/// Résultat de la dernière recherche ; vidé par `refresh_tesseract`.
static FOUND: std::sync::RwLock<Option<std::sync::Arc<Vec<Tesseract>>>> = std::sync::RwLock::new(None);

/// Indique l'exécutable choisi à la main (ou aucun) et relance la recherche.
pub fn set_tesseract_program(program: Option<PathBuf>) {
    *CHOSEN.write().unwrap_or_else(|e| e.into_inner()) = program;
    refresh_tesseract();
}

/// Oublie la recherche précédente : la prochaine reconnaissance cherche à nouveau
/// (Tesseract installé ou désinstallé pendant que Papier tourne).
pub fn refresh_tesseract() {
    *FOUND.write().unwrap_or_else(|e| e.into_inner()) = None;
}

fn hidden_command(program: &Path) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command
}

/// Langues d'un Tesseract : fichiers du dossier tessdata, sinon `--list-langs`.
fn installed_languages(program: &Path, tessdata: Option<&Path>) -> Vec<String> {
    let mut languages: Vec<String> = match tessdata {
        Some(folder) => std::fs::read_dir(folder)
            .map(|entries| {
                entries
                    .filter_map(|entry| entry.ok())
                    .filter_map(|entry| {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        name.strip_suffix(".traineddata").map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default(),
        None => hidden_command(program)
            .arg("--list-langs")
            .output()
            .map(|output| {
                // Selon les versions, la liste sort sur stdout ou stderr ; la 1re ligne est un titre.
                let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
                text.push('\n');
                text.push_str(&String::from_utf8_lossy(&output.stderr));
                text.lines()
                    .map(str::trim)
                    .filter(|line| {
                        !line.is_empty()
                            && line.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    })
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default(),
    };
    languages.sort();
    languages.dedup();
    languages
}

fn standard_locations() -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        // L'installeur ne modifie plus le PATH : on regarde ses dossiers habituels,
        // ce qui trouve aussi une installation faite pendant que Papier tourne.
        for folder in program_files_folders() {
            paths.push(folder.join(r"Tesseract-OCR\tesseract.exe"));
        }
        if let Some(local) = dirs::data_local_dir() {
            paths.push(local.join(r"Programs\Tesseract-OCR\tesseract.exe"));
            paths.push(local.join(r"Tesseract-OCR\tesseract.exe"));
        }
    } else {
        // Une appli lancée depuis le Finder ne voit pas le PATH de Homebrew.
        for folder in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/opt/local/bin"] {
            paths.push(Path::new(folder).join("tesseract"));
        }
    }
    paths
}

fn find_tesseracts() -> Vec<Tesseract> {
    let mut found = Vec::new();
    // 0. Exécutable choisi dans les Préférences.
    if let Some(program) = CHOSEN.read().unwrap_or_else(|e| e.into_inner()).clone() {
        found.push(Tesseract { program, tessdata: None, origin: "Tesseract (choisi)", languages: Vec::new() });
    }
    // 1. Tesseract installé normalement (PATH ou dossier standard), avec ses propres langues.
    if let Ok(program) = which::which("tesseract") {
        found.push(Tesseract { program, tessdata: None, origin: "Tesseract", languages: Vec::new() });
    }
    for program in standard_locations() {
        found.push(Tesseract { program, tessdata: None, origin: "Tesseract", languages: Vec::new() });
    }
    if cfg!(windows) {
        // 2. Celui de NAPS2 : programme dans Program Files, modèles « best » (les plus précis)
        //    téléchargés dans AppData\Roaming.
        if let Some(roaming) = dirs::data_dir() {
            let tessdata = roaming.join(r"NAPS2\components\tesseract4\best");
            for folder in program_files_folders() {
                for program in [r"NAPS2\lib\_win64\tesseract.exe", r"NAPS2\lib\_win32\tesseract.exe"] {
                    found.push(Tesseract {
                        program: folder.join(program),
                        tessdata: Some(tessdata.clone()),
                        origin: "Tesseract (NAPS2)",
                        languages: Vec::new(),
                    });
                }
            }
        }
        // 3. Celui de Paperwork, avec les langues livrées par Paperwork.
        for folder in program_files_folders() {
            found.push(Tesseract {
                program: folder.join(r"Paperwork\Tesseract\tesseract.exe"),
                tessdata: Some(folder.join(r"Paperwork\data\Tessdata")),
                origin: "Tesseract (Paperwork)",
                languages: Vec::new(),
            });
        }
    }
    // Pour essayer Papier comme sur un PC sans Tesseract : seul l'exécutable choisi
    // à la main dans les Préférences compte.
    if tesseract_ignored() {
        found.retain(|candidate| candidate.origin == "Tesseract (choisi)");
    }
    found.retain(|candidate| candidate.program.is_file());
    // Un même exécutable (PATH et dossier standard) n'est gardé qu'une fois.
    let mut unique: Vec<Tesseract> = Vec::new();
    for candidate in found {
        let same = |known: &Tesseract| {
            known.program == candidate.program
                || std::fs::canonicalize(&known.program).ok() == std::fs::canonicalize(&candidate.program).ok()
        };
        if !unique.iter().any(same) {
            unique.push(candidate);
        }
    }
    for candidate in &mut unique {
        candidate.languages = installed_languages(&candidate.program, candidate.tessdata.as_deref());
    }
    unique
}

/// Les Tesseract présents sur ce PC, du préféré au moins préféré.
/// Recherche mémorisée jusqu'au prochain `refresh_tesseract` (l'interface interroge l'état souvent).
fn tesseract_candidates() -> std::sync::Arc<Vec<Tesseract>> {
    if let Some(found) = FOUND.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return found.clone();
    }
    let found = std::sync::Arc::new(find_tesseracts());
    *FOUND.write().unwrap_or_else(|e| e.into_inner()) = Some(found.clone());
    found
}

fn has_languages(tesseract: &Tesseract, language: OcrLanguage) -> bool {
    // Liste illisible : on tente quand même, Tesseract dira ce qui manque.
    tesseract.languages.is_empty()
        || language.code().split('+').all(|code| tesseract.languages.iter().any(|known| known == code))
}

/// Premier Tesseract qui possède les langues demandées.
fn tesseract_for(language: OcrLanguage) -> Option<Tesseract> {
    tesseract_candidates().iter().find(|candidate| has_languages(candidate, language)).cloned()
}

/// Tous les Tesseract trouvés, avec leur version, pour les Préférences.
/// Lance une nouvelle recherche : à appeler hors du fil de l'interface.
pub fn tesseract_report(language: OcrLanguage) -> Vec<TesseractInfo> {
    refresh_tesseract();
    tesseract_candidates()
        .iter()
        .map(|candidate| {
            let version = hidden_command(&candidate.program).arg("--version").output().ok().and_then(|output| {
                let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
                text.push('\n');
                text.push_str(&String::from_utf8_lossy(&output.stderr));
                text.lines()
                    .find(|line| line.trim_start().starts_with("tesseract"))
                    .map(|line| line.trim().trim_start_matches("tesseract").trim().trim_start_matches('v').to_string())
            });
            TesseractInfo {
                program: candidate.program.clone(),
                origin: candidate.origin.to_string(),
                version,
                languages: candidate.languages.clone(),
                usable: has_languages(candidate, language),
            }
        })
        .collect()
}

fn windows_ocr(image: &Path, language: OcrLanguage) -> Result<String> {
    // L'image du document n'est jamais ouverte par Windows : on travaille sur une copie.
    // Cela évite qu'une projection WinRT retarde la suppression ou la modification du document.
    let temporary_image = std::env::temp_dir().join(format!("papier-ocr-image-{}.png", uuid::Uuid::new_v4()));
    let decoded = image::open(image)
        .with_context(|| crate::t!("Could not decode the OCR image: {file}", file = image.display()))?;
    decoded.save(&temporary_image).context(crate::t!("Could not make a temporary copy of the OCR image"))?;
    drop(decoded);
    let result = windows_ocr_inner(&temporary_image, language);
    cleanup_temporary(&temporary_image);
    result
}

fn windows_ocr_inner(image: &Path, language: OcrLanguage) -> Result<String> {
    let script = script_file(
        "ocr-windows.ps1",
        r#"
param([string]$Path, [string]$Language, [string]$Out)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
function Await($Operation, $Type) {
  $method = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 } | Select-Object -First 1
  $task = $method.MakeGenericMethod($Type).Invoke($null, @($Operation))
  $task.Wait()
  return $task.Result
}
try {
  [void][Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
  [void][Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
  [void][Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]
  [void][Windows.Globalization.Language,Windows.Globalization,ContentType=WindowsRuntime]
  $bytes = [System.IO.File]::ReadAllBytes($Path)
  $memory = New-Object System.IO.MemoryStream(,$bytes)
  $stream = [System.IO.WindowsRuntimeStreamExtensions]::AsRandomAccessStream($memory)
  $decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
  $bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
  $codes = if ($Language -eq 'fra') { @('fr-FR') } elseif ($Language -eq 'eng') { @('en-US') } else { @('fr-FR','en-US') }
  $results = @()
  foreach ($code in $codes) {
    $lang = New-Object Windows.Globalization.Language $code
    if ([Windows.Media.Ocr.OcrEngine]::IsLanguageSupported($lang)) {
      $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage($lang)
      $result = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
      $results += $result.Text
    }
  }
  if ($results.Count -eq 0) {
    $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
    if ($null -eq $engine) { throw 'Installez le module OCR français ou anglais de Windows, ou Tesseract avec ses langues fra et eng.' }
    $result = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
    $results += $result.Text
  }
  $text = $results | Sort-Object { $_.Length } -Descending | Select-Object -First 1
  [System.IO.File]::WriteAllText($Out, [string]$text, (New-Object System.Text.UTF8Encoding $false))
} catch {
  $detail = $_.Exception
  while ($null -ne $detail.InnerException) { $detail = $detail.InnerException }
  Write-Error ($_.Exception.Message + ' | ' + $detail.Message)
  exit 1
} finally {
  if ($null -ne $bitmap) { $bitmap.Dispose() }
  if ($null -ne $stream) { $stream.Dispose() }
  if ($null -ne $memory) { $memory.Dispose() }
  $decoder = $null
  [GC]::Collect()
  [GC]::WaitForPendingFinalizers()
}
"#,
    )?;
    let lang = match language {
        OcrLanguage::French => "fra",
        OcrLanguage::English => "eng",
        OcrLanguage::FrenchAndEnglish => "fra+eng",
    };
    let absolute = image.canonicalize()
        .with_context(|| crate::t!("OCR image not found: {file}", file = image.display()))?;
    // StorageFile handles ordinary Windows paths, not Rust's extended-length \\?\ prefix.
    let absolute = absolute.to_string_lossy().strip_prefix(r"\\?\")
        .map(PathBuf::from)
        .unwrap_or(absolute);
    let result_file = std::env::temp_dir().join(format!(
        "papier-ocr-texte-{}.txt",
        uuid::Uuid::new_v4()
    ));
    let output = powershell_command()
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(script)
        .arg("-Path")
        .arg(absolute)
        .arg("-Language")
        .arg(lang)
        .arg("-Out")
        .arg(&result_file)
        .output()
        .context(crate::t!("Could not start Windows recognition"))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&result_file);
        bail!(crate::t!(
            "Recognition failed: {error}",
            error = String::from_utf8_lossy(&output.stderr)
        ));
    }
    let text = std::fs::read_to_string(&result_file)
        .context(crate::t!("Could not read the OCR result as UTF-8"));
    cleanup_temporary(&result_file); // Seul notre résultat temporaire est supprimé.
    Ok(text?.trim().to_string())
}

/// Mots et positions par l'OCR Windows (résultat le plus riche parmi les langues).
fn windows_ocr_words(image: &Path, language: OcrLanguage) -> Result<Vec<crate::words::WordBox>> {
    let temporary_image = std::env::temp_dir().join(format!("papier-ocr-mots-{}.png", uuid::Uuid::new_v4()));
    let decoded = image::open(image)
        .with_context(|| crate::t!("Could not decode the OCR image: {file}", file = image.display()))?;
    decoded.save(&temporary_image).context(crate::t!("Could not make a temporary copy of the OCR image"))?;
    drop(decoded);
    let result = windows_ocr_words_inner(&temporary_image, language);
    cleanup_temporary(&temporary_image);
    result
}

fn windows_ocr_words_inner(image: &Path, language: OcrLanguage) -> Result<Vec<crate::words::WordBox>> {
    let script = script_file(
        "ocr-windows-mots.ps1",
        r#"
param([string]$Path, [string]$Language, [string]$Out)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
function Await($Operation, $Type) {
  $method = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 } | Select-Object -First 1
  $task = $method.MakeGenericMethod($Type).Invoke($null, @($Operation))
  $task.Wait()
  return $task.Result
}
try {
  [void][Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
  [void][Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics.Imaging,ContentType=WindowsRuntime]
  [void][Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]
  [void][Windows.Globalization.Language,Windows.Globalization,ContentType=WindowsRuntime]
  $bytes = [System.IO.File]::ReadAllBytes($Path)
  $memory = New-Object System.IO.MemoryStream(,$bytes)
  $stream = [System.IO.WindowsRuntimeStreamExtensions]::AsRandomAccessStream($memory)
  $decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
  $bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
  $codes = if ($Language -eq 'fra') { @('fr-FR') } elseif ($Language -eq 'eng') { @('en-US') } else { @('fr-FR','en-US') }
  $best = $null
  foreach ($code in $codes) {
    $lang = New-Object Windows.Globalization.Language $code
    if ([Windows.Media.Ocr.OcrEngine]::IsLanguageSupported($lang)) {
      $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage($lang)
      $result = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
      if ($null -eq $best -or $result.Text.Length -gt $best.Text.Length) { $best = $result }
    }
  }
  if ($null -eq $best) {
    $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
    if ($null -eq $engine) { throw 'Aucun module OCR Windows disponible.' }
    $best = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
  }
  $inv = [System.Globalization.CultureInfo]::InvariantCulture
  $sb = New-Object System.Text.StringBuilder
  [void]$sb.Append([string]$bitmap.PixelWidth + ' ' + [string]$bitmap.PixelHeight + "`n")
  foreach ($line in $best.Lines) {
    foreach ($word in $line.Words) {
      $r = $word.BoundingRect
      [void]$sb.Append($r.X.ToString($inv) + "`t" + $r.Y.ToString($inv) + "`t" + $r.Width.ToString($inv) + "`t" + $r.Height.ToString($inv) + "`t" + $word.Text + "`n")
    }
  }
  [System.IO.File]::WriteAllText($Out, $sb.ToString(), (New-Object System.Text.UTF8Encoding $false))
} catch {
  $detail = $_.Exception
  while ($null -ne $detail.InnerException) { $detail = $detail.InnerException }
  Write-Error ($_.Exception.Message + ' | ' + $detail.Message)
  exit 1
} finally {
  if ($null -ne $bitmap) { $bitmap.Dispose() }
  if ($null -ne $stream) { $stream.Dispose() }
  if ($null -ne $memory) { $memory.Dispose() }
  $decoder = $null
  [GC]::Collect()
  [GC]::WaitForPendingFinalizers()
}
"#,
    )?;
    let absolute = image.canonicalize()
        .with_context(|| crate::t!("OCR image not found: {file}", file = image.display()))?;
    let absolute = absolute.to_string_lossy().strip_prefix(r"\\?\")
        .map(PathBuf::from)
        .unwrap_or(absolute);
    let result_file = std::env::temp_dir().join(format!("papier-ocr-mots-{}.txt", uuid::Uuid::new_v4()));
    let output = powershell_command()
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("-Path")
        .arg(absolute)
        .arg("-Language")
        .arg(language.code())
        .arg("-Out")
        .arg(&result_file)
        .output()
        .context(crate::t!("Could not start Windows recognition"))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&result_file);
        bail!(crate::t!("Could not locate the words: {error}", error = String::from_utf8_lossy(&output.stderr)));
    }
    let text = std::fs::read_to_string(&result_file).context(crate::t!("Could not read the word positions"));
    cleanup_temporary(&result_file);
    Ok(crate::words::from_windows_ocr(&text?))
}

fn cleanup_temporary(path: &Path) {
    for _ in 0..40 {
        match std::fs::remove_file(path) {
            Ok(()) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
            Err(error) if error.raw_os_error() == Some(1224) => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(_) => break,
        }
    }
    // Un verrou de nettoyage ne doit jamais annuler une reconnaissance déjà réussie.
}

pub fn ocr_max_dimension() -> Result<u32> {
    let script = script_file(
        "ocr-windows-limit.ps1",
        r#"
$ErrorActionPreference = 'Stop'
try {
  [void][Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]
  Write-Output ([Windows.Media.Ocr.OcrEngine]::MaxImageDimension)
} catch { Write-Error $_; exit 1 }
"#,
    )?;
    let output = powershell_command()
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(script)
        .output()
        .context(crate::t!("Could not read the Windows OCR limit"))?;
    if !output.status.success() {
        bail!(crate::t!(
            "Windows OCR limit unavailable: {error}",
            error = String::from_utf8_lossy(&output.stderr)
        ));
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse::<u32>()
        .context(crate::t!("Invalid Windows OCR limit value"))
}

/// Copie de travail pour l'OCR : niveaux de gris, puis contraste étiré
/// (le 1 % de pixels les plus sombres devient noir, le 1 % le plus clair devient blanc).
/// Le fond grisâtre du scanner devient blanc et l'encre pâle se renforce.
/// Renvoie le fichier temporaire et une résolution estimée pour Tesseract.
fn prepared_for_ocr(image: &Path, max_dimension: Option<u32>) -> Result<(PathBuf, u32)> {
    let (width, height) = image::image_dimensions(image)
        .with_context(|| crate::t!("Dimensions before OCR: {file}", file = image.display()))?;
    let mut gray = match max_dimension {
        Some(limit) if width.max(height) > limit => resized_for_ocr(image, limit)?.to_luma8(),
        _ => image::open(image)
            .with_context(|| crate::t!("Could not decode the OCR image: {file}", file = image.display()))?
            .to_luma8(),
    };
    let mut histogram = [0u64; 256];
    for value in gray.as_raw() {
        histogram[*value as usize] += 1;
    }
    let cut = (gray.as_raw().len() as u64 / 100).max(1);
    let mut sum = 0;
    let low = (0..256).find(|&v| { sum += histogram[v]; sum > cut }).unwrap_or(0);
    sum = 0;
    let high = (0..256).rev().find(|&v| { sum += histogram[v]; sum > cut }).unwrap_or(255);
    // Une page presque uniforme (blanche) n'est pas étirée : on amplifierait le bruit.
    if high > low + 32 {
        let span = (high - low) as u32;
        for value in gray.iter_mut() {
            let v = (*value as usize).clamp(low, high) - low;
            *value = (v as u32 * 255 / span) as u8;
        }
    }
    // Résolution estimée en supposant un A4 (29,7 cm = 11,69 pouces sur le grand côté).
    let dpi = ((gray.width().max(gray.height()) as f32 / 11.69).round() as u32).clamp(100, 600);
    let temporary = std::env::temp_dir().join(format!("papier-ocr-prepare-{}.png", uuid::Uuid::new_v4()));
    gray.save(&temporary).context(crate::t!("Could not prepare the copy for OCR"))?;
    Ok((temporary, dpi))
}

fn run_tesseract(tesseract: &Tesseract, image: &Path, language: OcrLanguage, dpi: u32) -> Result<String> {
    let mut command = hidden_command(&tesseract.program); // pas de console qui clignote
    if let Some(tessdata) = &tesseract.tessdata {
        command.arg("--tessdata-dir").arg(tessdata);
    }
    let output = command
        .arg(image)
        .arg("stdout")
        .arg("-l")
        .arg(language.code())
        .arg("--psm")
        .arg("3")
        .arg("--dpi")
        .arg(dpi.to_string())
        .output()
        .with_context(|| crate::t!("Could not start {program}", program = tesseract.program.display()))?;
    if !output.status.success() {
        bail!("{} : {}", tesseract.origin, String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

/// OCR d'une page : Tesseract s'il est présent (comme Paperwork), sinon Windows OCR.
/// `windows_limit` : taille maximale acceptée par Windows OCR, si elle est connue.
fn ocr_page(image: &Path, language: OcrLanguage, windows_limit: Option<u32>) -> Result<(String, String)> {
    let mut tesseract_error = None;
    if let Some(tesseract) = tesseract_for(language) {
        // Tesseract lit l'image entière : aucune réduction.
        let result = match prepared_for_ocr(image, None) {
            Ok((prepared, dpi)) => {
                let result = run_tesseract(&tesseract, &prepared, language, dpi);
                cleanup_temporary(&prepared);
                result
            }
            // Préparation impossible : Tesseract lit l'original.
            Err(_) => run_tesseract(&tesseract, image, language, 300),
        };
        match result {
            Ok(text) => return Ok((text, tesseract.origin.to_string())),
            Err(error) => tesseract_error = Some(error),
        }
    }
    let windows = match prepared_for_ocr(image, windows_limit) {
        Ok((prepared, _)) => {
            let result = windows_ocr(&prepared, language);
            cleanup_temporary(&prepared);
            result
        }
        Err(_) => windows_ocr(image, language),
    };
    match (windows, tesseract_error) {
        (Ok(text), _) => Ok((text, "Windows OCR".to_string())),
        (Err(error), Some(previous)) => Err(error.context(crate::t!("Tesseract also failed: {error}", error = format!("{previous:#}")))),
        (Err(error), None) => Err(error),
    }
}

pub fn ocr_with_limit(image: &Path, language: OcrLanguage, max_dimension: u32) -> Result<(String, String)> {
    ocr_page(image, language, Some(max_dimension))
}

fn resized_for_ocr(image: &Path, max_dimension: u32) -> Result<image::DynamicImage> {
    let (width, height) = image::image_dimensions(image)?;
    let scale = max_dimension as f32 / width.max(height) as f32;
    Ok(image::open(image)?
        .resize_exact(
            ((width as f32 * scale).round() as u32).max(1),
            ((height as f32 * scale).round() as u32).max(1),
            image::imageops::FilterType::Triangle,
        ))
}

fn run_tesseract_words(tesseract: &Tesseract, image: &Path, language: OcrLanguage, dpi: u32) -> Result<Vec<crate::words::WordBox>> {
    let mut command = hidden_command(&tesseract.program);
    if let Some(tessdata) = &tesseract.tessdata {
        command.arg("--tessdata-dir").arg(tessdata);
    }
    let output = command
        .arg(image)
        .arg("stdout")
        .arg("-l")
        .arg(language.code())
        .arg("--psm")
        .arg("3")
        .arg("--dpi")
        .arg(dpi.to_string())
        .arg("tsv")
        .output()
        .with_context(|| crate::t!("Could not start {program}", program = tesseract.program.display()))?;
    if !output.status.success() {
        bail!("{} : {}", tesseract.origin, String::from_utf8_lossy(&output.stderr).trim());
    }
    Ok(crate::words::from_tesseract_tsv(&String::from_utf8_lossy(&output.stdout)))
}

/// Limite de taille de l'OCR Windows, lue une seule fois.
fn windows_limit() -> Option<u32> {
    static LIMIT: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *LIMIT.get_or_init(|| if cfg!(windows) { ocr_max_dimension().ok() } else { None })
}

/// Position des mots d'une page (pour encadrer les résultats de recherche) :
/// Tesseract s'il est présent, sinon l'OCR Windows, comme `ocr`.
pub fn ocr_words(image: &Path, language: OcrLanguage) -> Result<Vec<crate::words::WordBox>> {
    let mut tesseract_error = None;
    if let Some(tesseract) = tesseract_for(language) {
        let result = match prepared_for_ocr(image, None) {
            Ok((prepared, dpi)) => {
                let result = run_tesseract_words(&tesseract, &prepared, language, dpi);
                cleanup_temporary(&prepared);
                result
            }
            Err(_) => run_tesseract_words(&tesseract, image, language, 300),
        };
        match result {
            Ok(words) => return Ok(words),
            Err(error) => tesseract_error = Some(error),
        }
    }
    let windows = match prepared_for_ocr(image, windows_limit()) {
        Ok((prepared, _)) => {
            let result = windows_ocr_words(&prepared, language);
            cleanup_temporary(&prepared);
            result
        }
        Err(_) => windows_ocr_words(image, language),
    };
    match (windows, tesseract_error) {
        (Ok(words), _) => Ok(words),
        (Err(error), Some(previous)) => Err(error.context(crate::t!("Tesseract also failed: {error}", error = format!("{previous:#}")))),
        (Err(error), None) => Err(error),
    }
}

pub fn ocr(image: &Path, language: OcrLanguage) -> Result<(String, String)> {
    ocr_page(image, language, None)
}

/// Moteur réellement utilisé pour la langue choisie.
pub fn ocr_status(language: OcrLanguage) -> String {
    match tesseract_for(language) {
        Some(tesseract) => tesseract.origin.to_string(),
        None if has_fallback_ocr() => crate::t!("Windows OCR (fallback, less accurate)").into(),
        None => crate::t!("none (Tesseract to install)").into(),
    }
}

pub fn export_filename(title: &str) -> String {
    let value = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect::<String>();
    format!("{}.pdf", value.trim_matches('_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_utf8_with_bom() {
        let folder = tempfile::tempdir().unwrap();
        let path = script_file(
            "encodage-test.ps1",
            "# été à côté ça\n",
        ).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"\xEF\xBB\xBF"));
        let script = std::str::from_utf8(&bytes[3..]).unwrap();
        assert!(script.contains("[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\n$OutputEncoding = [System.Text.Encoding]::UTF8\n"));
        assert!(script.contains("été à côté ça"));
        // Cleanup only touches our generated test script, never the source folder.
        let _ = std::fs::remove_file(path);
        drop(folder);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn powershell_errors_keep_their_accents() {
        let script = script_file(
            "erreurs-accents-test.ps1",
            "Write-Output 'été à côté ça'\nthrow 'système indisponible : été à côté ça'\n",
        ).unwrap();
        let output = powershell(script.to_string_lossy().as_ref()).unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stdout).contains("été à côté ça"));
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains("système indisponible"), "{error}");
        assert!(error.contains("été à côté ça"), "{error}");
        let _ = std::fs::remove_file(script);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn windows_ocr_keeps_french_accents() {
        // OCR Windows réel : dépend des langues installées et du binaire papier.exe
        // déjà compilé ; vérifié sur le PC de développement, pas sur GitHub Actions.
        if std::env::var_os("GITHUB_ACTIONS").is_some() {
            eprintln!("Test ignoré sur GitHub Actions.");
            return;
        }
        let folder = tempfile::tempdir().unwrap();
        let image = folder.path().join("accents.png");
        let script = script_file(
            "image-accents-test.ps1",
            r#"
param([string]$Path)
$ErrorActionPreference = 'Stop'
try {
Add-Type -AssemblyName System.Drawing
$bitmap = New-Object System.Drawing.Bitmap 1600,300
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.Clear([System.Drawing.Color]::White)
$font = New-Object System.Drawing.Font('Arial',64)
$brush = [System.Drawing.Brushes]::Black
$graphics.DrawString('été à côté ça', $font, $brush, 40, 60)
$bitmap.Save($Path, [System.Drawing.Imaging.ImageFormat]::Png)
$brush.Dispose()
$font.Dispose()
$graphics.Dispose()
$bitmap.Dispose()
} catch { Write-Error ('Dessin : ' + $_.Exception.Message); exit 1 }
"#,
        ).unwrap();
        let output = powershell_command()
            .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .arg("-Path")
            .arg(folder.path().canonicalize().unwrap().to_string_lossy()
                .strip_prefix(r"\\?\").unwrap().to_owned() + "\\accents.png")
            .output()
            .unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let text = windows_ocr(&image, OcrLanguage::French).unwrap();
        println!("OCR accents : {text}");
        let normalized = text.to_lowercase();
        for word in ["été", "à", "côté", "ça"] {
            assert!(normalized.contains(word), "Mot absent : {word} ; OCR : {text}");
        }
        let _ = std::fs::remove_file(script);
        // L'API OCR Windows peut relâcher sa section mappée juste après son retour.
        for _ in 0..40 {
            match std::fs::remove_file(&image) {
                Ok(()) => break,
                Err(error) if error.raw_os_error() == Some(1224) => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                Err(error) => panic!("Nettoyage de l’image OCR : {error}"),
            }
        }
        let _ = std::fs::remove_dir(folder.path());
        std::mem::forget(folder);
        let folder = tempfile::tempdir().unwrap();
        let source = folder.path().join("large.png");
        image::RgbImage::new(300, 120).save(&source).unwrap();
        let before = std::fs::read(&source).unwrap();
        let resized = resized_for_ocr(&source, 100).unwrap();
        assert_eq!((resized.width(), resized.height()), (100, 40));
        assert!(source.exists());
        assert_eq!(std::fs::read(source).unwrap(), before);
    }
}

// ------------------------------------------------------------------ écrans

/// Coin de la zone utile de l'écran où se trouve la souris, en points : Papier s'y
/// ouvre (puis s'agrandit) au lieu de l'écran choisi par Windows.
#[cfg(windows)]
pub fn cursor_monitor_origin() -> Option<(f32, f32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    unsafe {
        let mut point = POINT::default();
        GetCursorPos(&mut point).ok()?;
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        // La position initiale est convertie par la mise à l'échelle du système.
        let scale = (GetDpiForSystem().max(96) as f32) / 96.0;
        let work = info.rcWork;
        Some(((work.left + 40) as f32 / scale, (work.top + 40) as f32 / scale))
    }
}

#[cfg(not(windows))]
pub fn cursor_monitor_origin() -> Option<(f32, f32)> {
    None
}

/// Coin en bas à droite de la zone utile de l'écran principal, en points.
#[cfg(windows)]
pub fn work_area_corner() -> Option<(f32, f32)> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::HiDpi::GetDpiForSystem;
    unsafe {
        let monitor = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let scale = (GetDpiForSystem().max(96) as f32) / 96.0;
        Some((info.rcWork.right as f32 / scale, info.rcWork.bottom as f32 / scale))
    }
}

#[cfg(not(windows))]
pub fn work_area_corner() -> Option<(f32, f32)> {
    None
}

/// Ramène au premier plan la fenêtre d'un autre programme, même réduite.
pub fn bring_window_forward(window: isize) -> bool {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow, SetForegroundWindow, ShowWindowAsync, SW_RESTORE};
        let hwnd = HWND(window as *mut core::ffi::c_void);
        if !IsWindow(Some(hwnd)).as_bool() {
            return false;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
        true
    }
    #[cfg(not(windows))]
    {
        let _ = window;
        false
    }
}

/// Temps écoulé depuis la création de ce programme par Windows : au début de
/// `main`, c'est son chargement (contrôle de l'antivirus compris).
#[cfg(windows)]
pub fn process_age() -> Option<std::time::Duration> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut created, mut exited, mut kernel, mut user) =
        (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user).ok()? };
    // Dixièmes de microseconde depuis 1601.
    let ticks = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    let since_1970 = std::time::Duration::from_nanos(ticks.checked_sub(116_444_736_000_000_000)?.checked_mul(100)?);
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH + since_1970).ok()
}

#[cfg(not(windows))]
pub fn process_age() -> Option<std::time::Duration> {
    None
}

/// Autorise une autre fenêtre (Papier déjà ouvert) à passer au premier plan :
/// Windows le réserve au programme que l'utilisateur vient de cliquer.
pub fn let_others_come_forward() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
}

/// État de la fenêtre pour le suivi d'écran : (écran, agrandie, réduite).
#[cfg(windows)]
pub fn window_monitor_state(hwnd: isize) -> (isize, bool, bool) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsZoomed};
    unsafe {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        (monitor.0 as isize, IsZoomed(hwnd).as_bool(), IsIconic(hwnd).as_bool())
    }
}

/// Rend le clavier à la fenêtre quand elle est active sans en avoir le focus.
///
/// Lancée par l'installeur (fin d'installation ou relance après une mise à
/// jour), la fenêtre peut devenir active sans recevoir le focus clavier :
/// Windows envoie alors chaque touche comme une touche « système » (comme avec
/// Alt) et répond par un bip. On redonne le focus à la fenêtre dans ce cas.
#[cfg(windows)]
pub fn ensure_keyboard_focus(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, GetFocus, SetFocus};
    unsafe {
        let hwnd = HWND(hwnd as *mut core::ffi::c_void);
        if GetActiveWindow() == hwnd && GetFocus().0.is_null() {
            let _ = SetFocus(Some(hwnd));
        }
    }
}

/// Bouton gauche de la souris enfoncé (déplacement de fenêtre en cours) ?
#[cfg(windows)]
pub fn left_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 }
}

// ---------------------------------------------------------------------------
// Orientation des pages (page à l'envers ou couchée)
// ---------------------------------------------------------------------------

/// Redressement automatique au scan et à l'import (Préférences › OCR).
static AUTO_ORIENTATION: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);
/// Téléchargement de osd.traineddata déjà tenté pendant cette session.
static OSD_DOWNLOAD_TRIED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Sous ce seuil de confiance de Tesseract, la page n'est pas tournée.
const OSD_MIN_CONFIDENCE: f32 = 2.0;
/// Fichier officiel de détection d'orientation (projet Tesseract, ~10 Mo).
const OSD_URL: &str = "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/main/osd.traineddata";

pub fn set_auto_orientation(enabled: bool) {
    AUTO_ORIENTATION.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

pub fn auto_orientation() -> bool {
    AUTO_ORIENTATION.load(std::sync::atomic::Ordering::Relaxed)
}

/// Dossier où Papier range sa propre copie de osd.traineddata, hors de la base.
fn osd_folder() -> Option<PathBuf> {
    dirs::data_local_dir().map(|folder| folder.join("Papier").join("osd"))
}

/// Tesseract et dossier de langues à utiliser pour la détection d'orientation :
/// un Tesseract qui possède déjà « osd », sinon le fichier téléchargé par Papier.
fn osd_engine() -> Option<(Tesseract, Option<PathBuf>)> {
    let candidates = tesseract_candidates();
    if let Some(found) = candidates.iter().find(|candidate| candidate.languages.iter().any(|code| code == "osd")) {
        return Some((found.clone(), found.tessdata.clone()));
    }
    let folder = osd_folder()?;
    if folder.join("osd.traineddata").is_file() {
        return candidates.first().map(|first| (first.clone(), Some(folder)));
    }
    None
}

/// Comment l'orientation est détectée sur ce PC (affiché dans les Préférences).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OrientationMethod {
    /// Détection de Tesseract (OSD) : pages à l'envers et couchées.
    Tesseract,
    /// Sans OSD : comparaison du texte reconnu à l'endroit et à l'envers (pages à l'envers seulement).
    Text,
    /// Aucun moteur de reconnaissance.
    None,
}

pub fn orientation_method() -> OrientationMethod {
    if osd_engine().is_some() {
        OrientationMethod::Tesseract
    } else if !tesseract_candidates().is_empty() || has_fallback_ocr() {
        OrientationMethod::Text
    } else {
        OrientationMethod::None
    }
}

/// Télécharge osd.traineddata (une seule tentative par session) quand un
/// Tesseract est présent sans ce fichier. Sans réseau, Papier garde la méthode
/// de secours (comparaison du texte).
pub fn ensure_osd() {
    if cfg!(test) || osd_engine().is_some() || tesseract_candidates().is_empty() {
        return;
    }
    if OSD_DOWNLOAD_TRIED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let result = download_osd();
    if let Err(error) = &result {
        crate::report::background("osd.traineddata download", &error);
    }
    *OSD_ERROR.write().unwrap_or_else(|e| e.into_inner()) = result.err().map(|error| format!("{error:#}"));
}

/// Erreur du dernier téléchargement de osd.traineddata (affichée dans les Préférences).
static OSD_ERROR: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub fn osd_download_error() -> Option<String> {
    OSD_ERROR.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Nouvel essai de téléchargement (bouton des Préférences), hors du fil de l'interface.
pub fn retry_osd_download() {
    OSD_DOWNLOAD_TRIED.store(false, std::sync::atomic::Ordering::Relaxed);
    ensure_osd();
}

fn download_osd() -> Result<()> {
    let folder = osd_folder().context("dossier local introuvable")?;
    std::fs::create_dir_all(&folder)?;
    let bytes = reqwest::blocking::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .user_agent(concat!("Papier/", env!("CARGO_PKG_VERSION")))
        .build()?
        .get(OSD_URL)
        .send()?
        .error_for_status()?
        .bytes()?;
    if bytes.len() < 1_000_000 {
        bail!("fichier trop petit ({} octets)", bytes.len());
    }
    let temporary = folder.join("osd.traineddata.part");
    std::fs::write(&temporary, &bytes)?;
    std::fs::rename(&temporary, folder.join("osd.traineddata"))?;
    Ok(())
}

/// Lit la sortie de `tesseract … --psm 0` : (rotation à appliquer, confiance).
/// « Rotate: 90 » = tourner de 90° dans le sens des aiguilles d'une montre,
/// comme le bouton « Tourner à droite » (`Page::rotation`).
pub fn parse_osd(output: &str) -> Option<(i32, f32)> {
    let value = |key: &str| {
        output
            .lines()
            .find_map(|line| line.trim().strip_prefix(key))
            .map(|rest| rest.trim().trim_start_matches(':').trim().to_string())
    };
    let rotation = value("Rotate")?.parse::<i32>().ok()?.rem_euclid(360);
    let confidence = value("Orientation confidence")?.parse::<f32>().ok()?;
    matches!(rotation, 0 | 90 | 180 | 270).then_some((rotation, confidence))
}

/// Rotation (0, 90, 180 ou 270) qui redresse l'image, d'après Tesseract (OSD).
/// `None` : détection indisponible, page sans assez de texte ou résultat incertain.
pub fn detect_rotation(image: &Path) -> Option<i32> {
    let (tesseract, tessdata) = osd_engine()?;
    // Une image réduite suffit et va plus vite.
    let (prepared, dpi) = prepared_for_ocr(image, Some(2400)).ok()?;
    let mut command = hidden_command(&tesseract.program);
    if let Some(folder) = &tessdata {
        command.arg("--tessdata-dir").arg(folder);
    }
    let output = command
        .arg(&prepared)
        .arg("stdout")
        .arg("-l")
        .arg("osd")
        .arg("--psm")
        .arg("0")
        .arg("--dpi")
        .arg(dpi.to_string())
        .output();
    cleanup_temporary(&prepared);
    let output = output.ok()?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push('\n');
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    let (rotation, confidence) = parse_osd(&text)?;
    (confidence >= OSD_MIN_CONFIDENCE).then_some(rotation)
}

/// Copie temporaire de l'image tournée de `rotation` degrés (sens horaire).
fn turned_copy(image: &Path, rotation: i32) -> Result<PathBuf> {
    let source = image::open(image)
        .with_context(|| crate::t!("Could not decode the OCR image: {file}", file = image.display()))?;
    let turned = match rotation.rem_euclid(360) {
        90 => source.rotate90(),
        180 => source.rotate180(),
        270 => source.rotate270(),
        _ => source,
    };
    let temporary = std::env::temp_dir().join(format!("papier-ocr-turned-{}.png", uuid::Uuid::new_v4()));
    turned.save(&temporary).context(crate::t!("Could not prepare the copy for OCR"))?;
    Ok(temporary)
}

/// OCR de la page telle qu'affichée, c'est-à-dire tournée de `rotation`.
fn ocr_page_turned(image: &Path, rotation: i32, language: OcrLanguage, windows_limit: Option<u32>) -> Result<(String, String)> {
    if rotation.rem_euclid(360) == 0 {
        return ocr_page(image, language, windows_limit);
    }
    let turned = turned_copy(image, rotation)?;
    let result = ocr_page(&turned, language, windows_limit);
    cleanup_temporary(&turned);
    result
}

/// OCR d'une page tournée de `rotation` degrés (rotation choisie dans Papier).
pub fn ocr_turned(image: &Path, rotation: i32, language: OcrLanguage) -> Result<(String, String)> {
    ocr_page_turned(image, rotation, language, None)
}

pub fn ocr_turned_with_limit(image: &Path, rotation: i32, language: OcrLanguage, max_dimension: u32) -> Result<(String, String)> {
    ocr_page_turned(image, rotation, language, Some(max_dimension))
}

/// Positions des mots d'une page tournée de `rotation` : la reconnaissance se
/// fait sur la page redressée, les positions sont rendues dans l'image d'origine.
pub fn ocr_words_turned(image: &Path, rotation: i32, language: OcrLanguage) -> Result<Vec<crate::words::WordBox>> {
    if rotation.rem_euclid(360) == 0 {
        return ocr_words(image, language);
    }
    let turned = turned_copy(image, rotation)?;
    let result = ocr_words(&turned, language);
    cleanup_temporary(&turned);
    Ok(result?.iter().map(|word| crate::words::unturned(word, rotation)).collect())
}

/// OCR d'une nouvelle page (scan, import) en la redressant si besoin.
/// Renvoie (texte, moteur, rotation à enregistrer dans la page).
///
/// Une rotation n'est gardée que si la lecture de la page tournée la confirme
/// (`orientation::confirms`) : la détection de Tesseract se trompe parfois sur
/// les pages avec peu de texte ou beaucoup d'images. Sans OSD, une page dont
/// le texte ne ressemble à rien est relue à l'envers.
pub fn ocr_upright(image: &Path, language: OcrLanguage) -> Result<(String, String, i32)> {
    if !auto_orientation() {
        return ocr(image, language).map(|(text, engine)| (text, engine, 0));
    }
    ensure_osd();
    let candidate = if osd_engine().is_some() { detect_rotation(image) } else { None };
    let (text, engine) = ocr(image, language)?;
    let rotation = match candidate {
        Some(rotation) if rotation != 0 => rotation,
        Some(_) => return Ok((text, engine, 0)),
        // Sans OSD : seul le retournement est cherché, et seulement si le texte lu est mauvais.
        None if osd_engine().is_none() && !crate::orientation::looks_upright(&text) => 180,
        None => return Ok((text, engine, 0)),
    };
    match ocr_turned(image, rotation, language) {
        Ok((turned, turned_engine)) if crate::orientation::confirms(rotation, &turned, &text) => {
            Ok((turned, turned_engine, rotation))
        }
        _ => Ok((text, engine, 0)),
    }
}

/// Rotation qui redresse une page dont le texte est déjà connu (PDF avec texte,
/// vérification de la base). Le texte connu ne sert qu'à éviter du travail :
/// la décision se prend toujours sur deux lectures fraîches de l'image
/// (telle quelle et tournée), comme `ocr_upright`.
pub fn upright_rotation(image: &Path, known_text: &str, language: OcrLanguage) -> Option<i32> {
    ensure_osd();
    let osd = osd_engine().is_some();
    let rotation = if osd {
        match detect_rotation(image) {
            Some(0) | None => return Some(0),
            Some(rotation) => rotation,
        }
    } else {
        if crate::orientation::looks_upright(known_text) {
            return Some(0);
        }
        180
    };
    let (text, _) = ocr(image, language).ok()?;
    if !osd && crate::orientation::looks_upright(&text) {
        return Some(0);
    }
    let (turned, _) = ocr_turned(image, rotation, language).ok()?;
    Some(if crate::orientation::confirms(rotation, &turned, &text) { rotation } else { 0 })
}
