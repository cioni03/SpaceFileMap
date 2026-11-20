use crate::model::{cat_of, file_name, Cat, Node, Stats};
use rayon::prelude::*;
use std::{
    fs,
    path::Path,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
};

pub type CancelToken = Arc<AtomicBool>;

#[derive(Clone)]
pub struct ScanContext {
    pub cancel_token: CancelToken,
    pub count: Arc<AtomicUsize>,
    pub current_path: Arc<std::sync::RwLock<String>>,
}

pub fn scan(path: &Path, ctx: &ScanContext) -> Result<Node, std::io::Error> {
    if ctx.cancel_token.load(Ordering::Relaxed) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "Scansione annullata",
        ));
    }

    let metadata = fs::symlink_metadata(path)?;
    // Non seguire i symlink: evita cicli e doppi conteggi.
    if metadata.file_type().is_symlink() {
        return Ok(Node::new_file(file_name(path), 0, Cat::Other));
    }

    if !metadata.is_dir() {
        ctx.count.fetch_add(1, Ordering::Relaxed);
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

    for entry in read_dir {
        let Ok(entry) = entry else { continue };
        let entry_path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&entry_path) else {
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
    let mut stats = Stats {
        dirs: 1,
        ..Default::default()
    };

    // Elabora i file della cartella corrente
    for (f_path, f_size, f_cat) in file_entries {
        total_size = total_size.saturating_add(f_size);
        stats.files = stats.files.saturating_add(1);
        stats.by_cat[f_cat as usize] = stats.by_cat[f_cat as usize].saturating_add(f_size);
        children.push(Node::new_file(file_name(&f_path), f_size, f_cat));
        ctx.count.fetch_add(1, Ordering::Relaxed);
    }

    if ctx.cancel_token.load(Ordering::Relaxed) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Interrupted,
            "Scansione annullata",
        ));
    }

    // Scansiona le sottocartelle: se ce ne sono più di una, le elabora in parallelo con Rayon
    let sub_results: Result<Vec<Node>, std::io::Error> = if dir_entries.len() > 1 {
        dir_entries
            .into_par_iter()
            .map(|dir_path| scan(&dir_path, ctx))
            .collect()
    } else {
        dir_entries
            .into_iter()
            .map(|dir_path| scan(&dir_path, ctx))
            .collect()
    };

    let sub_dirs = sub_results?;
    for sub in sub_dirs {
        total_size = total_size.saturating_add(sub.size);
        let s = sub.stats();
        stats.files = stats.files.saturating_add(s.files);
        stats.dirs = stats.dirs.saturating_add(s.dirs);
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

        let ctx = ScanContext {
            cancel_token: Arc::new(AtomicBool::new(false)),
            count: Arc::new(AtomicUsize::new(0)),
            current_path: Arc::new(std::sync::RwLock::new(String::new())),
        };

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

        let ctx = ScanContext {
            cancel_token: Arc::new(AtomicBool::new(true)), // Già annullato
            count: Arc::new(AtomicUsize::new(0)),
            current_path: Arc::new(std::sync::RwLock::new(String::new())),
        };

        let res = scan(&temp_dir, &ctx);
        assert!(res.is_err());
        assert_eq!(res.unwrap_err().kind(), std::io::ErrorKind::Interrupted);

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
