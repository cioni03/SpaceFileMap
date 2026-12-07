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
    pub files: u64,
    pub dirs: u64,
    pub skipped: u64,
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
    pub size: u64,
    pub cat: Cat,
    pub kind: NodeKind,
}

impl Node {
    pub fn new_file(name: String, size: u64, cat: Cat) -> Self {
        Self {
            name,
            size,
            cat,
            kind: NodeKind::File,
        }
    }

    pub fn new_dir(name: String, size: u64, children: Vec<Node>, stats: Stats) -> Self {
        Self {
            name,
            size,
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

    #[inline]
    #[allow(dead_code)]
    pub fn children_mut(&mut self) -> &mut [Node] {
        match &mut self.kind {
            NodeKind::Dir { children, .. } => children,
            NodeKind::File => &mut [],
        }
    }

    #[inline]
    pub fn stats(&self) -> Stats {
        match &self.kind {
            NodeKind::Dir { stats, .. } => **stats,
            NodeKind::File => {
                let mut s = Stats::default();
                s.by_cat[self.cat as usize] = self.size;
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

pub fn subtract_stats(stats: &mut Stats, other: &Stats) {
    stats.files = stats.files.saturating_sub(other.files);
    stats.dirs = stats.dirs.saturating_sub(other.dirs);
    stats.skipped = stats.skipped.saturating_sub(other.skipped);
    for c in 0..8 {
        stats.by_cat[c] = stats.by_cat[c].saturating_sub(other.by_cat[c]);
    }
}

/// Rimuove il nodo indicato dall'albero aggiornando dimensioni e statistiche
/// di tutti gli antenati, cosi' la mappa resta coerente senza riscansionare.
pub fn remove_child(root: &mut Node, idx: &[usize]) {
    if idx.is_empty() {
        return;
    }
    let last = *idx.last().unwrap();
    let (size, stats) = {
        let mut cur = &*root;
        for &i in &idx[..idx.len() - 1] {
            let Some(n) = cur.children().get(i) else {
                return;
            };
            cur = n;
        }
        let Some(child) = cur.children().get(last) else {
            return;
        };
        (child.size, child.stats())
    };

    let mut cur = root;
    for &i in &idx[..idx.len() - 1] {
        cur.size = cur.size.saturating_sub(size);
        if let NodeKind::Dir {
            stats: dir_stats, ..
        } = &mut cur.kind
        {
            subtract_stats(dir_stats, &stats);
        }
        cur = match &mut cur.kind {
            NodeKind::Dir { children, .. } => &mut children[i],
            NodeKind::File => return,
        };
    }
    cur.size = cur.size.saturating_sub(size);
    if let NodeKind::Dir {
        children,
        stats: dir_stats,
    } = &mut cur.kind
    {
        subtract_stats(dir_stats, &stats);
        if last < children.len() {
            children.remove(last);
        }
    }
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
    fn remove_child_updates_ancestors() {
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
        remove_child(&mut root, &[0]);
        assert_eq!(root.size, 30);
        assert_eq!(root.file_count(), 1);
        assert_eq!(root.stats().by_cat[Cat::Video as usize], 0);
        assert_eq!(root.stats().by_cat[Cat::Other as usize], 30);
        assert_eq!(root.children().len(), 1);
        assert_eq!(root.children()[0].name, "small.bin");
    }
}
