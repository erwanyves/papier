# Changelog

All versions of Papier, newest first. Installers are on the [Releases](https://github.com/erwanyves/papier/releases) page.

<!-- Generated from historique.txt by "Publier Papier" (or publier.bat) at each release: do not edit by hand. -->

## [0.36.0](https://github.com/erwanyves/papier/releases/tag/v0.36.0) – 2027-01-02

Tags from the phone: with Papier for Android 0.2.2, choose the tags of a photo or a document before sending it, and add or remove tags on a document already in Papier. Papier applies these changes by itself when it is open, or the next time you open it, and creates the new tags.

## [0.35.0](https://github.com/erwanyves/papier/releases/tag/v0.35.0) – 2027-01-01

Documents from the phone: with the Papier app for Android (0.2.1), send a photo or a document to your NAS; Papier imports it by itself when it is open, or the next time you open it, reads its text, and suggests tags. Each send becomes one document, and the same send is never imported twice. “Papier on your phone” (Preferences, and the ? window) shows a code to scan to install the app, and another to give it the settings of your NAS, without the password.

## [0.34.1](https://github.com/erwanyves/papier/releases/tag/v0.34.1) – 2027-01-01

Startup: a small window now appears right away while Papier checks the reference location and the NAS, both at the same time, and opens on the local database if they have not answered after 10 seconds. Starting Papier while it is already open brings its window to the front instead of opening a second one.

## [0.34.0](https://github.com/erwanyves/papier/releases/tag/v0.34.0) – 2027-01-01

Reminders when the computer starts: if you turn it on (Preferences › Deadline reminders, or the Deadline window), a small window lists the deadlines coming up or passed when you open your session, without opening Papier. From there, open the document, be reminded in a week, or show all the deadlines. With nothing to report, nothing is shown, and nothing keeps running in the background.

## [0.33.0](https://github.com/erwanyves/papier/releases/tag/v0.33.0) – 2027-01-01

Report a problem: when something fails, Papier prepares a report that you read again before opening it as an issue on GitHub or saving it to a file (? window, error messages, Scan window, and after a crash). Nothing is sent by itself, and the names of your documents and files are hidden. Scanners: the document feeder is offered, and all its pages are scanned; if the modern Windows method fails, Papier tries the older one; clearer messages when the scanner is busy or needs attention.

## [0.32.0](https://github.com/erwanyves/papier/releases/tag/v0.32.0) – 2027-01-01

Document pages: each thumbnail now fills the whole width of its frame, and the frame takes the shape of the page (landscape pages no longer leave blank space). Very tall pages, such as receipts, show their top part.

## [0.31.0](https://github.com/erwanyves/papier/releases/tag/v0.31.0) – 2027-01-01

Search: a word typed without # or @ now also finds the documents of a collection with that name, as it already did for tags. When the words are the name of a tag or a collection, it appears under the search bar: click it to show only its documents.

## [0.30.0](https://github.com/erwanyves/papier/releases/tag/v0.30.0) – 2026-12-31

Collections: right-click a collection (left panel, top of the document or choice window) to rename or delete it, as for tags. Before deleting, Papier says how many documents are affected. Deleting a tag or a collection only removes its name: the documents and their files are always kept.

## [0.29.0](https://github.com/erwanyves/papier/releases/tag/v0.29.0) – 2026-12-30

Tags: right-click a tag (left panel, top of the document or tag window) to rename or delete it. Before deleting, Papier says how many documents will lose the tag; the documents are kept. Giving a tag the name of another one merges them, after a warning.

## [0.28.0](https://github.com/erwanyves/papier/releases/tag/v0.28.0) – 2026-12-29

Printing: a “Print” button at the top right (or Ctrl+P, Cmd+P on macOS) prints the displayed document with its rotations and crops. On Windows, the usual print window opens: printer, pages, copies, both sides… On macOS and Linux, Papier asks for the printer, the pages (all, the one shown, or a list such as 1-3, 5), the number of copies and both sides. Each page fills the sheet without being cut, and is turned if needed.

## [0.27.0](https://github.com/erwanyves/papier/releases/tag/v0.27.0) – 2026-12-28

Trash: deleting a document (from the list, the duplicates or “Can be discarded”) no longer erases it at once. It stays 30 days in the trash with its pages, original files, tags and collections. The “· trash” link under MY DOCUMENTS opens it: look at a document, restore it, delete it permanently, or empty the trash. After 30 days, documents are deleted permanently. Deleting a single page and merging documents remain final. Advanced search: new Issuer list and Amount boxes (from … to …), combined with tags, words, collection and dates.

## [0.26.0](https://github.com/erwanyves/papier/releases/tag/v0.26.0) – 2026-12-25

Backup on a NAS, now on macOS and Linux too: the same form as on Windows (address, shared folder, user name, password), entered once in Preferences. Papier opens the connection by itself, sends each change and makes a dated backup every day. The password is kept by the system: Windows Credential Manager, macOS Keychain or the keyring of the Linux desktop. On Linux, the packages gvfs-backends and gvfs-fuse are needed. Nothing changes on Windows.

## [0.25.0](https://github.com/erwanyves/papier/releases/tag/v0.25.0) – 2026-12-23

SVG images: .svg and .svgz drawings can now be imported like any other image, with the “+” button, by dragging them into the window, or as added pages. Each drawing becomes a sharp page on a white background (dark if the drawing is white). Text stored as text in the drawing is searchable at once, without OCR; otherwise OCR reads the page. The original SVG file is kept and can be recovered with “Export native format”.

## [0.24.0](https://github.com/erwanyves/papier/releases/tag/v0.24.0)

Backup on a NAS: Preferences now offers a second copy of the database on a NAS, in addition to the reference location (external drive or other), which does not change. Enter the address, shared folder, user name and password once: Papier then opens the connection by itself, sends each change, and makes a dated backup every day. The password is kept by Windows (Credential Manager), never in Papier's files. If the NAS is off, changes are sent later; if it refuses the connection, Papier says why and waits for you. On a new PC, this copy can replace the local database. Windows only.

## [0.23.0](https://github.com/erwanyves/papier/releases/tag/v0.23.0) – 2026-12-22

Duplicates and changed originals: after each import or scan, Papier checks whether a similar document (same paper scanned twice, for example) is already in the database and shows the two side by side: delete one, keep both, or decide later (can be turned off in Preferences › Duplicates). Papier now also remembers where each imported file came from: if that file still exists and has changed, a banner proposes to update the document. The pages of that file are replaced in place; title, tags, collections, deadline and pages added from elsewhere stay. You can also import the new version separately or ignore it. Importing again a file that has changed offers the same choice. For documents already in the database, Preferences › Original files › “Find the original files in a folder…” finds their files by content.

## [0.22.0](https://github.com/erwanyves/papier/releases/tag/v0.22.0) – 2026-12-20

Issuer, amount and totals: when you open a bill, Papier suggests the issuer and the amount found in its text (“Found in the text: EDF · €84.20”, add in one click, correct or ignore); nothing is added without you, and a corrected issuer is remembered. The issuer and amount show in the document header and in the list, and can be set by hand with “+ Amount” or Actions › Issuer and amount…. A new “· totals” link under MY DOCUMENTS opens the Totals window: tags (or issuers) by year, detail by issuer, the documents of each amount, the documents still without amount, “Show in the list”, and an export to a spreadsheet (CSV). “Read the amounts of the whole base…” fills in the documents already filed after you check them. New searches: issuer:edf, amount>100, amount:50..100.

## [0.21.0](https://github.com/erwanyves/papier/releases/tag/v0.21.0) – 2026-12-13

Saved searches and multi-document export: a “Save…” link under the search, or “Save the search…” in the advanced search, keeps the current words, tags, collection and dates under a name; saved searches are listed in a new “Searches” tab with their number of documents (one click to apply, a second to go back to all documents; right-click to modify, rename, replace or delete — documents are never deleted). The advanced search gains a Collection choice, greys out the choices that would find no document and uses the full height of the window. A selection, a collection or a saved search can be exported (right-click › Export…) as a single PDF with a bookmark per document, a zip with one PDF per document, or a zip of the original files; optional table of contents, order by document date or list order. The hidden OCR text of exported PDFs now keeps accents.

## [0.20.0](https://github.com/erwanyves/papier/releases/tag/v0.20.0) – 2026-12-12

Retention periods: each tag can have a retention period (Manage tags › Edit), e.g. “Taxes: keep 3 years” or “Insurance: keep 2 years after the deadline”, counted from the document date (the import date if none). Usual periods are proposed for common tags (taxes, bank, energy, phone, rent, health, insurance, warranty) and remain editable. A “to discard” link under MY DOCUMENTS opens “Can be discarded”: the documents past their period, grouped by tag, reviewed one by one (delete after confirmation, keep, or open). With several tags the longest period wins; nothing is ever deleted automatically. Search: discard:.

## [0.19.0](https://github.com/erwanyves/papier/releases/tag/v0.19.0) – 2026-12-11

Find duplicates in the whole database (Preferences › Duplicates): Papier spots documents that are probably the same paper, scanned twice or received as a PDF then scanned, even when their files differ. It compares the text, the numbers (amounts, references), the date, the number of pages and the look of the first page, so two bills from the same supplier are not mistaken for duplicates. Each pair is shown side by side with its resemblance: delete one of the two after confirmation (the one kept can receive its tags, collections and deadline), keep both (the pair is no longer proposed) or decide later. Nothing is deleted without you

## [0.18.0](https://github.com/erwanyves/papier/releases/tag/v0.18.0) – 2026-12-11

Simpler advanced search: click a tag to keep only the documents that have it (✓), click its × to leave out those that have it (crossed out in red), click again to go back. Words work the same way: type a word and press Enter, click it to exclude it. Everything chosen must be in the document, so the "all / at least one" choices and the Exclude box are gone (OR is still available in the search bar). New: a box to find a tag, the number of documents per tag, a sentence that reads the search back, date shortcuts (this year, last year, last 12 months) and the number of documents found on the button

## [0.17.1](https://github.com/erwanyves/papier/releases/tag/v0.17.1) – 2026-12-11

Pages upside down or on their side: when scanning and importing, Papier detects the direction of each page (with Tesseract) and straightens it before recognizing the text (Preferences › OCR to turn it off). For pages already in the database, Actions › Straighten the pages (one document) or Preferences › OCR › Check the direction of all pages shows the badly oriented pages, before and after; the ticked ones are straightened and their text re-read. Text recognition and search highlighting now follow the rotation of the page

## [0.16.0](https://github.com/erwanyves/papier/releases/tag/v0.16.0) – 2026-12-11

Deadlines and reminders: give a document a deadline (end of warranty, renewal, ID card expiry) with an optional label and a reminder delay; Papier suggests the one written in the text ("valid until…", "expiry date"); "· deadlines: N" next to My documents lists them, nearest first, passed ones in red; a banner at launch shows those coming up (open, or remind me in a week); search deadline:2027. Tag and collection pickers: type the first letters to filter, double-click to rename; filter field in the Tags and Collections tabs. Fixes: the document header no longer disappears with a long title or many tags (it wraps onto a second line); the "New tag…" field of the right-click menu accepts typing again.

## [0.14.0](https://github.com/erwanyves/papier/releases/tag/v0.14.0) – 2026-12-11

Duplicates: a file already imported (same content, even renamed or moved) is spotted before import, with its date and document: open the existing one, import only the new files, or import anyway. "To file" view: in the document list, "· to file: N" shows only the documents with no tag and no collection. Reference location: once a day, a check (sound database, no missing page) and a dated zip of the database in its "_sauvegardes" folder, 10 recent kept plus one per month for a year (Preferences › Reference location, "Back up and check now")

## [0.13.0](https://github.com/erwanyves/papier/releases/tag/v0.13.0) – 2026-12-10

Tag suggestions: after an import, a scan or a text recognition, Papier suggests tags above the document, from your own rules ("if the text contains EDF → Energy", window Tags › Tagging rules) and from the similar documents you have already tagged; one click adds them, nothing is added without you unless a rule is set to "Add without asking" (also Actions › Suggest tags). Document date: the most recent date of the text (not after the import) is chosen, and birth dates are set aside. The update banner shows long release notes in full

## [0.12.0](https://github.com/erwanyves/papier/releases/tag/v0.12.0) – 2026-12-10

Faster document list and search, even with thousands of documents; search ignores accents ("electricite" finds "électricité"); document date, found in the text and editable (click the date), and a Date field under the search (from … to …, dd/mm/yy, mm/yy or yy; also date:2024 in the bar), results sorted by document date; with a filter active, the side list only shows the tags and collections that contain its documents, with matching counts

## [0.11.0](https://github.com/erwanyves/papier/releases/tag/v0.11.0) – 2026-12-10

Convert a tag into a collection and a collection into a tag (Manage tags / Manage collections, or right-click in the list), with a preview before confirming

## [0.10.1](https://github.com/erwanyves/papier/releases/tag/v0.10.1) – 2026-12-10

Clear button (×) at the end of the search field

## [0.10.0](https://github.com/erwanyves/papier/releases/tag/v0.10.0) – 2026-12-09

New look inspired by the ArtCraft apps: light or dark theme following the desktop (choice in Preferences › Appearance), Inter font, new squirrel logo

## [0.9.0](https://github.com/erwanyves/papier/releases/tag/v0.9.0) – 2026-12-06

5-language interface (English, French, German, Spanish, Italian) following the system language, with a choice in Preferences

## [0.8.2](https://github.com/erwanyves/papier/releases/tag/v0.8.2) – 2026-12-06

Interface in 5 languages (English, French, German, Spanish, Italian) following the system language, with a choice in Preferences; README in English

## [0.8.1](https://github.com/erwanyves/papier/releases/tag/v0.8.1) – 2026-12-06

Help updated (collections, merging, search, reference copy) and version history in the window

## [0.8.0](https://github.com/erwanyves/papier/releases/tag/v0.8.0) – 2026-12-06

OCR section in the Preferences: Tesseract detection, download, re-reading of all documents, new version alert; watched folder removed; README updated

## [0.7.2](https://github.com/erwanyves/papier/releases/tag/v0.7.2) – 2026-12-06

Tooltip with the full title and the tags when hovering over a document

## [0.7.1](https://github.com/erwanyves/papier/releases/tag/v0.7.1) – 2026-12-06

Fixed the beep when typing at the first launch after an update

## [0.7.0](https://github.com/erwanyves/papier/releases/tag/v0.7.0) – 2026-12-06

Merging documents (right-click on a selection, order set by dragging), moving pages by dragging in the page column

## [0.6.6](https://github.com/erwanyves/papier/releases/tag/v0.6.6) – 2026-12-06

Filter checkbox in the page thumbnails: only shows the pages found by the search

## [0.6.5](https://github.com/erwanyves/papier/releases/tag/v0.6.5) – 2026-12-06

Synchronization: the progress shows the files to copy and those moved to the trash; new “Empty the trash of the reference location” button in the settings

## [0.6.4](https://github.com/erwanyves/papier/releases/tag/v0.6.4) – 2026-12-05

More compact left panel, the document list gets more room

## [0.6.3](https://github.com/erwanyves/papier/releases/tag/v0.6.3) – 2026-12-05

Advanced search in a floating window, the document list keeps its full height

## [0.6.2](https://github.com/erwanyves/papier/releases/tag/v0.6.2) – 2026-12-04

Multiple selection for collections and tags

## [0.6.1](https://github.com/erwanyves/papier/releases/tag/v0.6.1) – 2026-12-04

Right-click to delete documents or pages, and multiple selection (Ctrl/Shift)

## [0.6.0](https://github.com/erwanyves/papier/releases/tag/v0.6.0) – 2026-12-04

Document collections (right-click, tab, @collection search) and display fixes

## [0.5.0](https://github.com/erwanyves/papier/releases/tag/v0.5.0) – 2026-12-04

Import progress bar and keeping of the originals, with export in the native format

## [0.4.2](https://github.com/erwanyves/papier/releases/tag/v0.4.2) – 2026-12-03

Tab between the document and page columns

## [0.4.1](https://github.com/erwanyves/papier/releases/tag/v0.4.1) – 2026-12-03

Tab between columns, PDF drag and drop

## [0.4.0](https://github.com/erwanyves/papier/releases/tag/v0.4.0) – 2026-12-03

Keyboard navigation between documents and pages (arrows + Tab), dragging out as PDF

## [0.3.6](https://github.com/erwanyves/papier/releases/tag/v0.3.6) – 2026-12-02

Drag and drop as PDF out of the application

## [0.3.5](https://github.com/erwanyves/papier/releases/tag/v0.3.5) – 2026-12-02

Several users on the same database

## [0.3.4](https://github.com/erwanyves/papier/releases/tag/v0.3.4) – 2026-12-02

Reference database added

## [0.3.3](https://github.com/erwanyves/papier/releases/tag/v0.3.3) – 2026-12-01

Deleting a sheet in edit mode

## [0.3.2](https://github.com/erwanyves/papier/releases/tag/v0.3.2) – 2026-12-01

Deleting in edit mode

## [0.3.1](https://github.com/erwanyves/papier/releases/tag/v0.3.1) – 2026-11-30

Better readability of the tags

## [0.3.0](https://github.com/erwanyves/papier/releases/tag/v0.3.0) – 2026-11-30

Advanced search, tag management, opening on the mouse's screen

## [0.2.0](https://github.com/erwanyves/papier/releases/tag/v0.2.0) – 2026-11-29

Display of the selected keywords

## [0.1.3](https://github.com/erwanyves/papier/releases/tag/v0.1.3) – 2026-11-29

Search words highlighted in the page and the thumbnails

## [0.1.2](https://github.com/erwanyves/papier/releases/tag/v0.1.2) – 2026-11-29

First release with the Papier publishing tool

## [0.1.1](https://github.com/erwanyves/papier/releases/tag/v0.1.1) – 2026-11-29

First public version

## [0.1.0](https://github.com/erwanyves/papier/releases/tag/v0.1.0) – 2026-11-29

First version
