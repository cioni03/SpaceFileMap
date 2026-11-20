use crate::{
    model::{
        fmt_pct, node_at, path_at, pretty_count, pretty_size, truncate, Action, Cat, Info, Node,
        SortColumn, SortOrder, CATS,
    },
    platform::{copy_file_to_clipboard, reveal_in_file_manager, PASTE_HINT, REVEAL_LABEL},
    treemap::squarify,
    ui::{
        components::{fit_chars, paint_folder_icon, tile_text},
        theme::{sb, DIM, HOVER_ROW, MAP_BG, PANEL, RED, STROKE, TEXT},
    },
};
use eframe::egui::{
    self, Align, Align2, Button, Color32, CursorIcon, FontId, Id, Layout, Pos2, Rect, RichText,
    ScrollArea, Sense, Stroke, StrokeKind, Vec2,
};
use std::path::{Path, PathBuf};

pub struct FrameOutput {
    pub hover: Option<Info>,
    pub selected: Option<Info>,
    pub action: Option<Action>,
    pub copy: Option<String>,
    pub status: Option<String>,
    pub delete: Option<Info>,
}

pub struct MapCtx<'a> {
    pub ui: &'a mut egui::Ui,
    pub root_path: &'a Path,
    pub root: &'a Node,
    pub hover: &'a mut Option<Info>,
    pub selected: &'a mut Option<Info>,
    pub action: &'a mut Option<Action>,
    pub copy: &'a mut Option<String>,
    pub status: &'a mut Option<String>,
    pub delete: &'a mut Option<Info>,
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
    _ui: &mut egui::Ui,
    resp: &egui::Response,
    root_path: &Path,
    root: &Node,
    idx: &[usize],
    action: &mut Option<Action>,
    copy: &mut Option<String>,
    status: &mut Option<String>,
    delete: &mut Option<Info>,
) {
    let child = node_at(root, idx);
    let child_path = path_at(root_path, root, idx);
    let is_dir = child.is_dir();

    resp.context_menu(|ui| {
        ui.style_mut().visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
        if ui.button(if is_dir { "Entra" } else { "Apri" }).clicked() {
            *action = Some(if is_dir {
                Action::Navigate(idx.to_vec())
            } else {
                Action::OpenFile(child_path.clone())
            });
            ui.close();
        }
        if ui
            .button(if is_dir {
                "Copia cartella"
            } else {
                "Copia file"
            })
            .clicked()
        {
            if copy_file_to_clipboard(&child_path) {
                *status = Some(PASTE_HINT.to_string());
            } else {
                *copy = Some(child_path.display().to_string());
            }
            ui.close();
        }
        if ui.button(REVEAL_LABEL).clicked() {
            reveal_in_file_manager(&child_path);
            ui.close();
        }
        if ui.button("Copia percorso").clicked() {
            *copy = Some(child_path.display().to_string());
            ui.close();
        }
        ui.separator();
        if ui
            .button(
                RichText::new(if is_dir {
                    "Elimina cartella…"
                } else {
                    "Elimina file…"
                })
                .color(RED),
            )
            .clicked()
        {
            *delete = Some(info_for(root_path, root, 0.0, idx));
            ui.close();
        }
    });
}

const CLUSTER_INDEX: usize = usize::MAX;

pub fn draw_map(
    ui: &mut egui::Ui,
    root_path: &Path,
    root: &Node,
    base: &[usize],
    search_query: &str,
    out: &mut FrameOutput,
) {
    let node = node_at(root, base);
    let size = ui.available_size();
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(size.x.max(120.0), size.y.max(160.0)),
        Sense::hover(),
    );
    let p = ui.painter();
    p.rect_filled(rect, 12.0f32, MAP_BG);
    p.rect_stroke(
        rect,
        12.0f32,
        Stroke::new(1.0_f32, STROKE),
        StrokeKind::Inside,
    );

    let query = search_query.trim().to_lowercase();
    let filtered_items: Vec<(usize, u64)> = node
        .children()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.size > 0 && (query.is_empty() || c.name.to_lowercase().contains(&query)))
        .map(|(i, c)| (i, c.size))
        .collect();

    if filtered_items.is_empty() {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            if query.is_empty() {
                "Cartella vuota oppure senza file leggibili"
            } else {
                "Nessun elemento corrispondente alla ricerca"
            },
            FontId::proportional(13.0),
            DIM,
        );
        return;
    }

    // Clusterizzazione: se ci sono più di 45 elementi, aggrega i più piccoli
    let (items, cluster_info) = if filtered_items.len() > 45 {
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
        root_path,
        root,
        hover: &mut out.hover,
        selected: &mut out.selected,
        action: &mut out.action,
        copy: &mut out.copy,
        status: &mut out.status,
        delete: &mut out.delete,
    };
    let inner = rect.shrink(5.0);
    for (child_idx, seg) in squarify(inner, &items) {
        if child_idx == CLUSTER_INDEX {
            if let Some((count, total_sz)) = cluster_info {
                draw_cluster_tile(&mut ctx, node, seg.shrink(0.8), count, total_sz);
            }
        } else {
            let mut path = base.to_vec();
            path.push(child_idx);
            draw_tile(&mut ctx, node, child_idx, seg.shrink(0.8), path, 0);
        }
    }
}

fn draw_cluster_tile(ctx: &mut MapCtx, parent: &Node, tile: Rect, count: usize, cluster_size: u64) {
    if tile.width() < 4.0 || tile.height() < 4.0 {
        return;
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
        resp.clone().on_hover_text(format!(
            "+{} altri elementi minori\n{} totali · {}% della cartella",
            count,
            pretty_size(cluster_size),
            fmt_pct(pct as f64)
        ));
    }

    if tile.width() > 50.0 && tile.height() > 22.0 {
        tile_text(
            ctx.ui.painter(),
            tile.min + Vec2::new(6.0, 4.0),
            Align2::LEFT_TOP,
            &format!("+{} altri", count),
            FontId::proportional(11.0),
            Color32::WHITE,
        );
    }
    if tile.width() > 60.0 && tile.height() > 38.0 {
        tile_text(
            ctx.ui.painter(),
            tile.min + Vec2::new(6.0, 19.0),
            Align2::LEFT_TOP,
            &format!("{} · {}%", pretty_size(cluster_size), fmt_pct(pct as f64)),
            FontId::proportional(10.0),
            Color32::from_white_alpha(200),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_tile(
    ctx: &mut MapCtx,
    parent: &Node,
    child_idx: usize,
    tile: Rect,
    path: Vec<usize>,
    depth: u32,
) {
    if depth > 6 || tile.width() < 2.0 || tile.height() < 2.0 {
        return;
    }
    let child = &parent.children()[child_idx];
    let pct = if parent.size > 0 {
        child.size as f32 * 100.0 / parent.size as f32
    } else {
        0.0
    };
    let id = Id::new(("tile", &path));
    let mut color = child.cat.color();
    if depth > 0 {
        color = color.gamma_multiply((1.0 - 0.07 * depth as f32).max(0.62));
    }

    let kids: Vec<(usize, u64)> = child
        .children()
        .iter()
        .enumerate()
        .filter(|(_, c)| c.size > 0)
        .map(|(i, c)| (i, c.size))
        .collect();
    let can_subdivide =
        child.is_dir() && !kids.is_empty() && tile.width() >= 26.0 && tile.height() >= 34.0;

    let full_path = path_at(ctx.root_path, ctx.root, &path);

    if can_subdivide {
        let strip_h = if tile.height() > 56.0 { 17.0 } else { 15.0 };
        let strip = Rect::from_min_max(tile.min, Pos2::new(tile.max.x, tile.min.y + strip_h));
        let content =
            Rect::from_min_max(Pos2::new(tile.min.x, tile.min.y + strip_h + 1.0), tile.max);

        let resp = ctx.ui.interact(tile, id, Sense::click());
        ctx.ui
            .painter()
            .rect_filled(tile, 3.5f32, color.gamma_multiply(0.34));
        ctx.ui
            .painter()
            .rect_filled(strip, 3.5f32, color.gamma_multiply(0.95));
        if resp.hovered() {
            ctx.ui.painter().rect_stroke(
                tile,
                3.5,
                Stroke::new(1.4_f32, Color32::WHITE),
                StrokeKind::Inside,
            );
            *ctx.hover = Some(info_for(ctx.root_path, ctx.root, pct, &path));
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
            resp.clone().on_hover_text(format!(
                "{}\n{} · {}% della cartella\n{}",
                child.name,
                pretty_size(child.size),
                fmt_pct(pct as f64),
                full_path.display()
            ));
        }
        if resp.clicked() {
            *ctx.selected = Some(info_for(ctx.root_path, ctx.root, pct, &path));
            *ctx.action = Some(Action::Navigate(path.clone()));
        }
        item_context_menu(
            ctx.ui,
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
            tile_text(
                ctx.ui.painter(),
                strip.min + Vec2::new(6.0, strip_h * 0.5),
                Align2::LEFT_CENTER,
                &truncate(&child.name, fit_chars(strip.width(), 11.0)),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
        for (grand_idx, seg) in squarify(content, &kids) {
            let mut sub = path.clone();
            sub.push(grand_idx);
            draw_tile(ctx, child, grand_idx, seg.shrink(0.7), sub, depth + 1);
        }
    } else {
        let resp = ctx.ui.interact(tile, id, Sense::click());
        let fill = if resp.hovered() {
            color.gamma_multiply(1.28)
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
            *ctx.hover = Some(info_for(ctx.root_path, ctx.root, pct, &path));
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
            resp.clone().on_hover_text(format!(
                "{}\n{} · {}% della cartella\n{}",
                child.name,
                pretty_size(child.size),
                fmt_pct(pct as f64),
                full_path.display()
            ));
        }
        if resp.clicked() {
            *ctx.selected = Some(info_for(ctx.root_path, ctx.root, pct, &path));
            *ctx.action = Some(if child.is_dir() {
                Action::Navigate(path.clone())
            } else {
                Action::OpenFile(full_path.clone())
            });
        }
        item_context_menu(
            ctx.ui,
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
                tile.min + Vec2::new(6.0, 5.0),
                Align2::LEFT_TOP,
                &truncate(&child.name, fit_chars(tile.width(), 11.0)),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
        if tile.width() > 60.0 && tile.height() > 42.0 {
            tile_text(
                ctx.ui.painter(),
                tile.min + Vec2::new(6.0, 20.0),
                Align2::LEFT_TOP,
                &format!("{} · {}%", pretty_size(child.size), fmt_pct(pct as f64)),
                FontId::proportional(10.0),
                Color32::from_white_alpha(215),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_list(
    ui: &mut egui::Ui,
    root_path: &Path,
    root: &Node,
    base: &[usize],
    search_query: &str,
    sort_col: &mut SortColumn,
    sort_order: &mut SortOrder,
    out: &mut FrameOutput,
) {
    let node = node_at(root, base);
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width();
            let col_pct = 52.0f32;
            let col_size = 92.0f32;
            let col_files = 58.0f32;
            let gap = 12.0f32;
            let right = width - 12.0;
            let x_pct = right;
            let x_size = right - col_pct - gap;
            let x_files = x_size - col_size - gap;
            let x_ext = x_files - col_files - gap;
            let x_name = 30.0f32;
            let name_zone = (x_ext - gap - x_name).max(60.0);

            // Intestazioni interattive e ordinabili
            let (hr, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());

            let mut header_btn =
                |text: &str, col: SortColumn, align: Align2, x_pos: f32, is_right_aligned: bool| {
                    let is_active = *sort_col == col;
                    let arrow = if is_active {
                        if *sort_order == SortOrder::Ascending {
                            " ▲"
                        } else {
                            " ▼"
                        }
                    } else {
                        ""
                    };
                    let label = format!("{text}{arrow}");
                    let font = if is_active {
                        sb(11.0)
                    } else {
                        FontId::proportional(11.0)
                    };
                    let pos = if is_right_aligned {
                        hr.right_center() + Vec2::new(-(width - x_pos), 0.0)
                    } else {
                        hr.left_center() + Vec2::new(x_pos, 0.0)
                    };
                    let rect = match align {
                        Align2::RIGHT_CENTER => Rect::from_min_max(
                            Pos2::new(pos.x - 70.0, hr.min.y),
                            Pos2::new(pos.x, hr.max.y),
                        ),
                        Align2::LEFT_CENTER => Rect::from_min_max(
                            Pos2::new(pos.x, hr.min.y),
                            Pos2::new(pos.x + 80.0, hr.max.y),
                        ),
                        _ => Rect::from_center_size(pos, Vec2::new(60.0, 18.0)),
                    };
                    let resp = ui.allocate_rect(rect, Sense::click());
                    let color = if is_active || resp.hovered() {
                        TEXT
                    } else {
                        DIM
                    };
                    ui.painter().text(pos, align, &label, font, color);
                    if resp.hovered() {
                        resp.clone().on_hover_cursor(CursorIcon::PointingHand);
                    }
                    if resp.clicked() {
                        if *sort_col == col {
                            *sort_order = match *sort_order {
                                SortOrder::Ascending => SortOrder::Descending,
                                SortOrder::Descending => SortOrder::Ascending,
                            };
                        } else {
                            *sort_col = col;
                            *sort_order = if col == SortColumn::Name || col == SortColumn::Extension
                            {
                                SortOrder::Ascending
                            } else {
                                SortOrder::Descending
                            };
                        }
                    }
                };

            header_btn("Nome", SortColumn::Name, Align2::LEFT_CENTER, x_name, false);
            header_btn(
                "Est",
                SortColumn::Extension,
                Align2::RIGHT_CENTER,
                x_ext,
                true,
            );
            header_btn(
                "File",
                SortColumn::FileCount,
                Align2::RIGHT_CENTER,
                x_files,
                true,
            );
            header_btn(
                "Dimensione",
                SortColumn::Size,
                Align2::RIGHT_CENTER,
                x_size,
                true,
            );
            header_btn(
                "%",
                SortColumn::Percentage,
                Align2::RIGHT_CENTER,
                x_pct,
                true,
            );

            ui.add_space(4.0);

            // Filtro e ordinamento
            let query = search_query.trim().to_lowercase();
            let mut items: Vec<(usize, &Node)> = node
                .children()
                .iter()
                .enumerate()
                .filter(|(_, c)| query.is_empty() || c.name.to_lowercase().contains(&query))
                .collect();

            if items.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Nessun elemento corrispondente alla ricerca.")
                            .size(13.0)
                            .color(DIM),
                    );
                });
                return;
            }

            items.sort_by(|a, b| {
                let ord = match sort_col {
                    SortColumn::Name => a.1.name.to_lowercase().cmp(&b.1.name.to_lowercase()),
                    SortColumn::Extension => {
                        let ext_a = Path::new(&a.1.name)
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("");
                        let ext_b = Path::new(&b.1.name)
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or("");
                        ext_a.cmp(ext_b).then_with(|| a.1.name.cmp(&b.1.name))
                    }
                    SortColumn::FileCount => a.1.file_count().cmp(&b.1.file_count()),
                    SortColumn::Size | SortColumn::Percentage => a.1.size.cmp(&b.1.size),
                };
                match sort_order {
                    SortOrder::Ascending => ord,
                    SortOrder::Descending => ord.reverse(),
                }
            });

            let max_size = items.iter().map(|(_, c)| c.size).max().unwrap_or(1).max(1);

            for (orig_idx, child) in items {
                let pct = if node.size > 0 {
                    child.size as f64 * 100.0 / node.size as f64
                } else {
                    0.0
                };
                let resp = ui.add_sized(
                    [width, 30.0],
                    Button::new(RichText::new(" ").size(12.0))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE),
                );
                let r = resp.rect;
                let p = ui.painter();

                let frac = child.size as f32 / max_size as f32;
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
                p.text(
                    r.left_center() + Vec2::new(x_name, 0.0),
                    Align2::LEFT_CENTER,
                    truncate(
                        &format!("{}{}", child.name, if child.is_dir() { "  ›" } else { "" }),
                        fit_chars(name_zone, 12.5),
                    ),
                    if child.is_dir() {
                        sb(12.5)
                    } else {
                        FontId::proportional(12.5)
                    },
                    TEXT,
                );
                p.text(
                    r.right_center() + Vec2::new(-(width - x_ext), 0.0),
                    Align2::RIGHT_CENTER,
                    if child.is_dir() {
                        "—".to_string()
                    } else {
                        Path::new(&child.name)
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| truncate(&e.to_uppercase(), 4))
                            .unwrap_or_else(|| "—".into())
                    },
                    FontId::proportional(11.0),
                    DIM,
                );
                p.text(
                    r.right_center() + Vec2::new(-(width - x_files), 0.0),
                    Align2::RIGHT_CENTER,
                    if child.is_dir() {
                        pretty_count(child.file_count())
                    } else {
                        "—".into()
                    },
                    FontId::proportional(11.0),
                    DIM,
                );
                p.text(
                    r.right_center() + Vec2::new(-(width - x_size), 0.0),
                    Align2::RIGHT_CENTER,
                    pretty_size(child.size),
                    FontId::proportional(12.0),
                    TEXT,
                );
                p.text(
                    r.right_center() + Vec2::new(-(width - x_pct), 0.0),
                    Align2::RIGHT_CENTER,
                    format!("{}%", fmt_pct(pct)),
                    FontId::proportional(11.5),
                    DIM,
                );
                let mut v = base.to_vec();
                v.push(orig_idx);
                if resp.hovered() {
                    resp.clone().on_hover_cursor(CursorIcon::PointingHand);
                    out.hover = Some(info_for(root_path, root, pct as f32, &v));
                }
                if resp.clicked() {
                    out.selected = Some(info_for(root_path, root, pct as f32, &v));
                    let child_path = path_at(root_path, root, &v);
                    out.action = Some(if child.is_dir() {
                        Action::Navigate(v.clone())
                    } else {
                        Action::OpenFile(child_path)
                    });
                }
                let mut action_local = out.action.take();
                let mut copy_local = out.copy.take();
                let mut status_local = out.status.take();
                let mut delete_local = out.delete.take();
                item_context_menu(
                    ui,
                    &resp,
                    root_path,
                    root,
                    &v,
                    &mut action_local,
                    &mut copy_local,
                    &mut status_local,
                    &mut delete_local,
                );
                out.action = action_local;
                out.copy = copy_local;
                out.status = status_local;
                out.delete = delete_local;
            }
        });
}

pub fn draw_composition(ui: &mut egui::Ui, node: &Node) {
    let stats = node.stats();
    let mut rows: Vec<(Cat, u64)> = CATS
        .iter()
        .map(|&c| (c, stats.by_cat[c as usize]))
        .filter(|(_, size)| *size > 0)
        .collect();
    rows.sort_unstable_by_key(|a| std::cmp::Reverse(a.1));
    if rows.is_empty() {
        ui.label(RichText::new("Nessun contenuto.").size(12.5).color(DIM));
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
            ui.label(RichText::new(cat.label()).size(12.5).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{}%", fmt_pct(pct)))
                        .size(11.5)
                        .color(DIM),
                );
                ui.add_space(10.0);
                ui.label(RichText::new(pretty_size(size)).font(sb(12.0)).color(TEXT));
            });
        });
    }
}

pub fn draw_top_items(
    ui: &mut egui::Ui,
    root_path: &Path,
    root: &Node,
    base: &[usize],
    out: &mut FrameOutput,
) {
    let node = node_at(root, base);
    for (i, child) in node.children().iter().take(7).enumerate() {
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
        let r = resp.rect;
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(r, 6.0f32, HOVER_ROW);
        }
        p.circle_filled(
            r.left_center() + Vec2::new(6.0, 0.0),
            4.0,
            child.cat.color(),
        );
        p.text(
            r.left_center() + Vec2::new(18.0, 0.0),
            Align2::LEFT_CENTER,
            truncate(&child.name, 26),
            FontId::proportional(12.0),
            TEXT,
        );
        p.text(
            r.right_center(),
            Align2::RIGHT_CENTER,
            pretty_size(child.size),
            FontId::proportional(11.5),
            DIM,
        );
        let mut idx = base.to_vec();
        idx.push(i);
        if resp.hovered() {
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
            out.hover = Some(info_for(root_path, root, pct, &idx));
        }
        if resp.clicked() {
            out.selected = Some(info_for(root_path, root, pct, &idx));
            let child_path = path_at(root_path, root, &idx);
            out.action = Some(if child.is_dir() {
                Action::Navigate(idx.clone())
            } else {
                Action::OpenFile(child_path)
            });
        }
        item_context_menu(
            ui,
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

pub fn draw_details(ui: &mut egui::Ui, info: Option<&Info>, out: &mut FrameOutput) {
    let Some(info) = info else {
        ui.label(
            RichText::new(
                "Passa il mouse sulla mappa o seleziona un elemento per vedere i dettagli.",
            )
            .size(12.0)
            .color(DIM),
        );
        return;
    };
    let w = ui.available_width();

    let (r1, _) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
    ui.painter().circle_filled(
        r1.left_center() + Vec2::new(6.0, 0.0),
        5.0,
        info.cat.color(),
    );
    ui.painter().text(
        r1.left_center() + Vec2::new(18.0, 0.0),
        Align2::LEFT_CENTER,
        truncate(&info.name, fit_chars(w - 24.0, 13.0)),
        sb(13.0),
        TEXT,
    );

    let (r2, _) = ui.allocate_exact_size(Vec2::new(w, 15.0), Sense::hover());
    ui.painter().text(
        r2.left_center(),
        Align2::LEFT_CENTER,
        format!(
            "{} · {} · {}%",
            if info.dir { "Cartella" } else { "File" },
            info.cat.label().to_lowercase(),
            fmt_pct(info.pct as f64)
        ),
        FontId::proportional(11.5),
        DIM,
    );
    ui.painter().text(
        r2.right_center(),
        Align2::RIGHT_CENTER,
        pretty_size(info.size),
        sb(12.5),
        TEXT,
    );
    ui.add_space(2.0);

    let galley = ui
        .painter()
        .layout(info.path.clone(), FontId::proportional(11.0), DIM, w - 2.0);
    let gh = galley.size().y;
    let (r3, _) = ui.allocate_exact_size(Vec2::new(w, gh + 1.0), Sense::hover());
    ui.painter().galley(r3.min, galley, Color32::WHITE);

    ui.add_space(8.0);

    let labels = [
        if info.dir { "Entra" } else { "Apri" },
        if info.dir {
            "Copia cartella"
        } else {
            "Copia file"
        },
        "Mostra",
        "Copia percorso",
    ];
    let widths: Vec<f32> = labels
        .iter()
        .map(|t| {
            ui.painter()
                .layout(
                    t.to_string(),
                    FontId::proportional(12.0),
                    TEXT,
                    f32::INFINITY,
                )
                .size()
                .x
                + 22.0
        })
        .collect();
    let mut rows: Vec<Vec<usize>> = vec![];
    let mut cur: Vec<usize> = vec![];
    let mut cur_w = 0.0f32;
    for (i, bw) in widths.iter().enumerate() {
        if cur_w + bw > w - 4.0 && !cur.is_empty() {
            rows.push(std::mem::take(&mut cur));
            cur_w = 0.0;
        }
        cur.push(i);
        cur_w += bw + 6.0;
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    let mut clicked: Option<usize> = None;
    for row in rows {
        ui.horizontal(|ui| {
            for i in row {
                let resp = ui.add(
                    Button::new(RichText::new(labels[i]).size(12.0).color(TEXT))
                        .fill(PANEL)
                        .stroke(Stroke::new(1.0_f32, STROKE))
                        .min_size(Vec2::new(widths[i], 26.0)),
                );
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
    }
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
                out.status = Some(PASTE_HINT.to_string());
            } else {
                out.copy = Some(info.path.clone());
            }
        }
        Some(2) => reveal_in_file_manager(PathBuf::from(&info.path).as_path()),
        Some(3) => out.copy = Some(info.path.clone()),
        _ => {}
    }
}
