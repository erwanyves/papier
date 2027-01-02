<p align="center">
  <img src="assets/papier-512.png" alt="Papier" width="200">
</p>

<h1 align="center">Papier</h1>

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
- SVG drawings (`.svg`, `.svgz`) become one page; text stored as text in the drawing is searchable without OCR.
- Add pages to the open document from the “Actions” menu.
- “Open the Windows Scan app” button: Microsoft's Scan app saves the file, which you then drag into Papier.
- Scan from a flatbed or feeder with the WinRT API `Windows.Devices.Scanners`, with WIA Automation as a fallback (when no WinRT scanner is found, or when the WinRT scan fails).
- OCR in French, English or both: Tesseract when it is installed (detected and checked in Preferences), otherwise Windows OCR.
- Re-reading of the text of Paperwork documents, of the displayed document or of the whole database: page-by-page progress, cancel without loss, and replacement only if the new text holds more alphanumeric characters.
- Images too large for `OcrEngine.MaxImageDimension` are reduced in a temporary copy; the saved pages and the Paperwork originals stay intact.
- Pages upside down or on their side are detected (Tesseract) and straightened before the text is recognized, when scanning and importing. For pages already in the database: Actions › Straighten the pages, or Preferences › OCR › Check the direction of all pages, with a before/after preview.
- A file already imported (same content, even renamed or moved) is spotted before import: open the existing document, import only the new files, or import anyway.

### Keep the originals

- Each imported file is copied unchanged into the document's folder (`pages\<id>\originaux`): the source files can then be deleted.
- “Export native format” (top bar and “Actions” menu) gives back the original files; without an original (scanned document), it exports the page images. The button is greyed out when the originals are all PDFs.

### Organize

- Colored tags, grouping by month, thumbnails and navigation between pages.
- Collections: “Collections” tab of the left panel, right-click a document to add or remove it, “Limited to: …” banner to see only one collection. An import made while a collection is active is added to it.
- Print: the “Print” button at the top right (Ctrl+P, or Cmd+P on macOS) prints the displayed document, with its rotations and crops. Windows shows its usual print window; on macOS and Linux, Papier asks for the printer, pages, copies and both sides, and hands the job to CUPS.
- Trash: a deleted document stays 30 days in the trash with its pages, original files, tags and collections. “· trash: N” under MY DOCUMENTS opens it, to restore a document, delete it permanently or empty the trash. Deleting a single page and merging documents are final.
- Multiple selection of documents (Ctrl+click, Shift+click, Esc to cancel) to add tags or a collection, delete, or merge.
- Merge documents: right-click a selection → “Merge the N documents…”. The order is set by dragging in the confirmation window; the first document keeps its title and date and receives the pages of the others, their originals, and all their tags and collections.
- Tooltip when hovering a document: full title and tags.
- Tag suggestions after an import, a scan or a text recognition: from your own rules (“if the text contains EDF → Energy”, Tags › Tagging rules) and from similar documents already tagged. One click adds them; nothing is added without you unless a rule is set to “Add without asking”.
- “To file” view: “· to file: N” under MY DOCUMENTS shows the documents with no tag and no collection.
- Right-click a tag or a collection (left panel, document header or choice window) to rename it, convert it or delete it; the confirmation says how many documents are affected. The documents and their files are always kept.
- Conversion of a tag into a collection and back, with a preview.

### Dates, deadlines and retention

- Document date: the date written on the document is found in the text and can be changed by clicking it; it is used to sort the list and by the date search.
- Deadlines and reminders: a document can have a deadline (end of warranty, renewal, ID card expiry) with a label and a reminder delay; Papier suggests the one written in the text. “· deadlines: N” lists them, nearest first, and a banner at launch shows those coming up. Optionally (Preferences › Deadline reminders), a small window also shows them when you open your session, without starting Papier itself; it shows nothing when there is nothing to report.
- Retention periods per tag (Manage tags › Edit), e.g. “Taxes: keep 3 years” or “Insurance: keep 2 years after the deadline”, with usual periods proposed for common tags. “· to discard: N” opens the documents past their period, to review one by one (delete after confirmation, keep, or open). Nothing is ever deleted automatically.

### Duplicates

- Preferences › Duplicates looks through the whole database for documents that are probably the same paper (scanned twice, or received as a PDF then scanned), comparing text, numbers, date, page count and the look of the first page. Each pair is shown side by side: delete one after confirmation, keep both, or decide later.
- The same check runs after each import or scan, on the new document only (can be turned off).

### Changed originals

- Papier remembers where each imported file came from. If that file still exists and has changed, a banner proposes to update the document: the pages of that file are replaced in place, the title, tags, collections and other pages stay. The new version can also be imported separately or ignored. The original file is only read, never modified.

### Search

- Search in titles, tags, collections and recognized texts, fast even with thousands of documents, ignoring accents (“electricite” finds “électricité”). In the bar: words combined with AND, `OR` (or `OU`), `"exact phrase"`, `#tag`, `@collection`, `-exclude`, parentheses, `date:2024`, `deadline:2027` and `discard:`.
- A tag or collection name typed as plain words is recognized and shown under the search bar: one click shows only its documents.
- Date field under the search (from … to …; dd/mm/yy, mm/yy or yy). With a search active, the side lists only show the tags and collections that contain the documents found, with their counts.
- Found words are highlighted in the page and the thumbnails.
- “Advanced search…” opens a window the height of Papier's window: click a tag to keep only the documents that have it, click its × to leave them out; words work the same way; a collection, an issuer, an amount range, date shortcuts (this year, last year, last 12 months), and choices that would find no document are greyed out. The button shows the number of documents found.
- Saved searches: “☆ Save…” under the search, or “Save the search…” in the advanced search, keeps the words, tags, collection and dates under a name. The “Searches” tab lists them with their number of documents: one click applies a search, right-click to export, modify, rename, replace or delete it. New documents that match appear in it.
- “Filter” checkbox above the page thumbnails: shows only the pages found by the search.

### Pages and export

- Rotation, non-destructive cropping, page deletion (also by right-click) and title editing.
- Move pages by dragging them vertically in the pages column.
- Dragging a page or a document out of Papier (to the Explorer, an email…) drops it as a PDF.
- PDF export, with invisible, selectable OCR text in the PDFs produced (accents kept).
- Export several documents at once, for a notary or an insurer: a selection, a collection or a saved search (right-click › Export…) becomes a single PDF with a bookmark per document, a zip with one PDF per document, or a zip of the original files, with an optional table of contents.

### Keyboard

- Up/down arrows to go from one document to another, left/right arrows and Page Up/Page Down for pages, Tab to move from the documents column to the pages column.

### Reference location (NAS, external drive)

- A master copy of the database can be placed on a NAS or an external drive (Preferences). Papier always works on the local database and synchronizes as soon as the reference is reachable; the progress shows the files to copy and those moved to the reference's trash (`_corbeille`), which can be emptied from Preferences.
- Two PCs can share the same reference, one at a time: a marker shows which computer has Papier open. When opening on another computer, Papier offers “Open read-only”, “Open anyway” or “Quit”; a banner then offers to “Reopen normally”.
- If the reference is more recent, Papier retrieves it when opening (the previous local database is kept aside). When closing, the latest changes are sent, with a “Close without waiting” button.
- Once a day, Papier checks the reference (sound database, no missing page) and makes a dated zip of the database in its `_sauvegardes` folder: the 10 most recent are kept, plus one per month for a year (Preferences › Reference location, “Back up and check now”).
- Backup on a NAS: a second copy, in addition to the reference location. Enter the address, shared folder, user name and password once in Preferences; Papier then opens the connection by itself, sends the changes, and makes the same dated zips. The password is kept by the system (Windows Credential Manager, macOS Keychain, or the Linux desktop keyring), never in Papier's files. After a refusal, Papier waits for you instead of retrying, so that the NAS does not block the PC. The copy can also replace the local database on a new PC. On Linux, the share is opened with GVfs: the packages `gvfs-backends` and `gvfs-fuse` and a keyring (GNOME Keyring or KWallet) are needed.
- Documents from the phone: the Papier app for Android drops photos and documents in `_envois-du-telephone`, next to the copy on the NAS, and never touches the database. Papier imports each complete send as one document (pages, text, original files), then moves it to the `_corbeille` of the NAS. Tags can be chosen on the phone, for a document being sent or for one already in Papier: the app leaves the request in the same folder, and Papier applies it and creates the new tags. “Papier on your phone” (Preferences or the ? window) shows two QR codes, one at a time: step 1 installs [the app](https://github.com/erwanyves/papier-android), step 2 is read live by the app and passes it the NAS settings, without the password.

### Miscellaneous

- Local preferences, help, and initial sample documents that can be replaced.

### Report a problem

- “Report a problem” (? window, error messages, Scan window, and at the next start after a crash) shows a report with the version, the system, the last errors and, for a scanner, each step and the Windows error code.
- Papier sends nothing by itself. Once you have read and edited the report, “Continue on GitHub” opens a prefilled issue in the browser (public, GitHub account needed); without an account, save the report to a file.
- Document titles, tags, collections, file names and paths are replaced with `[…]` before they reach the log.

## Storage

The data folder (`%LOCALAPPDATA%\Papier` on Windows, `~/Library/Application Support/Papier` on macOS, `~/.local/share/Papier` on Linux) holds `papier.db`, `pages\` (page images and imported originals), `preferences.json`, `errors.log` (the last errors, without the names of your documents) and `crash.log` if a panic occurs. The first launch creates three sample documents if there is no document.

## Known limitations

- Acquisition uses WinRT first; TWAIN-only scanners are not supported. Only the formats, color and resolution declared compatible are configured; no area, brightness or optional property is sent.
- On the EPSON Perfection V200, WinRT detects the flatbed and accepts a 300 dpi color bitmap configuration. Acquisition uses the PowerShell `AsTask` bridge, like OCR, and PowerShell stays hidden (`CREATE_NO_WINDOW`). After a test was stopped, the Windows service currently keeps returning `0x80210006` (“device busy”) from `FromIdAsync`, before an image is created. Restarting the service or stopping its process is refused without administrator rights, so a real page and its document are not yet validated. The scanner must be released (restart the Windows Image Acquisition service or Windows), then run `--scan-test` again.
- The quality of Windows OCR depends on the page and on the installed language packs; recognition errors remain possible.
- Cropping is set with margin percentages in this first version.
- No visual original was provided: the interface is an original creation, functionally inspired by Paperwork/OpenPaper.
