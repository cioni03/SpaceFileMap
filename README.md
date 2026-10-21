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

Each color is a type of content: images in green, videos in purple, audio in amber, archives in coral, documents in blue.

## 📊 The bar view

Prefer numbers? Switch to the **List** view: every row has a **bar proportional to its size** — the biggest items jump out without reading a single digit. You also get each file's **extension** (MP4, ZIP…), the **number of files** inside every folder, and **folders highlighted** with an icon and bold name.

## 🖱️ Everything one click away

- **Click a folder** → zoom into it (even deep down, straight from the map)
- **Click a file** → open it with the default app
- **Click the path bar at the top** → jump to any level
- **Right-click** → open, **copy the file** to paste it in Finder/Explorer (or anywhere), reveal in file manager, copy the path, or **delete** (with confirmation — it goes to the trash and the map updates instantly)

## 📋 Always informed

- The **side panel** breaks down space by type (how much your videos, photos, music… weigh), lists the 7 heaviest items and shows details about whatever you're hovering
- The **stats bar** sums up total size, number of files and folders, and how long the scan took
- Scanning runs in the background: **the app never freezes**, even on huge folders

## ⚡ Start even faster

- **Drag a folder** onto the window
- Use the **shortcuts** on the welcome screen (Home, Documents, Downloads…)
- Add **"Open folder with SpaceFileMap"** to your right-click menu: from then on, wherever you are, one click puts that folder on the map

## ⬇️ Download

Go to the [**Releases**](../../releases) page and pick the file for your system:

| System | File |
|---|---|
| macOS (Apple Silicon and Intel) | `SpaceFileMap-x.y.z-macOS.zip` |
| Windows | `SpaceFileMap-x.y.z-Windows.zip` |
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

Releases are built automatically by GitHub Actions whenever a `v*` tag is pushed: the app version is taken from the tag. Typography: [Inter](https://rsms.me/inter/) (SIL OFL 1.1), embedded in the binary.

</details>
