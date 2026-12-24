//! Esportazione del report di scansione in CSV o JSON.

use crate::model::{Cat, Node};
use serde::{ser::SerializeStruct, Serialize, Serializer};
use std::{
    io::{self, Write},
    path::Path,
};

fn cat_name(cat: Cat) -> &'static str {
    match cat {
        Cat::Folder => "folder",
        Cat::Image => "image",
        Cat::Video => "video",
        Cat::Audio => "audio",
        Cat::Archive => "archive",
        Cat::Doc => "document",
        Cat::Code => "code",
        Cat::Other => "other",
    }
}

/// Protegge dalla "CSV injection": i fogli di calcolo eseguono le celle che
/// iniziano con = + - @, quindi le neutralizziamo prima di scriverle.
fn csv_field(value: &str) -> String {
    let neutral = matches!(
        value.chars().next(),
        Some('=' | '+' | '-' | '@' | '\t' | '\r')
    );
    let text = if neutral {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", text.replace('"', "\"\""))
}

fn csv_rows(out: &mut impl Write, path: &Path, node: &Node) -> io::Result<()> {
    writeln!(
        out,
        "{},{},{},{},{}",
        csv_field(&path.display().to_string()),
        if node.is_dir() { "folder" } else { "file" },
        cat_name(node.cat),
        node.size,
        node.file_count()
    )?;
    for child in node.children() {
        csv_rows(out, &path.join(&child.name), child)?;
    }
    Ok(())
}

/// Scrive l'albero a partire da `node` come CSV (percorso, tipo, categoria, byte, file).
pub fn write_csv(out: &mut impl Write, path: &Path, node: &Node) -> io::Result<()> {
    writeln!(out, "path,type,category,bytes,files")?;
    csv_rows(out, path, node)
}

struct Tree<'a>(&'a Node);

impl Serialize for Tree<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let node = self.0;
        let mut state = serializer.serialize_struct("Node", 5)?;
        state.serialize_field("name", &node.name)?;
        state.serialize_field("type", if node.is_dir() { "folder" } else { "file" })?;
        state.serialize_field("category", cat_name(node.cat))?;
        state.serialize_field("bytes", &node.size)?;
        if node.is_dir() {
            let children: Vec<Tree> = node.children().iter().map(Tree).collect();
            state.serialize_field("children", &children)?;
        }
        state.end()
    }
}

/// Scrive l'albero a partire da `node` come JSON annidato.
pub fn write_json(out: &mut impl Write, node: &Node) -> io::Result<()> {
    serde_json::to_writer_pretty(out, &Tree(node)).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Stats;

    fn sample() -> Node {
        Node::new_dir(
            "root".into(),
            30,
            vec![
                Node::new_file("=cmd.txt".into(), 20, Cat::Doc),
                Node::new_file("a \"quoted\".png".into(), 10, Cat::Image),
            ],
            Stats {
                files: 2,
                dirs: 1,
                ..Stats::default()
            },
        )
    }

    #[test]
    fn csv_neutralizes_formulas_and_escapes_quotes() {
        let mut out = Vec::new();
        write_csv(&mut out, Path::new("/r"), &sample()).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.starts_with("path,type,category,bytes,files\n"));
        // Il separatore dipende dal sistema.
        let quoted = Path::new("/r").join("a \"\"quoted\"\".png");
        assert!(text.contains(&format!("\"{}\",file,image,10,1", quoted.display())));
        assert_eq!(csv_field("=cmd"), "\"'=cmd\"");
    }

    #[test]
    fn json_is_nested() {
        let mut out = Vec::new();
        write_json(&mut out, &sample()).unwrap();
        let value: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(value["children"].as_array().unwrap().len(), 2);
        assert_eq!(value["bytes"], 30);
    }
}
