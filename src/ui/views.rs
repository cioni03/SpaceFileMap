use super::language;
use crate::{
    i18n::{Language, Text},
    model::{is_visible, node_at, path_at, Action, Cat, Info, Node, SortColumn, SortOrder, CATS},
    platform::{copy_file_to_clipboard, reveal_in_file_manager, PASTE_KEY, REVEAL_KEY},
    treemap::squarify,
    ui::{
        components::{cell_text, line_galley, paint_folder_icon, tile_text},
        theme::{sb, CONTROL_H, DIM, HOVER_ROW, MAP_BG, PANEL, RED, STROKE, TEXT},
    },
};
use eframe::egui::{
    self, Align, Align2, Button, Color32, CursorIcon, FontId, Id, Label, Layout, Pos2, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, Vec2,
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

#[derive(Default)]
pub struct FrameOutput {
    pub selected: Option<Info>,
    pub action: Option<Action>,
    pub copy: Option<String>,
    pub status: Option<Text>,
    pub delete: Option<Info>,
    pub show_list: bool,
    pub deselect: bool,
    /// Elemento da aggiungere o togliere dalla selezione multipla (Cmd/Ctrl+clic).
    pub toggle: Option<Vec<usize>>,
}

/// Opzioni di visualizzazione condivise da mappa ed elenco.
#[derive(Clone, Copy)]
pub struct ViewOpts<'a> {
    pub show_hidden: bool,
    pub multi: &'a BTreeSet<Vec<usize>>,
}

/// Clic con Cmd (macOS) o Ctrl (Windows/Linux): gestisce la selezione multipla.
fn multi_click(resp: &egui::Response) -> bool {
    resp.clicked() && resp.ctx.input(|i| i.modifiers.command)
}

pub struct MapCtx<'a> {
    pub ui: &'a mut egui::Ui,
    pub lang: Language,
    pub root_path: &'a Path,
    pub root: &'a Node,
    pub selected: &'a mut Option<Info>,
    pub active_selection: Option<&'a [usize]>,
    pub action: &'a mut Option<Action>,
    pub copy: &'a mut Option<String>,
    pub status: &'a mut Option<Text>,
    pub delete: &'a mut Option<Info>,
    pub toggle: &'a mut Option<Vec<usize>>,
    pub opts: ViewOpts<'a>,
}

pub fn info_for(root_path: &Path, root: &Node, pct: f32, idx: &[usize]) -> Info {
    let child = node_at(root, idx);
    let path = path_at(root_path, root, idx);
    Info {
        name: child.name.clone(),
        path: path.display().to_string(),
        size: child.size,
        pct,
        dir: child.is_dir(),
        cat: child.cat,
        idx: idx.to_vec(),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn item_context_menu(
    lang: Language,
    resp: &egui::Response,
    root_path: &Path,
    root: &Node,
    idx: &[usize],
    action: &mut Option<Action>,
    copy: &mut Option<String>,
    status: &mut Option<Text>,
    delete: &mut Option<Info>,
) {
    let child = node_at(root, idx);
    let child_path = path_at(root_path, root, idx);
    let is_dir = child.is_dir();

    resp.context_menu(|ui| {
        ui.style_mut().visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
        if ui
            .button(lang.t(if is_dir {
                "actions.enter"
            } else {
                "actions.open"
            }))
            .clicked()
        {
            *action = Some(if is_dir {
                Action::Navigate(idx.to_vec())
            } else {
                Action::OpenFile(child_path.clone())
            });
            ui.close();
        }
        if ui
            .button(lang.t(if is_dir {
                "actions.copyFolder"
            } else {
                "actions.copyFile"
            }))
            .clicked()
        {
            if copy_file_to_clipboard(&child_path) {
                *status = Some(PASTE_KEY.into());
            } else {
                *copy = Some(child_path.display().to_string());
            }
            ui.close();
        }
        if ui.button(lang.t(REVEAL_KEY)).clicked() {
            reveal_in_file_manager(&child_path);
            ui.close();
        }
        if ui.button(lang.t("actions.copyPath")).clicked() {
            *copy = Some(child_path.display().to_string());
            ui.close();
        }
        ui.separator();
        if ui
            .button(
                RichText::new(lang.t(if is_dir {
                    "trash.deleteFolder"
                } else {
                    "trash.deleteFile"
                }))
                .color(RED),
            )
            .clicked()
        {
            *delete = Some(info_for(root_path, root, 0.0, idx));
            ui.close();
        }
    });
}

/// Testo chiaro o scuro, secondo quale si legge meglio sul riempimento (almeno 4,5:1).
fn ink(fill: Color32) -> Color32 {
    let [r, g, b, _] = egui::Rgba::from(fill).to_array();
    if 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.179 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

/// Colore opaco di un riquadro. Le cartelle sono più scure, così il testo resta
/// chiaro a ogni livello.
fn tile_color(cat: Cat, depth: u32) -> Color32 {
    let base = if cat == Cat::Folder { 0.8 } else { 1.0 };
    let fade = (1.0 - 0.07 * depth as f32).max(0.62);
    MAP_BG.blend(cat.color().gamma_multiply(base * fade))
}

const CLUSTER_INDEX: usize = usize::MAX;

#[allow(clippy::too_many_arguments)]
pub fn draw_map(
    ui: &mut egui::Ui,
    root_path: &Path,
    root: &Node,
    base: &[usize],
    items: &[Vec<usize>],
    searching: bool,
    selected: Option<&[usize]>,
    opts: ViewOpts,
    out: &mut FrameOutput,
) {
    let lang = language(ui.ctx());
    let node = node_at(root, base);
    let (rect, _) = ui.allocate_exact_size(ui.available_size().max(Vec2::ZERO), Sense::hover());
    if rect.width() < 12.0 || rect.height() < 12.0 {
        return;
    }
    let p = ui.painter();
    p.rect_filled(rect, 12.0f32, MAP_BG);
    p.rect_stroke(
        rect,
        12.0f32,
        Stroke::new(1.0_f32, STROKE),
        StrokeKind::Inside,
    );

    let filtered_items: Vec<(usize, u64)> = items
        .iter()
        .enumerate()
        .map(|(i, path)| (i, node_at(root, path).size))
        .filter(|(_, size)| *size > 0)
        .collect();

    if filtered_items.is_empty() {
        ui.place(
            rect.shrink(6.0),
            Label::new(
                RichText::new(lang.t(if searching {
                    "map.noResults"
                } else {
                    "map.empty"
                }))
                .size(13.0)
                .color(DIM),
            )
            .wrap()
            .halign(Align::Center),
        );
        return;
    }

    // Clusterizzazione: se ci sono più di 45 elementi, aggrega i più piccoli
    let (tiles, cluster_info) = if filtered_items.len() > 45 {
        let mut top: Vec<(usize, u64)> = filtered_items[..35].to_vec();
        let cluster_sum: u64 = filtered_items[35..].iter().map(|(_, s)| *s).sum();
        let cluster_count = filtered_items.len() - 35;
        if cluster_sum > 0 {
            top.push((CLUSTER_INDEX, cluster_sum));
        }
        (top, Some((cluster_count, cluster_sum)))
    } else {
        (filtered_items, None)
    };

    let mut ctx = MapCtx {
        ui,
        lang,
        root_path,
        root,
        selected: &mut out.selected,
        active_selection: selected,
        action: &mut out.action,
        copy: &mut out.copy,
        status: &mut out.status,
        delete: &mut out.delete,
        toggle: &mut out.toggle,
        opts,
    };
    let inner = rect.shrink(5.0);
    for (child_idx, seg) in squarify(inner, &tiles) {
        if child_idx == CLUSTER_INDEX {
            if let Some((count, total_sz)) = cluster_info {
                out.show_list |=
                    draw_cluster_tile(&mut ctx, node, seg.shrink(0.8), count, total_sz);
            }
        } else {
            let path = items[child_idx].clone();
            let child = node_at(root, &path);
            draw_tile(&mut ctx, node.size, child, seg.shrink(0.8), path, 0);
        }
    }
}

fn draw_cluster_tile(
    ctx: &mut MapCtx,
    parent: &Node,
    tile: Rect,
    count: usize,
    cluster_size: u64,
) -> bool {
    let lang = ctx.lang;
    if tile.width() < 4.0 || tile.height() < 4.0 {
        return false;
    }
    let pct = if parent.size > 0 {
        cluster_size as f32 * 100.0 / parent.size as f32
    } else {
        0.0
    };
    let id = Id::new(("cluster_tile", parent.name.as_str(), count));
    let color = Color32::from_rgb(50, 62, 88);

    let resp = ctx.ui.interact(tile, id, Sense::click());
    let fill = if resp.hovered() {
        color.gamma_multiply(1.3)
    } else {
        color
    };
    ctx.ui.painter().rect_filled(tile, 3.5f32, fill);
    if resp.hovered() {
        ctx.ui.painter().rect_stroke(
            tile,
            3.5,
            Stroke::new(1.4_f32, Color32::WHITE),
            StrokeKind::Inside,
        );
        let items = lang.plural("map.clusterItems", count as u64);
        let share = folder_share(lang, cluster_size, pct);
        resp.clone()
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(lang.format("map.clusterHint", &[("items", &items), ("share", &share)]));
    }

    if tile.width() > 50.0 && tile.height() > 22.0 {
        tile_text(
            ctx.ui.painter(),
            tile,
            tile.min + Vec2::new(6.0, 4.0),
            Align2::LEFT_TOP,
            &lang.plural("map.clusterLabel", count as u64),
            FontId::proportional(12.0),
            Color32::WHITE,
        );
    }
    if tile.width() > 60.0 && tile.height() > 38.0 {
        tile_text(
            ctx.ui.painter(),
            tile,
            tile.min + Vec2::new(6.0, 20.0),
            Align2::LEFT_TOP,
            &format!(
                "{} · {}%",
                lang.size(cluster_size),
                lang.decimal(pct as f64)
            ),
            FontId::proportional(12.0),
            Color32::WHITE,
        );
    }
    resp.clicked()
}

fn folder_share(lang: Language, size: u64, pct: f32) -> String {
    lang.format(
        "map.folderShare",
        &[
            ("size", &lang.size(size)),
            ("percent", &lang.decimal(pct as f64)),
        ],
    )
}

/// Tooltip della mappa: nome, quota sul genitore, quota sul totale, contenuto e percorso.
fn tile_tooltip(lang: Language, child: &Node, pct: f32, total: u64, path: &Path) -> String {
    let of_total = if total > 0 {
        child.size as f64 * 100.0 / total as f64
    } else {
        0.0
    };
    let mut lines = vec![child.name.clone(), folder_share(lang, child.size, pct)];
    lines.push(lang.format("map.ofTotal", &[("percent", &lang.decimal(of_total))]));
    if child.is_dir() {
        lines.push(format!(
            "{}  ·  {}",
            lang.plural("dashboard.files", child.file_count()),
            lang.plural("dashboard.folders", child.dir_count().saturating_sub(1))
        ));
    }
    lines.push(path.display().to_string());
    lines.join("\n")
}

#[allow(clippy::too_many_arguments)]
pub fn draw_tile(
    ctx: &mut MapCtx,
    parent_size: u64,
    child: &Node,
    tile: Rect,
    path: Vec<usize>,
    depth: u32,
) {
    let lang = ctx.lang;
    if depth > 6 || tile.width() < 2.0 || tile.height() < 2.0 {
        return;
    }
    let pct = if parent_size > 0 {
        child.size as f32 * 100.0 / parent_size as f32
    } else {
        0.0
    };
    let id = Id::new(("tile", &path));
    let is_multi = ctx.opts.multi.contains(&path);
    let is_selected = ctx.active_selection == Some(path.as_slice()) || is_multi;
    let color = tile_color(child.cat, depth);
    let text_color = ink(color);

    let kids: Vec<(usize, u64)> = child
        .children()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.size > 0 && is_visible(&c.name, "", ctx.opts.show_hidden))
        .map(|(i, c)| (i, c.size))
        .collect();
    let can_subdivide =
        child.is_dir() && !kids.is_empty() && tile.width() >= 26.0 && tile.height() >= 34.0;

    let full_path = path_at(ctx.root_path, ctx.root, &path);

    if can_subdivide {
        let strip_h = if tile.height() > 56.0 { 19.0 } else { 17.0 };
        let strip = Rect::from_min_max(tile.min, Pos2::new(tile.max.x, tile.min.y + strip_h));
        let content =
            Rect::from_min_max(Pos2::new(tile.min.x, tile.min.y + strip_h + 1.0), tile.max);

        let resp = ctx.ui.interact(strip, id, Sense::click());
        ctx.ui
            .painter()
            .rect_filled(tile, 3.5f32, color.gamma_multiply(0.34));
        ctx.ui.painter().rect_filled(strip, 3.5f32, color);
        let outlined = resp.hovered() || resp.has_focus() || is_selected;
        if resp.hovered() {
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
            resp.clone()
                .on_hover_text(tile_tooltip(lang, child, pct, ctx.root.size, &full_path));
        }
        if multi_click(&resp) {
            *ctx.toggle = Some(path.clone());
        } else if resp.clicked() || resp.secondary_clicked() {
            *ctx.selected = Some(info_for(ctx.root_path, ctx.root, pct, &path));
        }
        if !multi_click(&resp) && should_open(&resp, is_selected) {
            *ctx.action = Some(Action::Navigate(path.clone()));
        }
        item_context_menu(
            lang,
            &resp,
            ctx.root_path,
            ctx.root,
            &path,
            ctx.action,
            ctx.copy,
            ctx.status,
            ctx.delete,
        );

        if strip.width() > 34.0 {
            // La dimensione compare solo se al nome resta abbastanza spazio.
            let font = FontId::proportional(12.0);
            let p = ctx.ui.painter();
            let size = line_galley(
                p,
                &lang.size(child.size),
                font.clone(),
                text_color,
                f32::INFINITY,
            );
            let mut name = strip;
            if strip.width() - size.size().x > 80.0 {
                let pos = Pos2::new(
                    strip.right() - size.size().x - 6.0,
                    strip.center().y - size.size().y * 0.5,
                );
                name.max.x = pos.x - 4.0;
                p.galley(pos, size, text_color);
            }
            tile_text(
                p,
                name,
                name.min + Vec2::new(6.0, strip_h * 0.5),
                Align2::LEFT_CENTER,
                &child.name,
                font,
                text_color,
            );
        }
        for (grand_idx, seg) in squarify(content, &kids) {
            let mut sub = path.clone();
            sub.push(grand_idx);
            let grandchild = &child.children()[grand_idx];
            draw_tile(ctx, child.size, grandchild, seg.shrink(0.7), sub, depth + 1);
        }
        // Dopo il contenuto, che altrimenti coprirebbe il bordo.
        if outlined {
            ctx.ui.painter().rect_stroke(
                tile,
                3.5,
                Stroke::new(if is_selected { 2.0_f32 } else { 1.4 }, Color32::WHITE),
                StrokeKind::Inside,
            );
        }
    } else {
        let resp = ctx.ui.interact(tile, id, Sense::click());
        let fill = if resp.hovered() {
            // Schiarisce meno sotto il testo bianco, per non perdere contrasto.
            color.gamma_multiply(if text_color == Color32::WHITE {
                1.12
            } else {
                1.28
            })
        } else {
            color
        };
        ctx.ui.painter().rect_filled(tile, 3.5f32, fill);
        if resp.hovered() || resp.has_focus() || is_selected {
            ctx.ui.painter().rect_stroke(
                tile,
                3.5,
                Stroke::new(1.4_f32, Color32::WHITE),
                StrokeKind::Inside,
            );
        }
        if resp.hovered() {
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
            resp.clone()
                .on_hover_text(tile_tooltip(lang, child, pct, ctx.root.size, &full_path));
        }
        let toggled = multi_click(&resp);
        if toggled {
            *ctx.toggle = Some(path.clone());
        } else if resp.clicked() || resp.secondary_clicked() {
            *ctx.selected = Some(info_for(ctx.root_path, ctx.root, pct, &path));
        }
        if !toggled && should_open(&resp, is_selected) {
            *ctx.action = Some(if child.is_dir() {
                Action::Navigate(path.clone())
            } else {
                Action::OpenFile(full_path)
            });
        }
        item_context_menu(
            lang,
            &resp,
            ctx.root_path,
            ctx.root,
            &path,
            ctx.action,
            ctx.copy,
            ctx.status,
            ctx.delete,
        );

        if tile.width() > 46.0 && tile.height() > 24.0 {
            tile_text(
                ctx.ui.painter(),
                tile,
                tile.min + Vec2::new(6.0, 5.0),
                Align2::LEFT_TOP,
                &child.name,
                FontId::proportional(12.0),
                text_color,
            );
        }
        if tile.width() > 60.0 && tile.height() > 42.0 {
            tile_text(
                ctx.ui.painter(),
                tile,
                tile.min + Vec2::new(6.0, 21.0),
                Align2::LEFT_TOP,
                &format!("{} · {}%", lang.size(child.size), lang.decimal(pct as f64)),
                FontId::proportional(12.0),
                text_color,
            );
        }
    }
}

fn should_open(resp: &egui::Response, already_selected: bool) -> bool {
    // egui counts consecutive clicks even when they land on different widgets.
    (already_selected && (resp.double_clicked() || resp.triple_clicked()))
        || (resp.clicked()
            && resp.has_focus()
            && resp.ctx.input(|i| i.key_pressed(egui::Key::Enter)))
}

const LIST_COLUMNS: [(SortColumn, &str, f32); 5] = [
    (SortColumn::Name, "list.name", 0.0),
    (SortColumn::Extension, "list.type", 65.0),
    (SortColumn::FileCount, "list.files", 76.0),
    (SortColumn::Size, "list.size", 108.0),
    (SortColumn::Percentage, "list.percent", 70.0),
];

fn list_columns(
    rect: Rect,
    compact: bool,
) -> impl Iterator<Item = (SortColumn, &'static str, Rect)> {
    let fixed = if compact { 178.0 } else { 319.0 };
    let mut left = rect.left();
    LIST_COLUMNS
        .into_iter()
        .filter_map(move |(col, label, width)| {
            if compact && matches!(col, SortColumn::Extension | SortColumn::FileCount) {
                return None;
            }
            let width = if col == SortColumn::Name {
                (rect.width() - fixed).max(0.0)
            } else {
                width
            };
            let cell = Rect::from_min_max(
                Pos2::new(left, rect.top()),
                Pos2::new(left + width, rect.bottom()),
            );
            left += width;
            Some((col, label, cell))
        })
}

fn sort_by_column(col: SortColumn, sort_col: &mut SortColumn, sort_order: &mut SortOrder) {
    *sort_order = if *sort_col == col {
        match *sort_order {
            SortOrder::Ascending => SortOrder::Descending,
            SortOrder::Descending => SortOrder::Ascending,
        }
    } else if matches!(col, SortColumn::Name | SortColumn::Extension) {
        SortOrder::Ascending
    } else {
        SortOrder::Descending
    };
    *sort_col = col;
}

/// Posizioni in `items` nell'ordine scelto per l'elenco.
pub fn sort_items(
    root: &Node,
    items: &[Vec<usize>],
    sort_col: SortColumn,
    sort_order: SortOrder,
) -> Vec<usize> {
    let nodes: Vec<&Node> = items.iter().map(|path| node_at(root, path)).collect();
    let mut order: Vec<usize> = (0..items.len()).collect();
    match sort_col {
        SortColumn::Name => order.sort_by_cached_key(|&i| nodes[i].name.to_lowercase()),
        SortColumn::Extension => order.sort_by_cached_key(|&i| {
            let name = nodes[i].name.to_lowercase();
            let extension = Path::new(&name)
                .extension()
                .map(|ext| ext.to_string_lossy().into_owned())
                .unwrap_or_default();
            (extension, name)
        }),
        SortColumn::FileCount => order.sort_by_key(|&i| nodes[i].file_count()),
        SortColumn::Size | SortColumn::Percentage => order.sort_by_key(|&i| nodes[i].size),
    }
    if sort_order == SortOrder::Descending {
        order.reverse();
    }
    order
}

#[allow(clippy::too_many_arguments)]
pub fn draw_list(
    ui: &mut egui::Ui,
    root_path: &Path,
    root: &Node,
    base: &[usize],
    items: &[Vec<usize>],
    order: &[usize],
    searching: bool,
    sort_col: &mut SortColumn,
    sort_order: &mut SortOrder,
    selected: Option<&[usize]>,
    opts: ViewOpts,
    scroll_to_selected: bool,
    out: &mut FrameOutput,
) {
    let lang = language(ui.ctx());
    let node = node_at(root, base);
    // Riserva lo spazio della scrollbar anche nell’intestazione, per allinearla alle righe.
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    let width = (ui.available_width() - ui.spacing().scroll.allocated_width()).max(0.0);
    let compact = width < 430.0;
    if compact {
        let sort_label = LIST_COLUMNS
            .iter()
            .find(|(col, _, _)| col == sort_col)
            .unwrap()
            .1;
        ui.menu_button(
            lang.format(
                "list.sortBy",
                &[
                    ("column", lang.t(sort_label)),
                    (
                        "arrow",
                        if *sort_order == SortOrder::Ascending {
                            "↑"
                        } else {
                            "↓"
                        },
                    ),
                ],
            ),
            |ui| {
                for (col, label, _) in LIST_COLUMNS {
                    if ui
                        .selectable_label(*sort_col == col, lang.t(label))
                        .clicked()
                    {
                        sort_by_column(col, sort_col, sort_order);
                        ui.close();
                    }
                }
            },
        );
    }
    let (header, _) = ui.allocate_exact_size(Vec2::new(width, 30.0), Sense::hover());
    ui.painter().rect_filled(header, 6.0, PANEL);
    for (col, label, cell) in list_columns(header, compact) {
        let label = lang.t(label);
        let active = *sort_col == col;
        let label = if active {
            format!(
                "{label} {}",
                if *sort_order == SortOrder::Ascending {
                    "↑"
                } else {
                    "↓"
                }
            )
        } else {
            label.to_owned()
        };
        let resp = ui.interact(
            cell,
            ui.make_persistent_id(("sort", col as u8)),
            Sense::click(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, &label)
        });
        if active || resp.hovered() || resp.has_focus() {
            ui.painter()
                .rect_filled(cell.shrink2(Vec2::splat(1.0)), 5.0, HOVER_ROW);
        }
        cell_text(
            ui.painter(),
            cell.shrink2(Vec2::new(8.0, 0.0)),
            col != SortColumn::Name,
            &label,
            sb(12.0),
            if active || resp.hovered() { TEXT } else { DIM },
        );
        if resp.clicked() {
            sort_by_column(col, sort_col, sort_order);
        }
    }
    ui.add_space(4.0);

    if items.is_empty() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(lang.t(if searching {
                    "list.noResults"
                } else {
                    "list.empty"
                }))
                .size(13.0)
                .color(DIM),
            );
        });
        return;
    }

    // `items` parte sempre dal più grande.
    let max_size = node_at(root, &items[0]).size.max(1);
    let scroll_row = selected
        .filter(|_| scroll_to_selected)
        .and_then(|idx| order.iter().position(|&i| items[i] == idx));

    ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .auto_shrink([false, false])
        .show_rows(ui, 32.0, order.len(), |ui, range| {
            let first_row = range.start;
            if let Some(row) = scroll_row {
                let step = 32.0 + ui.spacing().item_spacing.y;
                let top = ui.max_rect().top() + (row as f32 - first_row as f32) * step;
                let target =
                    Rect::from_min_size(Pos2::new(ui.max_rect().left(), top), Vec2::new(1.0, 32.0));
                ui.scroll_to_rect(target, None);
            }
            for (offset, &item) in order[range].iter().enumerate() {
                let v = &items[item];
                let child = node_at(root, v);
                let pct = if node.size > 0 {
                    child.size as f64 * 100.0 / node.size as f64
                } else {
                    0.0
                };
                let (r, _) = ui.allocate_exact_size(Vec2::new(width, 32.0), Sense::hover());
                let resp = ui.interact(r, ui.make_persistent_id(("list_row", v)), Sense::click());
                resp.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &child.name)
                });
                let p = ui.painter();
                let is_selected = selected == Some(v.as_slice()) || opts.multi.contains(v);
                if resp.hovered() || resp.has_focus() || is_selected {
                    p.rect_filled(r, 5.0, HOVER_ROW);
                } else if (first_row + offset) % 2 == 0 {
                    p.rect_filled(r, 5.0, PANEL);
                }

                let frac = child.size as f32 / max_size as f32;
                let name_zone = list_columns(r, compact).next().unwrap().2.width() - 16.0;
                let bar_w = (name_zone * frac).max(if child.size > 0 { 2.0 } else { 0.0 });
                if bar_w > 0.0 {
                    let bar = Rect::from_min_size(
                        r.left_top() + Vec2::new(8.0, 3.0),
                        Vec2::new(bar_w, r.height() - 6.0),
                    );
                    let strength = if child.is_dir() { 0.42 } else { 0.26 };
                    p.rect_filled(bar, 5.0f32, child.cat.color().gamma_multiply(strength));
                }

                if child.is_dir() {
                    paint_folder_icon(
                        p,
                        r.left_center() + Vec2::new(15.0, 0.0),
                        child.cat.color().gamma_multiply(1.25),
                    );
                } else {
                    p.circle_filled(
                        r.left_center() + Vec2::new(15.0, 0.0),
                        4.0,
                        child.cat.color(),
                    );
                }
                for (col, _, mut cell) in list_columns(r, compact) {
                    cell.max.x -= 8.0;
                    let is_name = col == SortColumn::Name;
                    let text = match col {
                        SortColumn::Name => {
                            cell.min.x += 30.0;
                            // I risultati della ricerca possono stare in sottocartelle.
                            if v.len() > base.len() + 1 {
                                let parent = &v[base.len()..v.len() - 1];
                                let folder = path_at(Path::new(""), node, parent);
                                format!("{}  ·  {}", child.name, folder.display())
                            } else {
                                child.name.clone()
                            }
                        }
                        SortColumn::Extension if !child.is_dir() => Path::new(&child.name)
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(str::to_uppercase)
                            .unwrap_or_else(|| "—".into()),
                        SortColumn::FileCount if child.is_dir() => lang.count(child.file_count()),
                        SortColumn::Size => lang.size(child.size),
                        SortColumn::Percentage => format!("{}%", lang.decimal(pct)),
                        _ => "—".into(),
                    };
                    cell_text(
                        p,
                        cell,
                        !is_name,
                        &text,
                        if is_name && child.is_dir() {
                            sb(13.0)
                        } else {
                            FontId::proportional(12.0)
                        },
                        if is_name || col == SortColumn::Size {
                            TEXT
                        } else {
                            DIM
                        },
                    );
                }
                if resp.hovered() {
                    resp.clone()
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(&child.name);
                }
                let toggled = multi_click(&resp);
                if toggled {
                    out.toggle = Some(v.clone());
                } else if resp.clicked() || resp.secondary_clicked() {
                    out.selected = Some(info_for(root_path, root, pct as f32, v));
                }
                if !toggled && should_open(&resp, is_selected) {
                    out.action = Some(if child.is_dir() {
                        Action::Navigate(v.clone())
                    } else {
                        Action::OpenFile(path_at(root_path, root, v))
                    });
                }
                item_context_menu(
                    lang,
                    &resp,
                    root_path,
                    root,
                    v,
                    &mut out.action,
                    &mut out.copy,
                    &mut out.status,
                    &mut out.delete,
                );
            }
        });
}

pub fn draw_composition(ui: &mut egui::Ui, node: &Node) {
    let lang = language(ui.ctx());
    let stats = node.stats();
    let mut rows: Vec<(Cat, u64)> = CATS
        .iter()
        .map(|&c| (c, stats.by_cat[c as usize]))
        .filter(|(_, size)| *size > 0)
        .collect();
    rows.sort_unstable_by_key(|a| std::cmp::Reverse(a.1));
    if rows.is_empty() {
        ui.label(
            RichText::new(lang.t("inspector.empty"))
                .size(12.5)
                .color(DIM),
        );
        return;
    }
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 5.0f32, Color32::from_rgb(24, 33, 54));
    let total = node.size.max(1) as f32;
    let mut x = rect.left();
    for &(cat, size) in &rows {
        let w = rect.width() * (size as f32 / total);
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(x, rect.min.y),
                Pos2::new((x + w).min(rect.right()), rect.max.y),
            ),
            3.0,
            cat.color(),
        );
        x += w;
    }
    ui.add_space(10.0);
    for &(cat, size) in &rows {
        let pct = size as f64 * 100.0 / total as f64;
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(Vec2::new(10.0, 16.0), Sense::hover());
            ui.painter()
                .circle_filled(dot.left_center() + Vec2::new(5.0, 0.0), 4.2, cat.color());
            ui.label(
                RichText::new(lang.t(cat.label_key()))
                    .size(12.5)
                    .color(TEXT),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{}%", lang.decimal(pct)))
                        .size(11.5)
                        .color(DIM),
                );
                ui.add_space(10.0);
                ui.label(RichText::new(lang.size(size)).font(sb(12.0)).color(TEXT));
            });
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_top_items(
    ui: &mut egui::Ui,
    root_path: &Path,
    root: &Node,
    base: &[usize],
    selected: Option<&[usize]>,
    show_hidden: bool,
    limit: usize,
    out: &mut FrameOutput,
) {
    let lang = language(ui.ctx());
    let node = node_at(root, base);
    if node.children().is_empty() {
        ui.label(RichText::new(lang.t("list.empty")).color(DIM));
    }
    let largest = node
        .children()
        .iter()
        .enumerate()
        .filter(|(_, child)| is_visible(&child.name, "", show_hidden))
        .take(limit);
    for (i, child) in largest {
        let pct = if node.size > 0 {
            child.size as f32 * 100.0 / node.size as f32
        } else {
            0.0
        };
        let width = ui.available_width();
        let resp = ui.add_sized(
            [width, 26.0],
            Button::new(RichText::new(" ").size(12.0))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE),
        );
        let mut idx = base.to_vec();
        idx.push(i);
        let is_selected = selected == Some(idx.as_slice());
        let r = resp.rect;
        let p = ui.painter();
        if resp.hovered() || is_selected {
            p.rect_filled(r, 6.0f32, HOVER_ROW);
        }
        p.circle_filled(
            r.left_center() + Vec2::new(6.0, 0.0),
            4.0,
            child.cat.color(),
        );
        let mut name_cell = r;
        name_cell.min.x += 18.0;
        name_cell.max.x -= 96.0;
        cell_text(
            p,
            name_cell,
            false,
            &child.name,
            FontId::proportional(12.0),
            TEXT,
        );
        p.text(
            r.right_center(),
            Align2::RIGHT_CENTER,
            lang.size(child.size),
            FontId::proportional(11.5),
            DIM,
        );
        if resp.hovered() {
            resp.clone()
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(&child.name);
        }
        if resp.clicked() || resp.secondary_clicked() {
            out.selected = Some(info_for(root_path, root, pct, &idx));
        }
        if should_open(&resp, is_selected) {
            out.action = Some(if child.is_dir() {
                Action::Navigate(idx.clone())
            } else {
                Action::OpenFile(path_at(root_path, root, &idx))
            });
        }
        item_context_menu(
            lang,
            &resp,
            root_path,
            root,
            &idx,
            &mut out.action,
            &mut out.copy,
            &mut out.status,
            &mut out.delete,
        );
    }
}

/// Dati della cartella aperta, mostrati quando non c’è una selezione.
pub fn draw_folder_summary(ui: &mut egui::Ui, node: &Node) {
    let lang = language(ui.ctx());
    ui.add(Label::new(RichText::new(&node.name).font(sb(15.0))).truncate())
        .on_hover_text(&node.name);
    ui.label(RichText::new(lang.size(node.size)).font(sb(19.0)));
    for text in [
        format!(
            "{}  ·  {}",
            lang.plural("dashboard.files", node.file_count()),
            lang.plural("dashboard.folders", node.dir_count().saturating_sub(1))
        ),
        lang.t("inspector.selectHint").to_owned(),
    ] {
        ui.label(RichText::new(text).size(12.0).color(DIM));
    }
}

pub fn draw_details(ui: &mut egui::Ui, info: &Info, out: &mut FrameOutput) {
    let lang = language(ui.ctx());
    // Il pulsante sta accanto a nome e dimensione: su una riga sua, alla finestra
    // minima spingerebbe le azioni fuori vista.
    let area = ui.available_rect_before_wrap();
    let close = Rect::from_min_size(
        Pos2::new(area.right() - CONTROL_H, area.top()),
        Vec2::splat(CONTROL_H),
    );
    let padding = std::mem::take(&mut ui.spacing_mut().button_padding.x);
    out.deselect |= ui
        .place(close, Button::new("×"))
        .on_hover_text(lang.t("multi.clear"))
        .clicked();
    ui.spacing_mut().button_padding.x = padding;
    ui.scope_builder(
        egui::UiBuilder::new().max_rect(area.with_max_x(close.left() - 8.0)),
        |ui| {
            ui.add(Label::new(RichText::new(&info.name).font(sb(15.0))).truncate())
                .on_hover_text(&info.name);
        },
    );
    ui.label(RichText::new(lang.size(info.size)).font(sb(19.0)));
    ui.label(
        RichText::new(if info.dir {
            format!(
                "{} · {}%",
                lang.t("inspector.folder"),
                lang.decimal(info.pct as f64)
            )
        } else {
            format!(
                "{} · {} · {}%",
                lang.t("inspector.file"),
                lang.t(info.cat.label_key()),
                lang.decimal(info.pct as f64)
            )
        })
        .size(12.0)
        .color(DIM),
    );
    ui.add(Label::new(RichText::new(&info.path).size(12.0).color(DIM)).truncate())
        .on_hover_text(&info.path);
    ui.add_space(8.0);
    let labels = [
        if info.dir {
            "actions.enter"
        } else {
            "actions.open"
        },
        if info.dir {
            "actions.copyFolder"
        } else {
            "actions.copyFile"
        },
        REVEAL_KEY,
        "actions.copyPath",
        "trash.moveEllipsis",
    ];
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        // Margini ridotti: con etichette lunghe le azioni restano su tre righe.
        ui.spacing_mut().button_padding.x = 8.0;
        for (i, label) in labels.into_iter().enumerate() {
            if ui
                .add(
                    Button::new(RichText::new(lang.t(label)).size(12.0).color(if i == 4 {
                        RED
                    } else {
                        TEXT
                    }))
                    .fill(PANEL)
                    .min_size(Vec2::new(0.0, CONTROL_H)),
                )
                .clicked()
            {
                clicked = Some(i);
            }
        }
    });
    match clicked {
        Some(0) => {
            out.action = Some(if info.dir {
                Action::Navigate(info.idx.clone())
            } else {
                Action::OpenFile(PathBuf::from(&info.path))
            });
        }
        Some(1) => {
            if copy_file_to_clipboard(PathBuf::from(&info.path).as_path()) {
                out.status = Some(PASTE_KEY.into());
            } else {
                out.copy = Some(info.path.clone());
            }
        }
        Some(2) => reveal_in_file_manager(PathBuf::from(&info.path).as_path()),
        Some(3) => out.copy = Some(info.path.clone()),
        Some(4) => out.delete = Some(info.clone()),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tile_text_is_readable_on_every_category_and_level() {
        let luminance = |color: Color32| {
            let [r, g, b, _] = egui::Rgba::from(color).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        for cat in CATS.into_iter().chain([Cat::Folder]) {
            for depth in 0..=6 {
                let fill = tile_color(cat, depth);
                let (a, b) = (luminance(fill), luminance(ink(fill)));
                let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(contrast >= 4.5, "{} {depth}: {contrast}", cat.label_key());
                if cat == Cat::Folder {
                    assert_eq!(ink(fill), Color32::WHITE);
                }
            }
        }
    }
}
