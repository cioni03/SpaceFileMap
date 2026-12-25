<div align="center">

<img src="assets/icon.png" width="120" height="120" alt="SpaceFileMap app icon">

# SpaceFileMap

**See at a glance what's eating up your disk space.**

A free, open-source app for **macOS, Windows and Linux**.
No ads, no account. Scan data stays on your computer; the app checks GitHub for updates.

![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-4C7DFF)
![License](https://img.shields.io/badge/license-MIT-2BD9C8)

[Download the latest release](#download)

</div>

---

## 🪟 The map

Start from a connected **disk** (with its free space), a **recently scanned folder**, or any folder you choose or drag in; click the logo to come back here without losing your results. SpaceFileMap then draws a **map of tiles**: the bigger the file or folder, the bigger its tile. Subfolders appear inside their parent folders, so **a single glance shows you the whole hierarchy** — and exactly who is eating your disk.

Each color is a type of content: images in green, videos in purple, audio in amber, archives in coral, documents in blue, code & development files in cyan. Small files are automatically grouped into clean summary clusters to prevent map clutter.

## 📊 The bar view

Prefer numbers? Switch to the **List** view: every row has a **bar proportional to its size** — the biggest items jump out without reading a single digit.
- **Sort by any column**: Click on Name, Extension, Files, Size, or % to sort in ascending or descending order.
- **Instant Search / Filter**: Type in the search box to find files and folders by name in the open folder and its subfolders, in both the Map and List views. A matching folder stands for everything inside it.

## 🖱️ Everything one click away

- **Click** a file or folder → select it and see its details and actions
- **Double-click a folder** → zoom into it (even deep down, straight from the map); **double-click a file** → open it with the default app
- **Click a folder in the breadcrumb** to jump to it, use **‹** and **›** to move through your history, or **Su** to go up one level. Long paths start at the current folder; scroll the breadcrumb horizontally to reach earlier folders.
- **Right-click** → open, **copy the file** to paste it in Finder/Explorer (or anywhere), reveal in the file manager, copy its path, or move it to the Trash after confirming

## 📋 Always informed

- **Riepilogo** is open by default and shows details and actions for the selected item. With nothing selected, it sums up the open folder: size, breakdown by file type (which is also the map’s color legend), and heaviest items. It opens beside the results on wide windows, where you can drag its edge to resize it, and as its own view on smaller windows.
- The **stats bar** sums up total size, number of files and folders, and how long the scan took
- High-performance **parallel multi-threaded scanning** (`Rayon`): scans hundreds of thousands of files in seconds with instantaneous cancellation at any time.

## ⚡ Start even faster

- **Drag a folder** onto the window
- Use the **shortcuts** on the welcome screen (Home, Documents, Downloads…)
- In **Settings**, enable the file manager’s right-click shortcut to scan a folder with SpaceFileMap

## Settings

SpaceFileMap starts in your system language if supported, or in English otherwise. Choose Italian, English, French, Spanish, or German in **Settings → Language**. Changes apply immediately and are remembered on this computer. Settings also contains the context-menu integration (its label uses the language active when you add it; on Linux it is always in Italian) and a link to the GitHub project.

## Download

Download the package for your system. These links follow the [**latest stable release**](https://github.com/cioni03/SpaceFileMap/releases/latest).

| System | Download |
|---|---|
| macOS (Intel and Apple Silicon, universal) | [Download DMG](https://github.com/cioni03/SpaceFileMap/releases/latest/download/SpaceFileMap-macOS.dmg) |
| Windows (x86_64) | [Download EXE](https://github.com/cioni03/SpaceFileMap/releases/latest/download/SpaceFileMap-Windows.exe) |
| Linux (x86_64) | [Download AppImage](https://github.com/cioni03/SpaceFileMap/releases/latest/download/SpaceFileMap-Linux.AppImage) |

If the latest release predates these direct links, download its versioned files from the [release page](https://github.com/cioni03/SpaceFileMap/releases/latest).

The macOS app is not notarized and the Windows executable is unsigned. The app does not bypass system security checks.

The footer shows the **installed** version. At startup, a background check looks for a newer compatible stable release on GitHub. The app works normally offline. **Salta questa versione** remembers the skipped tag on this computer; a later version is still offered. See [Release and update testing](docs/releases.md) for platform-specific behavior.

## ℹ️ Good to know

- By default the reported space is the sum of the files' logical sizes. On macOS and Linux, **Show space used on disk** in the ⋯ menu switches to the space files actually take up, which matters for compressed files, sparse files and files stored only in iCloud. APFS clones are still counted in full
- Symbolic links are never followed, and on macOS and Linux a file with several hard links counts once, under the first name found: no double counting
- Scanning the whole disk reads the macOS data volume once and leaves out the Linux virtual file systems (`/proc`, `/sys`, `/dev`)
- On macOS, items moved to the Trash may not offer **Put Back** in Finder; drag them out of the Trash to restore them
- On macOS, the Desktop, Documents and Downloads shortcuts start scanning immediately. macOS may ask for permission. If access is denied, select the folder with **Sfoglia…** or check **System Settings → Privacy & Security → Files and Folders** for SpaceFileMap.
- Broad scans on macOS skip Desktop, Documents and Downloads inside your Home folder to avoid unsolicited permission prompts. Select one of those folders directly to scan it, or turn on **Include Desktop, Documents, and Downloads** in Settings. If items are skipped or unreadable, the footer marks the results as partial.
- Install `SpaceFileMap.app` in Applications and open it from Finder. The ad hoc signed package may ask for permission again after an update; a stable Developer ID signature lets macOS recognize later builds. If you already enabled the Finder service with an older version, remove it and re-enable it from the installed app.

---

<details>
<summary>🛠 For developers</summary>

100% Rust (`eframe`/`egui`). To build and run from source:

```bash
cargo run --release            # run the app
cargo test                     # run the tests
```

Translations live in one JSON file per language in [`locales/`](locales/). Use dotted keys such as `dashboard.totalSize`, preserve named placeholders such as `{size}`, and use `one`/`other` objects with `{count}` for plurals. English is the fallback for missing translations.

The right-click menu integration can also be managed from the terminal:

```bash
spacefilemap --install-menu
spacefilemap --uninstall-menu
```

To publish, use **Actions → Release → Run workflow** with a stable `X.Y.Z`. Select `dry_run` to build and verify all packages without creating a tag or release. See [Release and update testing](docs/releases.md) for setup and the two-version test procedure.

Typography: [Inter](https://rsms.me/inter/) (SIL OFL 1.1), embedded in the binary.

</details>
