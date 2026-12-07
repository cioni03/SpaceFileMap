use crate::model::{cat_of, file_name, Cat, Node, Stats};
use crate::platform::HOME_SHORTCUTS;
use rayon::prelude::*;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
};

pub type CancelToken = Arc<AtomicBool>;

#[derive(Clone)]
pub struct ScanContext {
    pub cancel_token: CancelToken,
    pub count: Arc<AtomicUsize>,
    pub current_path: Arc<std::sync::RwLock<String>>,
    pub bytes: Arc<AtomicU64>,
    pub skipped: Arc<Mutex<Vec<String>>>,
}

const MAX_SKIPPED_PATHS: usize = 500;

impl ScanContext {
    pub fn new(cancel_token: CancelToken) -> Self {
        Self {
            cancel_token,
            count: Arc::new(AtomicUsize::new(0)),
            current_path: Arc::new(std::sync::RwLock::new(String::new())),
            bytes: Arc::new(AtomicU64::new(0)),
            skipped: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn skip(&self, path: &Path) {
        if let Ok(mut list) = self.skipped.lock() {
            if list.len() < MAX_SKIPPED_PATHS {
                list.push(path.display().to_string());
            }
        }
    }
}

pub fn scan(path: &Path, ctx: &ScanContext) -> io::Result<Node> {
    #[cfg(target_os = "macos")]
    let home = std::env::var_os("HOME").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let protected_home = home.as_deref();
    #[cfg(not(target_os = "macos"))]
    let protected_home = None;
    scan_tree(path, ctx, protected_home)
}

// Only failures below the selected root are recoverable. Cancellation is never
// counted as a skipped entry and must still stop the entire scan.
fn optional_entry<T>(result: io::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(entry) => Ok(Some(entry)),
        Err(err) if err.kind() == io::ErrorKind::Interrupted => Err(err),
        Err(_) => Ok(None),
    }
}

fn scan_tree(path: &Path, ctx: &ScanContext, protected_home: Option<&Path>) -> io::Result<Node> {
    if ctx.cancel_token.load(Ordering::Relaxed) {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }

    let metadata = fs::symlink_metadata(path)?;
    // Non seguire i symlink: evita cicli e doppi conteggi.
    if metadata.file_type().is_symlink() {
        return Ok(Node::new_file(file_name(path), 0, Cat::Other));
    }

    if !metadata.is_dir() {
        ctx.count.fetch_add(1, Ordering::Relaxed);
        ctx.bytes.fetch_add(metadata.len(), Ordering::Relaxed);
        return Ok(Node::new_file(
            file_name(path),
            metadata.len(),
            cat_of(path),
        ));
    }

    // Aggiorna il percorso analizzato per la visualizzazione dell'avanzamento
    if let Ok(mut cur) = ctx.current_path.write() {
        *cur = path.display().to_string();
    }

    let read_dir = fs::read_dir(path)?;
    let mut file_entries = Vec::new();
    let mut dir_entries = Vec::new();
    let mut stats = Stats {
        dirs: 1,
        ..Default::default()
    };

    for entry in read_dir {
        if ctx.cancel_token.load(Ordering::Relaxed) {
            return Err(io::Error::from(io::ErrorKind::Interrupted));
        }
        let Some(entry) = optional_entry(entry)? else {
            ctx.skip(path);
            stats.skipped += 1;
            continue;
        };
        // Don't inspect the macOS privacy-protected shortcuts during a broad
        // scan. Selecting one of them as the root still works.
        if protected_home == Some(path) {
            let name = entry.file_name();
            if HOME_SHORTCUTS.iter().any(|(_, folder)| name == *folder) {
                ctx.skip(&entry.path());
                stats.skipped += 1;
                continue;
            }
        }
        let entry_path = entry.path();
        let Some(meta) = optional_entry(fs::symlink_metadata(&entry_path))? else {
            ctx.skip(&entry_path);
            stats.skipped += 1;
            continue;
        };
        if meta.file_type().is_symlink() {
            file_entries.push((entry_path, 0u64, Cat::Other));
        } else if meta.is_dir() {
            dir_entries.push(entry_path);
        } else {
            let cat = cat_of(&entry_path);
            file_entries.push((entry_path, meta.len(), cat));
        }
    }

    let mut children: Vec<Node> = Vec::with_capacity(file_entries.len() + dir_entries.len());
    let mut total_size = 0u64;

    // Elabora i file della cartella corrente
    for (f_path, f_size, f_cat) in file_entries {
        total_size = total_size.saturating_add(f_size);
        stats.files = stats.files.saturating_add(1);
        stats.by_cat[f_cat as usize] = stats.by_cat[f_cat as usize].saturating_add(f_size);
        children.push(Node::new_file(file_name(&f_path), f_size, f_cat));
        ctx.bytes.fetch_add(f_size, Ordering::Relaxed);
        ctx.count.fetch_add(1, Ordering::Relaxed);
    }

    if ctx.cancel_token.load(Ordering::Relaxed) {
        return Err(io::Error::from(io::ErrorKind::Interrupted));
    }

    // Scansiona le sottocartelle: se ce ne sono più di una, le elabora in parallelo con Rayon
    let scan_child = |dir_path: PathBuf| {
        let result = optional_entry(scan_tree(&dir_path, ctx, protected_home));
        if matches!(result, Ok(None)) {
            ctx.skip(&dir_path);
        }
        result
    };
    let sub_results: io::Result<Vec<_>> = if dir_entries.len() > 1 {
        dir_entries.into_par_iter().map(scan_child).collect()
    } else {
        dir_entries.into_iter().map(scan_child).collect()
    };

    let sub_dirs = sub_results?;
    for sub in sub_dirs {
        let Some(sub) = sub else {
            stats.skipped += 1;
            continue;
        };
        total_size = total_size.saturating_add(sub.size);
        let s = sub.stats();
        stats.files = stats.files.saturating_add(s.files);
        stats.dirs = stats.dirs.saturating_add(s.dirs);
        stats.skipped = stats.skipped.saturating_add(s.skipped);
        for c in 0..8 {
            stats.by_cat[c] = stats.by_cat[c].saturating_add(s.by_cat[c]);
        }
        children.push(sub);
    }

    // Ordina subito i figli per dimensione decrescente
    children.sort_unstable_by_key(|a| std::cmp::Reverse(a.size));
    ctx.count.fetch_add(1, Ordering::Relaxed);

    Ok(Node::new_dir(file_name(path), total_size, children, stats))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs::File;
    use std::io::Write;

    fn test_context() -> ScanContext {
        ScanContext::new(Arc::new(AtomicBool::new(false)))
    }

    #[test]
    fn broad_scan_skips_protected_home_folders_but_explicit_selection_reads_them() {
        let root = tempfile::tempdir().unwrap();
        let home = root.path().join("Users/test");
        fs::create_dir_all(&home).unwrap();
        for (_, folder) in HOME_SHORTCUTS {
            let protected = home.join(folder);
            fs::create_dir(&protected).unwrap();
            fs::write(protected.join("private.txt"), b"private").unwrap();
        }
        fs::write(home.join("visible.txt"), b"visible").unwrap();

        let report = scan_tree(root.path(), &test_context(), Some(&home)).unwrap();
        assert_eq!(report.stats().skipped, 3);
        assert_eq!(report.file_count(), 1);
        assert_eq!(report.size, 7);

        let report = scan_tree(&home.join("Desktop"), &test_context(), Some(&home)).unwrap();
        assert_eq!(report.stats().skipped, 0);
        assert_eq!(report.file_count(), 1);
    }

    #[test]
    fn optional_entries_propagate_cancellation_but_ignore_access_denied() {
        let denied = optional_entry::<()>(Err(io::ErrorKind::PermissionDenied.into())).unwrap();
        assert_eq!(denied, None);
        let interrupted = optional_entry::<()>(Err(io::ErrorKind::Interrupted.into())).unwrap_err();
        assert_eq!(interrupted.kind(), io::ErrorKind::Interrupted);
    }

    #[cfg(unix)]
    #[test]
    fn inaccessible_child_keeps_other_results_but_unreadable_root_fails() {
        use std::os::unix::fs::PermissionsExt;

        let root = tempfile::tempdir().unwrap();
        let denied = root.path().join("denied");
        let readable = root.path().join("readable");
        fs::create_dir(&denied).unwrap();
        fs::create_dir(&readable).unwrap();
        fs::write(readable.join("kept.txt"), b"visible").unwrap();
        let original = fs::metadata(&denied).unwrap().permissions();
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o000)).unwrap();
        let root_result = scan(&denied, &test_context());
        let tree_result = scan(root.path(), &test_context());
        fs::set_permissions(&denied, original).unwrap();

        // Privileged test runners can read even a mode-000 directory.
        if let Err(error) = root_result {
            assert_eq!(error.kind(), io::ErrorKind::PermissionDenied);
            assert_eq!(tree_result.as_ref().unwrap().stats().skipped, 1);
        }
        assert_eq!(tree_result.unwrap().file_count(), 1);
    }

    #[test]
    fn test_scan_parallel() {
        let temp_dir = std::env::temp_dir().join("spacefilemap_test_scan");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        let file1 = temp_dir.join("test1.txt");
        let file2 = temp_dir.join("test2.jpg");
        File::create(&file1)
            .unwrap()
            .write_all(b"1234567890")
            .unwrap();
        File::create(&file2).unwrap().write_all(b"12345").unwrap();

        let sub_dir = temp_dir.join("sub");
        fs::create_dir_all(&sub_dir).unwrap();
        let file3 = sub_dir.join("test3.mp4");
        File::create(&file3).unwrap().write_all(b"1234567").unwrap();

        let ctx = ScanContext::new(Arc::new(AtomicBool::new(false)));

        let node = scan(&temp_dir, &ctx).unwrap();
        assert_eq!(node.size, 10 + 5 + 7);
        assert_eq!(node.file_count(), 3);
        assert_eq!(node.dir_count(), 2);
        assert_eq!(node.children().len(), 3); // file1, file2, sub

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_scan_cancel() {
        let temp_dir = std::env::temp_dir().join("spacefilemap_test_cancel");
        let _ = fs::remove_dir_all(&temp_dir);
        fs::create_dir_all(&temp_dir).unwrap();

        let ctx = ScanContext::new(Arc::new(AtomicBool::new(true))); // Già annullato

        let res = scan(&temp_dir, &ctx);
        assert!(res.is_err());
        assert_eq!(res.unwrap_err().kind(), std::io::ErrorKind::Interrupted);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folders_are_listed_with_their_paths() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempfile::tempdir().unwrap();
        let denied = root.path().join("denied");
        fs::create_dir(&denied).unwrap();
        fs::write(root.path().join("ok.txt"), b"1234").unwrap();
        let original = fs::metadata(&denied).unwrap().permissions();
        fs::set_permissions(&denied, fs::Permissions::from_mode(0o000)).unwrap();
        let ctx = test_context();
        let node = scan(root.path(), &ctx).unwrap();
        fs::set_permissions(&denied, original).unwrap();
        // Con privilegi elevati la cartella resta leggibile: il test non è significativo.
        if node.stats().skipped > 0 {
            let list = ctx.skipped.lock().unwrap();
            assert!(list.iter().any(|p| p.ends_with("denied")));
        }
        assert_eq!(ctx.bytes.load(Ordering::Relaxed), 4);
    }
}
