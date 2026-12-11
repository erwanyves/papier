# Papier

Desktop application for filing scanned documents (Windows, macOS, Linux). Built with Rust, eframe/egui and SQLite: documents, images and recognized text stay on the computer.

The interface is available in English, French, German, Spanish and Italian (see [Languages](#languages)).

What changed in each version: [CHANGELOG.md](CHANGELOG.md).

## Install

Download the installer for your system from the repository's **Releases** page:

| System | File | Note |
|---|---|---|
| Windows | `-setup.exe` | Unsigned application: SmartScreen asks for “More info → Run anyway”. |
| macOS (Apple Silicon) | `.dmg` | Unsigned application: on first launch, right-click → Open, or System Settings → Privacy & Security → Open Anyway. |
| Linux | `.deb` (Debian, Ubuntu…) or `.AppImage` | AppImage: `chmod +x Papier*.AppImage`, then run it. |

### Depending on the system

- **Windows**: direct scanning (WinRT/WIA), an “Open the Windows Scan app” button and built-in Windows OCR.
- **macOS / Linux**: scan with the system tool (Image Capture, Simple Scan…), then drag the files into Papier. OCR needs Tesseract (`brew install tesseract tesseract-lang` or `sudo apt install tesseract-ocr tesseract-ocr-fra`).
- **LibreOffice** is optional everywhere: it improves the import of office documents; a built-in fallback exists without it.

## Languages

Papier follows the system language when it is English, French, German, Spanish or Italian, and falls back to English otherwise. The language can be chosen in Preferences → Language, or forced for one run with the `PAPIER_LANG` environment variable (for example `PAPIER_LANG=de`).

English is the reference language. Every text shown to the user is written in English in the code with the `t!` macro, and translated in `src/i18n/translations.txt`:

```rust
ui.button(t!("Export native format"));                                    // fixed text
t!("{count} document(s) imported · {done} page(s) recognized.", count = n, done = pages) // text with values
```

```text
en: {count} document(s) imported · {done} page(s) recognized.
fr: {count} document(s) importé(s) · {done} page(s) reconnue(s).
de: {count} Dokument(e) importiert · {done} Seite(n) erkannt.
es: {count} documento(s) importado(s) · {done} página(s) reconocida(s).
it: {count} documento/i importato/i · {done} pagina/e riconosciuta/e.
```

`cargo test i18n` checks that every `t!` text has a block with all five languages (in the order en, fr, de, es, it), that the `{names}` are the same in every language, and that no entry is left unused. Developer diagnostics (console output, internal logs) and folder names on disk are not translated.

The version history shown in the “?” window comes from `historique.txt`: one line per version, newest first, with the label in each language separated by tabs:

```text
0.9.0<TAB>en: …<TAB>fr: …<TAB>de: …<TAB>es: …<TAB>it: …
```

A line without language prefixes is shown as is in every language.

## Publish a version

Once only: `premiere-publication.bat` (creates the GitHub repository and stores the signing key there).

Then, for each version:

```cmd
publier.bat 0.2.0 "What changes"
```

The script sets the version in `Cargo.toml`, adds the line to `historique.txt`, runs the tests, then pushes the code and the tag. If `historique.txt` already holds a translated line for that version, it is kept as is. GitHub Actions builds the signed installers for the three systems and publishes the Release with `latest.json`.

`CHANGELOG.md` is generated from `historique.txt` (English labels) at each publication, by `publier.bat` and by “Publier Papier”: do not edit it by hand. The Release text on GitHub is the same English label; the `Release notes` workflow copies the labels into the notes of the Releases already published whenever `historique.txt` changes on `main`.

## Updates

At startup, Papier reads `latest.json` in the latest Release and offers the new version (Install · Later · Skip this version). Every installer is signed with the project's private key; Papier checks the signature with the public key `assets/papier.key.pub` before installing. On Windows the installer starts and Papier closes; on macOS and as an AppImage the application is replaced and then restarted by the user; a `.deb` package opens the download page. The check can be turned off in Preferences.

## Run

```cmd
cargo run --release
```

## Tests and screenshot

```cmd
cargo test
cargo run --release -- --self-test
cargo run --release -- --screenshot .\shots\final.png
cargo test --test scan_ui
cargo run --release -- --scan-test
```

Unit tests always run in French, whatever the system language, because many of them check French texts.

`cargo test --test scan_ui` opens the scanner window automatically, detects the Windows devices and checks that no panic occurs, without starting a scan and without touching your documents. `--scan-test` attempts a real acquisition on the first scanner, then creates the document with OCR.

The self-test uses only a temporary folder. It checks Windows recognition on a sample image, the detection of WinRT and WIA scanners, and the import, export and reopening of a two-page PDF.

## Features

### Import and scan

- Import several PDFs or images, or drag them into the window; each file becomes a document. A progress bar follows the imports in progress.
- Word, ODT and RTF documents are imported too.
- Add pages to the open document from the “Actions” menu.
- “Open the Windows Scan app” button: Microsoft's Scan app saves the file, which you then drag into Papier.
- Scan from a flatbed or feeder with the WinRT API `Windows.Devices.Scanners`, with WIA Automation as a fallback.
- OCR in French, English or both: Tesseract when it is installed (detected and checked in Preferences), otherwise Windows OCR.
- Re-reading of the text of Paperwork documents, of the displayed document or of the whole database: page-by-page progress, cancel without loss, and replacement only if the new text holds more alphanumeric characters.
- Images too large for `OcrEngine.MaxImageDimension` are reduced in a temporary copy; the saved pages and the Paperwork originals stay intact.

### Keep the originals

- Each imported file is copied unchanged into the document's folder (`pages\<id>\originaux`): the source files can then be deleted.
- “Export native format” (top bar and “Actions” menu) gives back the original files; without an original (scanned document), it exports the page images. The button is greyed out when the originals are all PDFs.

### Organize

- Colored tags, grouping by month, thumbnails and navigation between pages.
- Collections: “Collections” tab of the left panel, right-click a document to add or remove it, “Limited to: …” banner to see only one collection. An import made while a collection is active is added to it.
- Multiple selection of documents (Ctrl+click, Shift+click, Esc to cancel) to add tags or a collection, delete, or merge.
- Merge documents: right-click a selection → “Merge the N documents…”. The order is set by dragging in the confirmation window; the first document keeps its title and date and receives the pages of the others, their originals, and all their tags and collections.
- Tooltip when hovering a document: full title and tags.

### Search

- Multi-word search in titles, tags and recognized texts. In the bar: words combined with AND, `OR` (or `OU`), `"exact phrase"`, `#tag`, `@collection`, `-exclude` and parentheses.
- Found words are highlighted in the page and the thumbnails.
- “Advanced search…” opens a floating window (all tags or at least one, keywords with AND or OR, words to exclude); the document list keeps its full height.
- “Filter” checkbox above the page thumbnails: shows only the pages found by the search.

### Pages and export

- Rotation, non-destructive cropping, page deletion (also by right-click) and title editing.
- Move pages by dragging them vertically in the pages column.
- Dragging a page or a document out of Papier (to the Explorer, an email…) drops it as a PDF.
- PDF export, with invisible, selectable OCR text in the PDFs produced.

### Keyboard

- Up/down arrows to go from one document to another, left/right arrows and Page Up/Page Down for pages, Tab to move from the documents column to the pages column.

### Reference location (NAS, external drive)

- A master copy of the database can be placed on a NAS or an external drive (Preferences). Papier always works on the local database and synchronizes as soon as the reference is reachable; the progress shows the files to copy and those moved to the reference's trash (`_corbeille`), which can be emptied from Preferences.
- Two PCs can share the same reference, one at a time: a marker shows which computer has Papier open. When opening on another computer, Papier offers “Open read-only”, “Open anyway” or “Quit”; a banner then offers to “Reopen normally”.
- If the reference is more recent, Papier retrieves it when opening (the previous local database is kept aside). When closing, the latest changes are sent, with a “Close without waiting” button.

### Miscellaneous

- Local preferences, help, and initial sample documents that can be replaced.

## Storage

The data folder (`%LOCALAPPDATA%\Papier` on Windows, `~/Library/Application Support/Papier` on macOS, `~/.local/share/Papier` on Linux) holds `papier.db`, `pages\` (page images and imported originals), `preferences.json`, and `crash.log` if a panic occurs. The first launch creates three sample documents if there is no document.

## Known limitations

- Acquisition uses WinRT first; TWAIN-only scanners are not supported. Only the formats, color and resolution declared compatible are configured; no area, brightness or optional property is sent.
- On the EPSON Perfection V200, WinRT detects the flatbed and accepts a 300 dpi color bitmap configuration. Acquisition uses the PowerShell `AsTask` bridge, like OCR, and PowerShell stays hidden (`CREATE_NO_WINDOW`). After a test was stopped, the Windows service currently keeps returning `0x80210006` (“device busy”) from `FromIdAsync`, before an image is created. Restarting the service or stopping its process is refused without administrator rights, so a real page and its document are not yet validated. The scanner must be released (restart the Windows Image Acquisition service or Windows), then run `--scan-test` again.
- The quality of Windows OCR depends on the page and on the installed language packs; recognition errors remain possible.
- Cropping is set with margin percentages in this first version.
- No visual original was provided: the interface is an original creation, functionally inspired by Paperwork/OpenPaper.
