<div align="center">

# 🗺️ SpaceFileMap

**See at a glance what's eating up your disk space.**

A free, open-source app for **macOS, Windows and Linux**.
No ads, no account, no data ever leaving your computer.

![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Windows%20%7C%20Linux-4C7DFF)
![License](https://img.shields.io/badge/license-MIT-2BD9C8)

</div>

---

## 🪟 The map

Pick a folder and SpaceFileMap draws a **map of tiles**: the bigger the file or folder, the bigger its tile. Subfolders appear inside their parent folders, so **a single glance shows you the whole hierarchy** — and exactly who is eating your disk.

Each color is a type of content: images in green, videos in purple, audio in amber, archives in coral, documents in blue, code & development files in cyan. Small files are automatically grouped into clean summary clusters to prevent map clutter.

## 📊 The bar view

Prefer numbers? Switch to the **List** view: every row has a **bar proportional to its size** — the biggest items jump out without reading a single digit.
- **Sort by any column**: Click on Name, Extension, Files, Size, or % to sort in ascending or descending order.
- **Instant Search / Filter**: Type in the search box to filter files and folders by name in real time, across both the Map and List views.

## 🖱️ Everything one click away

- **Click a folder** → zoom into it (even deep down, straight from the map)
- **Click a file** → select it; **double-click** → open it with the default app
- **Click a folder in the breadcrumb** to jump to it, or use **Su** to go up one level. Long paths start at the current folder; scroll the breadcrumb horizontally to reach earlier folders.
- **Right-click** → open, **copy the file** to paste it in Finder/Explorer (or anywhere), reveal in the file manager, copy its path, or move it to the Trash after confirming

## 📋 Always informed

- **Riepilogo** is open by default and shows details and actions for the selected item, a breakdown by file type, and the 7 heaviest items. It opens beside the results on wide windows and as its own view on smaller windows.
- The **stats bar** sums up total size, number of files and folders, and how long the scan took
- High-performance **parallel multi-threaded scanning** (`Rayon`): scans hundreds of thousands of files in seconds with instantaneous cancellation at any time.

## ⚡ Start even faster

- **Drag a folder** onto the window
- Use the **shortcuts** on the welcome screen (Home, Documents, Downloads…)
- Add **"Open folder with SpaceFileMap"** to your right-click menu: from then on, wherever you are, one click puts that folder on the map

## ⬇️ Download

Go to the [**Releases**](../../releases) page and pick the file for your system:

| System | File |
|---|---|
| macOS (Intel and Apple Silicon, universal) | `SpaceFileMap-x.y.z-macOS.dmg` |
| Windows (x86_64) | `SpaceFileMap-x.y.z-Windows.exe` |
| Linux | `SpaceFileMap-x.y.z-Linux.AppImage` |

On macOS, at first launch: right-click the app → **Open** (only needed once).

## ℹ️ Good to know

- The reported space is the sum of the files' logical sizes (APFS clones, compression and sparse files may differ from what Finder reports as "used")
- Symbolic links are never followed: no double counting
- Scanning protected folders on macOS may require Full Disk Access for the app

---

<details>
<summary>🛠 For developers</summary>

100% Rust (`eframe`/`egui`). To build and run from source:

```bash
cargo run --release            # run the app
cargo test                     # run the tests
```

The right-click menu integration can also be managed from the terminal:

```bash
spacefilemap --install-menu
spacefilemap --uninstall-menu
```

Releases are built automatically by GitHub Actions whenever a `1.2.3` or `v1.2.3` tag is pushed: the app version is taken from the tag. All three builds must succeed before the release is published. Binaries are unsigned; the macOS build is not notarized.

Commit and push `.github/workflows/release.yml` to the default branch **before** creating a new tag on that commit:

```bash
git tag v1.0.1
git push origin v1.0.1
```

To create or retry a release, open **Actions → Release → Run workflow**, select the source branch and enter a version such as `1.2.3` or `v1.2.3`. If a matching tag exists, the workflow builds that tagged commit (the exact spelling takes priority). Otherwise it builds the selected branch's commit and creates the tag during publication, only after all three builds succeed. Every platform builds the same resolved commit. Enable GitHub Actions in repository settings and allow the release job's `contents: write` permission, including tag creation under any repository rulesets. No custom secrets are required: publishing uses the automatic `GITHUB_TOKEN`.

If GitHub displays “This workflow does not exist”, open the repository's Actions page instead of an old workflow link and check that `release.yml` is present on GitHub's default branch. A tag push only runs workflows present in that tagged commit; pushing workflow changes does not rerun older tags automatically.

Typography: [Inter](https://rsms.me/inter/) (SIL OFL 1.1), embedded in the binary.

</details>
