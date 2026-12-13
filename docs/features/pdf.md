# PDF files

Axion shows PDFs with **Chromium's built-in PDF viewer**. It needs nothing of Axion's own: the
viewer is a component extension (`mhjfbmdgcfjbbpaeojofohoefgiehjai`) that CEF 156 (Alloy runtime,
off-screen rendering) loads by itself, with the extension system on (`extensions.enabled`, the
default).

## Audit result (2026-12-13, CEF 156)

Tested with local files only: three hand-made PDFs (5 pages of text and an image; an AcroForm with
a text field and a checkbox; an outline plus a URI link and an internal link) and an encrypted one
(`gs -sUserPassword`), served from a throwaway `http://127.0.0.1` server and opened as `file://`,
with `--capture`.

| Case | Result |
|---|---|
| `http://`, `Content-Type: application/pdf` | viewer, all pages, thumbnails, tab title = file name |
| `http://`, no `Content-Type`, `.pdf` URL | viewer (Chromium sniffs the type) |
| `file:///….pdf` | viewer, address bar keeps the `file://` URL |
| outline PDF | viewer with the outline in the sidebar (second sidebar button) |
| form PDF | fields are fillable; typed text shows in the field |
| encrypted PDF | the viewer's own password dialog ("Passwort erforderlich", German) |
| `Content-Disposition: attachment` | download (our download handler), tab stays blank |
| `application/octet-stream` | download |
| viewer's Save "without my changes" | download of the original through the download handler |
| viewer's Save "with my changes" | **crash (SIGSEGV)**, see below |
| viewer's Print button | nothing happens (Axion has no printer support, only Save as PDF) |

### The crash

"Save with my changes" in the viewer (after filling a form field or annotating) calls
`chrome.fileSystem.chooseEntry` (the viewer's `pdfUseShowSaveFilePicker_` is false in this build).
That ends in `extensions::FileEntryPicker`, which calls `aura::Window::GetToplevelWindow()` on the
tab's native view. An off-screen tab has none, so the browser process dies:

```
#0 aura::Window::GetToplevelWindow()
#1 extensions::FileEntryPicker::FileEntryPicker(...)
#2 extensions::ChromeFileSystemDelegate::ShowSelectFileDialog(...)
#3 extensions::FileSystemChooseEntryFunction::ShowPicker(...)
```

Fix: start Chromium with `--enable-features=PdfUseShowSaveFilePicker`. The viewer then uses
`window.showSaveFilePicker`, which reaches Axion's own file chooser (`FileChooserMode::Save`, the
desktop portal) and writes the file. Verified: a form field filled with "AxionHello" is saved as
`/V(AxionHello)` in the chosen file.

## Settings

`pdf.viewer = "inline" | "download"` (Settings › General › Downloads › Open PDF files). `download`
sets Chromium's `plugins.always_open_pdf_externally`, so PDF navigations (http and file) become
downloads; it applies at once.

## Not done / limits

- No default zoom or sidebar setting: Chromium's viewer has no preference for them (only URL
  fragments such as `#zoom=` and `#navpanes=`, which would change the address).
- Printing a PDF: the viewer's print button does nothing, Axion prints only to a PDF file.
- The tab icon of a PDF tab is the generic globe.
- Not built: an own PDF.js viewer. The built-in one shows pages, thumbnails, the
  outline, fillable forms and password prompts in the UI language (all captured). Its toolbar
  also offers zoom, rotation, annotation and Save; search, link following, annotations and
  presentation mode were not exercised in these runs.
