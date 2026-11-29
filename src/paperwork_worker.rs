use crate::model::OcrLanguage;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct RenderedPage {
    pub image: String,
    pub text: String,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PdfResult {
    pub pages: Vec<RenderedPage>,
    pub warning: Option<String>,
}

pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(90);

pub fn run_pdf(source: &Path, output: &Path, language: OcrLanguage) -> Result<()> {
    std::fs::create_dir_all(output).with_context(|| format!("Création du dossier temporaire {}", output.display()))?;
    let embedded = std::panic::catch_unwind(|| pdf_extract::extract_text(source))
        .unwrap_or_else(|_| Ok(String::new()))
        .unwrap_or_default();
    let embedded = embedded.split('\x0c').map(|text| text.trim().to_string()).collect::<Vec<_>>();
    std::fs::write(output.join("text.json"), serde_json::to_vec(&embedded)?)?;
    let supplied = std::fs::read(output.join("supplied.json")).ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
        .unwrap_or_default();
    let rasters = std::panic::catch_unwind(|| crate::pages::render_pdf_pages(source))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("Panic intercepté pendant le rendu PDF")));
    let mut rasters = match rasters {
        Ok(rasters) => rasters,
        Err(error) => {
            std::fs::write(output.join("warning.txt"), error.to_string())?;
            Vec::new()
        }
    };
    let mut warning = std::fs::read_to_string(output.join("warning.txt")).ok();
    if rasters.is_empty() {
        let fallback = fallback_image(output)?;
        let count = supplied.len().max(embedded.len()).max(1);
        for index in 0..count {
            rasters.push(crate::pages::RasterPage {
                image: image::open(&fallback)?,
                text: supplied.get(index).cloned().or_else(|| embedded.get(index).cloned()).unwrap_or_default(),
            });
        }
    }
    let mut pages = Vec::new();
    for (index, raster) in rasters.into_iter().enumerate() {
        let image = format!("page-{}.png", index + 1);
        let image_path = output.join(&image);
        raster.image.save(&image_path)?;
        let text = if let Some(text) = supplied.get(index).filter(|text| !text.trim().is_empty()) {
            text.clone()
        } else if let Some(text) = embedded.get(index).filter(|text| !text.trim().is_empty()) {
            text.clone()
        } else if !raster.text.trim().is_empty() {
            raster.text
        } else if crate::paperwork_import::OCR_DURING_IMPORT {
            let ocr = std::panic::catch_unwind(|| crate::platform::ocr(&image_path, language));
            match ocr {
                Ok(Ok((text, _))) => text,
                Ok(Err(error)) => {
                    warning = Some(format!("OCR page {} : {error}", index + 1));
                    String::new()
                }
                Err(_) => {
                    warning = Some(format!("OCR page {} : panic intercepté", index + 1));
                    String::new()
                }
            }
        } else {
            // Pas d'OCR pendant l'import : la relecture OCR s'en charge ensuite.
            String::new()
        };
        pages.push(RenderedPage { image, text });
        std::fs::write(output.join("result.json"), serde_json::to_vec(&PdfResult { pages: pages.clone(), warning: warning.clone() })?)?;
    }
    std::fs::write(output.join("result.json"), serde_json::to_vec(&PdfResult { pages, warning })?)?;
    Ok(())
}

pub fn run_ocr_page(image: &Path, output: &Path, language: OcrLanguage) -> Result<()> {
    std::fs::create_dir_all(output).with_context(|| format!("Création du dossier temporaire {}", output.display()))?;
    let text = std::panic::catch_unwind(|| crate::platform::ocr(image, language))
        .unwrap_or_else(|_| Err(anyhow::anyhow!("Panic intercepté pendant l’OCR")))?;
    std::fs::write(output.join("ocr.txt"), text.0)?;
    Ok(())
}

fn kill(child: &mut Child) {
    #[cfg(target_os = "windows")]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &child.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    let _ = child.kill();
    let _ = child.wait();
}

pub enum Outcome {
    Completed,
    Failed(String),
    TimedOut,
    Cancelled,
}

fn wait(
    mut child: Child,
    cancel: &AtomicBool,
    timeout: Duration,
) -> Outcome {
    let started = Instant::now();
    loop {
        if cancel.load(Ordering::Relaxed) {
            kill(&mut child);
            return Outcome::Cancelled;
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Outcome::Completed,
            Ok(Some(status)) => return Outcome::Failed(format!("Sous-processus terminé avec {status}")),
            Ok(None) => {}
            Err(error) => {
                kill(&mut child);
                return Outcome::Failed(format!("Surveillance du traitement : {error}"));
            }
        }
        if started.elapsed() >= timeout {
            kill(&mut child);
            return Outcome::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn supervise(child: Child, cancel: &AtomicBool, timeout: Duration) -> Outcome {
    wait(child, cancel, timeout)
}

fn command(mode: &str, source: &Path, output: &Path, language: OcrLanguage) -> Result<Child> {
    let executable = std::env::current_exe().context("Exécutable Papier introuvable")?;
    #[cfg(test)]
    let executable = if executable.to_string_lossy().contains("\\deps\\") {
        executable.parent().and_then(Path::parent).unwrap_or(&executable).join("papier.exe")
    } else {
        executable
    };
    let mut command = Command::new(executable);
    std::fs::create_dir_all(output).with_context(|| format!("Création du dossier temporaire {}", output.display()))?;
    let stderr = std::fs::File::create(output.join("stderr.txt"))?;
    command.env("RUST_BACKTRACE", "0");
    command
        .arg(mode)
        .arg(source)
        .arg(output)
        .arg(language.as_windows())
        .stdout(Stdio::null())
        .stderr(Stdio::from(stderr));
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command.spawn().context("Impossible de lancer le traitement PDF")
}

pub fn render_pdf(
    source: &Path,
    workspace: &Path,
    language: OcrLanguage,
    cancel: &AtomicBool,
    timeout: Duration,
) -> (Outcome, Option<PdfResult>) {
    // Ne pas vider l'espace de travail : l'appelant y a déposé supplied.json (texte Paperwork).
    let child = match command("--render-pdf", source, workspace, language) {
        Ok(child) => child,
        Err(error) => return (Outcome::Failed(error.to_string()), None),
    };
    let outcome = wait(child, cancel, timeout);
    let child_error = std::fs::read_to_string(workspace.join("error.txt")).ok()
        .or_else(|| std::fs::read_to_string(workspace.join("stderr.txt")).ok());
    let outcome = match (outcome, child_error) {
        (Outcome::Failed(status), Some(error)) if !error.trim().is_empty() => Outcome::Failed(format!("{status}\n{error}")),
        (outcome, _) => outcome,
    };
    let result = std::fs::read(workspace.join("result.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<PdfResult>(&bytes).ok());
    (outcome, result)
}

pub fn ocr_page(
    image: &Path,
    workspace: &Path,
    language: OcrLanguage,
    cancel: &AtomicBool,
    timeout: Duration,
) -> (Outcome, Option<String>) {
    let _ = std::fs::remove_dir_all(workspace);
    let child = match command("--ocr-page", image, workspace, language) {
        Ok(child) => child,
        Err(error) => return (Outcome::Failed(error.to_string()), None),
    };
    let outcome = wait(child, cancel, timeout);
    let text = std::fs::read_to_string(workspace.join("ocr.txt")).ok();
    let outcome = match outcome {
        Outcome::Failed(status) => {
            let detail = std::fs::read_to_string(workspace.join("error.txt")).ok()
                .or_else(|| std::fs::read_to_string(workspace.join("stderr.txt")).ok())
                .unwrap_or_default();
            Outcome::Failed(format!("{status}\n{detail}"))
        }
        outcome => outcome,
    };
    (outcome, text)
}

pub fn fallback_image(output: &Path) -> Result<PathBuf> {
    use image::{Rgb, RgbImage};
    std::fs::create_dir_all(output).with_context(|| format!("Création du dossier temporaire {}", output.display()))?;
    let path = output.join("vignette-pdf.png");
    let mut image = RgbImage::from_pixel(1000, 1400, Rgb([248, 249, 251]));
    for y in 120..1280 {
        for x in 100..900 {
            if x < 104 || x >= 896 || y < 124 || y >= 1276 {
                image.put_pixel(x, y, Rgb([110, 125, 148]));
            }
        }
    }
    for y in 260..820 {
        for x in 210..790 {
            if (y >= 260 && y < 360) || (y >= 470 && y < 482) || (y >= 540 && y < 552) || (y >= 610 && y < 622) {
                image.put_pixel(x, y, Rgb([171, 184, 202]));
            }
        }
    }
    image.save(&path)?;
    Ok(path)
}

pub fn page_number(path: &Path) -> u32 {
    path.file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .split('.')
        .nth(1)
        .unwrap_or("0")
        .parse::<u32>()
        .unwrap_or(0)
}

