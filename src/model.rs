use crate::i18n::Text;
use eframe::egui::Color32;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cat {
    Folder = 0,
    Image = 1,
    Video = 2,
    Audio = 3,
    Archive = 4,
    Doc = 5,
    Code = 6,
    Other = 7,
}

pub const CATS: [Cat; 8] = [
    Cat::Folder,
    Cat::Image,
    Cat::Video,
    Cat::Audio,
    Cat::Archive,
    Cat::Doc,
    Cat::Code,
    Cat::Other,
];

impl Cat {
    pub fn color(self) -> Color32 {
        match self {
            Cat::Folder => Color32::from_rgb(94, 124, 230),
            Cat::Image => Color32::from_rgb(36, 199, 146),
            Cat::Video => Color32::from_rgb(158, 108, 244),
            Cat::Audio => Color32::from_rgb(242, 166, 63),
            Cat::Archive => Color32::from_rgb(239, 110, 99),
            Cat::Doc => Color32::from_rgb(66, 181, 232),
            Cat::Code => Color32::from_rgb(43, 217, 200),
            Cat::Other => Color32::from_rgb(123, 135, 168),
        }
    }

    pub fn label_key(self) -> &'static str {
        match self {
            Cat::Folder => "category.folders",
            Cat::Image => "category.images",
            Cat::Video => "category.videos",
            Cat::Audio => "category.audio",
            Cat::Archive => "category.archives",
            Cat::Doc => "category.documents",
            Cat::Code => "category.code",
            Cat::Other => "category.other",
        }
    }
}

pub fn cat_of(path: &Path) -> Cat {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "tiff" | "svg" | "raw" | "avif" => {
            Cat::Image
        }
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv" => Cat::Video,
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "aiff" => Cat::Audio,
        "zip" | "tar" | "gz" | "7z" | "rar" | "dmg" | "iso" | "pkg" | "bz2" | "xz" => Cat::Archive,
        "pdf" | "doc" | "docx" | "txt" | "md" | "pages" | "rtf" | "odt" | "csv" | "xls"
        | "xlsx" | "ppt" | "pptx" | "key" | "numbers" => Cat::Doc,
        "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "c" | "cpp" | "h" | "hpp" | "cs" | "java"
        | "go" | "html" | "css" | "scss" | "json" | "xml" | "yaml" | "yml" | "toml" | "sh"
        | "bash" | "zsh" | "sql" | "php" | "rb" | "swift" | "kt" | "lua" | "vue" | "svelte" => {
            Cat::Code
        }
        _ => Cat::Other,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub by_cat: [u64; 8],
    /// Come `by_cat`, ma nell'altra misura (vedi `Node::alt_size`).
    pub alt_by_cat: [u64; 8],
    pub files: u64,
    pub dirs: u64,
    pub skipped: u64,
}

impl Stats {
    pub fn add(&mut self, other: &Stats) {
        self.files = self.files.saturating_add(other.files);
        self.dirs = self.dirs.saturating_add(other.dirs);
        self.skipped = self.skipped.saturating_add(other.skipped);
        for c in 0..8 {
            self.by_cat[c] = self.by_cat[c].saturating_add(other.by_cat[c]);
            self.alt_by_cat[c] = self.alt_by_cat[c].saturating_add(other.alt_by_cat[c]);
        }
    }

    pub fn subtract(&mut self, other: &Stats) {
        self.files = self.files.saturating_sub(other.files);
        self.dirs = self.dirs.saturating_sub(other.dirs);
        self.skipped = self.skipped.saturating_sub(other.skipped);
        for c in 0..8 {
            self.by_cat[c] = self.by_cat[c].saturating_sub(other.by_cat[c]);
            self.alt_by_cat[c] = self.alt_by_cat[c].saturating_sub(other.alt_by_cat[c]);
        }
    }
}

#[derive(Debug, Clone)]
pub enum NodeKind {
    File,
    Dir {
        children: Vec<Node>,
        stats: Box<Stats>,
    },
}

#[derive(Debug, Clone)]
pub struct Node {
    pub name: String,
    /// Dimensione mostrata: logica oppure su disco, secondo la misura scelta.
    pub size: u64,
    /// L'altra misura, scambiata con `size` da `swap_measure`.
    pub alt_size: u64,
    pub cat: Cat,
    pub kind: NodeKind,
}

impl Node {
    #[cfg(test)]
    pub fn new_file(name: String, size: u64, cat: Cat) -> Self {
        Self::new_measured_file(name, size, size, cat)
    }

    pub fn new_measured_file(name: String, size: u64, alt_size: u64, cat: Cat) -> Self {
        Self {
            name,
            size,
            alt_size,
            cat,
            kind: NodeKind::File,
        }
    }

    pub fn new_dir(name: String, size: u64, children: Vec<Node>, stats: Stats) -> Self {
        Self {
            name,
            size,
            alt_size: children.iter().map(|child| child.alt_size).sum(),
            cat: Cat::Folder,
            kind: NodeKind::Dir {
                children,
                stats: Box::new(stats),
            },
        }
    }

    #[inline]
    pub fn is_dir(&self) -> bool {
        matches!(self.kind, NodeKind::Dir { .. })
    }

    #[inline]
    pub fn children(&self) -> &[Node] {
        match &self.kind {
            NodeKind::Dir { children, .. } => children,
            NodeKind::File => &[],
        }
    }

    /// Passa dalla dimensione logica a quella su disco, o viceversa, e riordina i figli.
    pub fn swap_measure(&mut self) {
        std::mem::swap(&mut self.size, &mut self.alt_size);
        if let NodeKind::Dir { children, stats } = &mut self.kind {
            let stats = &mut **stats;
            std::mem::swap(&mut stats.by_cat, &mut stats.alt_by_cat);
            for child in children.iter_mut() {
                child.swap_measure();
            }
            children.sort_by_key(|child| std::cmp::Reverse(child.size));
        }
    }

    #[inline]
    pub fn stats(&self) -> Stats {
        match &self.kind {
            NodeKind::Dir { stats, .. } => **stats,
            NodeKind::File => {
                let mut s = Stats::default();
                s.by_cat[self.cat as usize] = self.size;
                s.alt_by_cat[self.cat as usize] = self.alt_size;
                s.files = 1;
                s
            }
        }
    }

    #[inline]
    pub fn file_count(&self) -> u64 {
        match &self.kind {
            NodeKind::Dir { stats, .. } => stats.files,
            NodeKind::File => 1,
        }
    }

    #[inline]
    pub fn dir_count(&self) -> u64 {
        match &self.kind {
            NodeKind::Dir { stats, .. } => stats.dirs,
            NodeKind::File => 0,
        }
    }
}

pub enum Message {
    Progress(usize, u64, String),
    Done {
        root: Node,
        count: usize,
        root_path: PathBuf,
        skipped_paths: Vec<String>,
    },
    Failed(Text),
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct Info {
    pub name: String,
    pub path: String,
    pub size: u64,
    pub pct: f32,
    pub dir: bool,
    pub cat: Cat,
    pub idx: Vec<usize>,
}

pub enum Action {
    Navigate(Vec<usize>),
    OpenFile(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Map,
    List,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortColumn {
    Name,
    Extension,
    FileCount,
    Size,
    Percentage,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortOrder {
    Ascending,
    Descending,
}

/// Nomi che iniziano con un punto: nascosti per convenzione su macOS e Linux.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// Filtro condiviso da mappa, elenco e navigazione da tastiera.
pub fn is_visible(name: &str, query_lower: &str, show_hidden: bool) -> bool {
    (show_hidden || !is_hidden(name))
        && (query_lower.is_empty() || name.to_lowercase().contains(query_lower))
}

/// Verifica che un percorso di indici esista ancora nell'albero.
pub fn path_exists(root: &Node, idx: &[usize]) -> bool {
    let mut cur = root;
    for &i in idx {
        match cur.children().get(i) {
            Some(n) => cur = n,
            None => return false,
        }
    }
    true
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

pub fn truncate(s: &str, max: usize) -> String {
    if max < 4 {
        return String::new();
    }
    if s.chars().count() <= max {
        return s.into();
    }
    format!("{}…", s.chars().take(max - 1).collect::<String>())
}

pub fn node_at<'a>(root: &'a Node, path: &[usize]) -> &'a Node {
    let mut node = root;
    for &i in path {
        node = &node.children()[i];
    }
    node
}

/// Ricostruisce il percorso assoluto di qualsiasi nodo nell'albero a partire dal `root_path`.
pub fn path_at(root_path: &Path, root: &Node, idx: &[usize]) -> PathBuf {
    let mut p = root_path.to_path_buf();
    let mut cur = root;
    for &i in idx {
        cur = &cur.children()[i];
        p.push(&cur.name);
    }
    p
}

/// Nomi lungo un percorso di indici: restano validi quando i figli cambiano ordine.
pub fn names_at(root: &Node, idx: &[usize]) -> Vec<String> {
    let mut names = Vec::with_capacity(idx.len());
    let mut cur = root;
    for &i in idx {
        let Some(child) = cur.children().get(i) else {
            break;
        };
        names.push(child.name.clone());
        cur = child;
    }
    names
}

/// Indici corrispondenti ai nomi, fino all'ultimo elemento ancora esistente.
pub fn resolve_names(root: &Node, names: &[String]) -> Vec<usize> {
    let mut idx = Vec::with_capacity(names.len());
    let mut cur = root;
    for name in names {
        let Some(i) = cur.children().iter().position(|c| c.name == *name) else {
            break;
        };
        idx.push(i);
        cur = &cur.children()[i];
    }
    idx
}

/// Elementi da mostrare nella cartella `base`. Senza ricerca sono i figli diretti;
/// altrimenti ogni discendente corrispondente, dal più grande. Una cartella che
/// corrisponde rappresenta anche il suo contenuto, così nulla è contato due volte.
pub fn visible_items(
    root: &Node,
    base: &[usize],
    query_lower: &str,
    show_hidden: bool,
) -> Vec<Vec<usize>> {
    fn collect<'a>(
        node: &'a Node,
        path: &mut Vec<usize>,
        query: &str,
        show_hidden: bool,
        out: &mut Vec<(&'a Node, Vec<usize>)>,
    ) {
        for (i, child) in node.children().iter().enumerate() {
            if !show_hidden && is_hidden(&child.name) {
                continue;
            }
            path.push(i);
            if is_visible(&child.name, query, show_hidden) {
                out.push((child, path.clone()));
            } else {
                collect(child, path, query, show_hidden, out);
            }
            path.pop();
        }
    }
    let mut out = Vec::new();
    let mut path = base.to_vec();
    collect(
        node_at(root, base),
        &mut path,
        query_lower,
        show_hidden,
        &mut out,
    );
    if !query_lower.is_empty() {
        out.sort_by_key(|(node, _)| std::cmp::Reverse(node.size));
    }
    out.into_iter().map(|(_, path)| path).collect()
}

#[derive(Default)]
struct Removed {
    size: u64,
    alt_size: u64,
    stats: Stats,
}

impl Removed {
    fn add(&mut self, other: &Removed) {
        self.size += other.size;
        self.alt_size += other.alt_size;
        self.stats.add(&other.stats);
    }
}

/// Rimuove i nodi indicati aggiornando dimensioni, statistiche e ordinamento di
/// tutti gli antenati, cosi' la mappa resta coerente senza riscansionare.
/// Gli indici salvati in precedenza non sono più validi.
pub fn remove_nodes(root: &mut Node, mut paths: Vec<Vec<usize>>) {
    fn remove(node: &mut Node, depth: usize, paths: &[Vec<usize>]) -> Removed {
        let mut total = Removed::default();
        let NodeKind::Dir { children, stats } = &mut node.kind else {
            return total;
        };
        let mut gone = std::collections::HashSet::new();
        for group in paths.chunk_by(|a, b| a[depth] == b[depth]) {
            let index = group[0][depth];
            let Some(child) = children.get_mut(index) else {
                continue;
            };
            // Con i percorsi ordinati, quello più corto del gruppo è il primo.
            if group[0].len() == depth + 1 {
                gone.insert(index);
                total.add(&Removed {
                    size: child.size,
                    alt_size: child.alt_size,
                    stats: child.stats(),
                });
            } else {
                total.add(&remove(child, depth + 1, group));
            }
        }
        let mut index = 0;
        children.retain(|_| {
            index += 1;
            !gone.contains(&(index - 1))
        });
        children.sort_by_key(|child| std::cmp::Reverse(child.size));
        stats.subtract(&total.stats);
        node.size = node.size.saturating_sub(total.size);
        node.alt_size = node.alt_size.saturating_sub(total.alt_size);
        total
    }
    paths.retain(|path| !path.is_empty());
    paths.sort_unstable();
    remove(root, 0, &paths);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_sizes() {
        let lang = crate::i18n::Language::It;
        assert_eq!(lang.size(0), "0 B");
        assert_eq!(lang.size(1024), "1,0 KB");
        assert_eq!(lang.size(1024 * 1024), "1,0 MB");
    }

    #[test]
    fn pretty_counts() {
        let lang = crate::i18n::Language::It;
        assert_eq!(lang.count(0), "0");
        assert_eq!(lang.count(999), "999");
        assert_eq!(lang.count(1000), "1.000");
        assert_eq!(lang.count(1234567), "1.234.567");
    }

    #[test]
    fn truncate_strings() {
        assert_eq!(truncate("hello", 10), "hello");
        assert_eq!(truncate("hello world", 6), "hello…");
        assert_eq!(truncate("hi", 2), "");
    }

    #[test]
    fn test_cat_of() {
        assert_eq!(cat_of(Path::new("photo.JPG")), Cat::Image);
        assert_eq!(cat_of(Path::new("image.webp")), Cat::Image);
        assert_eq!(cat_of(Path::new("movie.mkv")), Cat::Video);
        assert_eq!(cat_of(Path::new("song.flac")), Cat::Audio);
        assert_eq!(cat_of(Path::new("archive.tar.gz")), Cat::Archive);
        assert_eq!(cat_of(Path::new("document.PDF")), Cat::Doc);
        assert_eq!(cat_of(Path::new("main.rs")), Cat::Code);
        assert_eq!(cat_of(Path::new("script.py")), Cat::Code);
        assert_eq!(cat_of(Path::new(".gitignore")), Cat::Other);
        assert_eq!(cat_of(Path::new("no_ext")), Cat::Other);
    }

    #[test]
    fn test_node_at_and_path_at() {
        let child = Node::new_file("child.txt".into(), 50, Cat::Doc);
        let root = Node::new_dir(
            "root".into(),
            50,
            vec![child],
            Stats {
                files: 1,
                dirs: 1,
                by_cat: [0, 0, 0, 0, 0, 50, 0, 0],
                ..Stats::default()
            },
        );
        assert_eq!(node_at(&root, &[]).name, "root");
        assert_eq!(node_at(&root, &[0]).name, "child.txt");
        assert_eq!(
            path_at(Path::new("/test"), &root, &[0]),
            PathBuf::from("/test/child.txt")
        );
    }

    #[test]
    fn test_sorting_columns() {
        let f1 = Node::new_file("b.txt".into(), 100, Cat::Doc);
        let f2 = Node::new_file("a.zip".into(), 300, Cat::Archive);
        let f3 = Node::new_file("c.rs".into(), 50, Cat::Code);
        let mut list = [&f1, &f2, &f3];

        // Ordine per dimensione decrescente
        list.sort_by_key(|n| std::cmp::Reverse(n.size));
        assert_eq!(list[0].name, "a.zip");
        assert_eq!(list[1].name, "b.txt");
        assert_eq!(list[2].name, "c.rs");

        // Ordine alfabetico per nome
        list.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(list[0].name, "a.zip");
        assert_eq!(list[1].name, "b.txt");
        assert_eq!(list[2].name, "c.rs");
    }

    #[test]
    fn remove_nodes_updates_ancestors() {
        let big = Node::new_file("big.mp4".into(), 70, Cat::Video);
        let small = Node::new_file("small.bin".into(), 30, Cat::Other);
        let mut root = Node::new_dir(
            "root".into(),
            100,
            vec![big, small],
            Stats {
                by_cat: [0, 0, 70, 0, 0, 0, 0, 30],
                files: 2,
                dirs: 1,
                ..Stats::default()
            },
        );
        remove_nodes(&mut root, vec![vec![0]]);
        assert_eq!(root.size, 30);
        assert_eq!(root.file_count(), 1);
        assert_eq!(root.stats().by_cat[Cat::Video as usize], 0);
        assert_eq!(root.stats().by_cat[Cat::Other as usize], 30);
        assert_eq!(root.children().len(), 1);
        assert_eq!(root.children()[0].name, "small.bin");
    }

    fn dir(name: &str, children: Vec<Node>) -> Node {
        let mut stats = Stats {
            dirs: 1,
            ..Stats::default()
        };
        children.iter().for_each(|child| stats.add(&child.stats()));
        let size = children.iter().map(|child| child.size).sum();
        Node::new_dir(name.into(), size, children, stats)
    }

    fn names(node: &Node) -> Vec<&str> {
        node.children().iter().map(|c| c.name.as_str()).collect()
    }

    #[test]
    fn removal_keeps_every_level_sorted_and_handles_nested_paths() {
        let file = |name: &str, size| Node::new_file(name.into(), size, Cat::Other);
        let mut root = dir(
            "root",
            vec![
                dir("big", vec![file("huge", 90), file("tiny", 1)]),
                file("mid", 50),
                file("small", 5),
            ],
        );
        // Il secondo percorso è dentro un altro già rimosso solo nella seconda chiamata.
        remove_nodes(&mut root, vec![vec![2], vec![0, 0]]);
        assert_eq!(names(&root), ["mid", "big"]);
        assert_eq!((root.size, root.alt_size, root.file_count()), (51, 51, 2));
        remove_nodes(&mut root, vec![vec![1, 0], vec![1], vec![7]]);
        assert_eq!(names(&root), ["mid"]);
        assert_eq!((root.size, root.file_count(), root.dir_count()), (50, 1, 1));
    }

    #[test]
    fn swapping_measure_reorders_and_is_reversible() {
        let mut root = dir(
            "root",
            vec![
                Node::new_measured_file("sparse".into(), 100, 1, Cat::Other),
                Node::new_measured_file("dense".into(), 10, 12, Cat::Doc),
            ],
        );
        root.swap_measure();
        assert_eq!(names(&root), ["dense", "sparse"]);
        assert_eq!(root.size, 13);
        assert_eq!(root.stats().by_cat[Cat::Doc as usize], 12);
        root.swap_measure();
        assert_eq!(names(&root), ["sparse", "dense"]);
        assert_eq!(root.size, 110);
    }

    #[test]
    fn search_reaches_subfolders_without_double_counting() {
        let file = |name: &str, size| Node::new_file(name.into(), size, Cat::Other);
        let root = dir(
            "root",
            vec![
                dir("logs", vec![file("a.log", 60)]),
                dir("src", vec![dir("deep", vec![file("b.LOG", 40)])]),
                dir(".cache", vec![file("c.log", 30)]),
                file("z.txt", 1),
            ],
        );
        assert_eq!(visible_items(&root, &[], "", true).len(), 4);
        assert_eq!(visible_items(&root, &[], "", false).len(), 3);
        assert_eq!(
            visible_items(&root, &[], "log", false),
            vec![vec![0], vec![1, 0, 0]]
        );
        assert_eq!(visible_items(&root, &[1], "log", true), vec![vec![1, 0, 0]]);
        assert_eq!(visible_items(&root, &[], "log", true).len(), 3);
    }
}
