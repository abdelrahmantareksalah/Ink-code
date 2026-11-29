use egui::{
    Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Ui, Vec2,
};

use crate::sketch::SketchFont;
use crate::studio::text_tool::TextBoxSession;
use crate::studio::types::{
    ActiveColorSlot, BrushKind, PaintRibbonTab, PaintShape, PaintTool, SelectMode, ShapeStyle,
    PAINT_PALETTE_ROW1, PAINT_PALETTE_ROW2, PAINT_PALETTE_SHADES_ROW3, SIZE_PRESETS,
};

// Sleek Ink Code Dark Mode palette (matches Control / G-Code / Settings seamlessly!)
const STUDIO_TABBAR_BG: Color32 = Color32::from_rgb(20, 26, 33);
const STUDIO_RIBBON_BG: Color32 = Color32::from_rgb(25, 32, 41);
const STUDIO_SURFACE: Color32 = Color32::from_rgb(17, 22, 29);
const STUDIO_BORDER: Color32 = Color32::from_rgb(44, 56, 70);
const STUDIO_SEP: Color32 = Color32::from_rgb(46, 58, 72);
const STUDIO_TEXT: Color32 = Color32::from_rgb(225, 232, 240);
const STUDIO_MUTED: Color32 = Color32::from_rgb(132, 148, 168);
const STUDIO_DISABLED: Color32 = Color32::from_rgb(86, 98, 112);
const STUDIO_ACCENT: Color32 = Color32::from_rgb(41, 134, 204);
const STUDIO_TEAL: Color32 = Color32::from_rgb(56, 217, 169);
const STUDIO_SEL_FILL: Color32 = Color32::from_rgb(33, 74, 114);
const STUDIO_SEL_BORDER: Color32 = Color32::from_rgb(88, 174, 240);
const STUDIO_HOVER_FILL: Color32 = Color32::from_rgb(36, 46, 58);
const STUDIO_HOVER_BORDER: Color32 = Color32::from_rgb(72, 92, 114);

#[derive(Default)]
pub struct RibbonActions {
    pub undo: bool,
    pub redo: bool,
    pub clear_canvas: bool,
    pub paste_from_file: bool,
    pub paste_clipboard: bool,
    pub cut_selection: bool,
    pub copy_selection: bool,
    pub select_all: bool,
    pub invert_selection: bool,
    pub delete_selection: bool,
    pub crop_selection: bool,
    pub open_resize_skew: bool,
    pub rotate_90_cw: bool,
    pub rotate_90_ccw: bool,
    pub rotate_180: bool,
    pub flip_v: bool,
    pub flip_h: bool,
    pub zoom_in: bool,
    pub zoom_out: bool,
    pub zoom_100: bool,
    pub fit_canvas: bool,
    pub sync_to_plotter: bool,
    pub export_svg: bool,
    pub commit_text: bool,
    pub cancel_text: bool,
}

#[allow(clippy::too_many_arguments)]
pub fn draw_paint_ribbon(
    ui: &mut Ui,
    ribbon_tab: &mut PaintRibbonTab,
    tool: &mut PaintTool,
    previous_tool: &mut PaintTool,
    select_mode: &mut SelectMode,
    transparent_selection: &mut bool,
    has_selection: bool,
    has_clipboard: bool,
    brush_kind: &mut BrushKind,
    shape: &mut PaintShape,
    outline_style: &mut ShapeStyle,
    fill_style: &mut ShapeStyle,
    stroke_size: &mut u32,
    active_slot: &mut ActiveColorSlot,
    color1: &mut Color32,
    color2: &mut Color32,
    can_undo: bool,
    can_redo: bool,
    show_rulers: &mut bool,
    show_gridlines: &mut bool,
    show_status_bar: &mut bool,
    show_plotter_preview: &mut bool,
    preview_expanded: &mut bool,
    active_text: &mut Option<TextBoxSession>,
) -> RibbonActions {
    let mut actions = RibbonActions::default();

    let select_tool = |cur: &mut PaintTool, prev: &mut PaintTool, next: PaintTool| {
        if *cur != PaintTool::ColorPicker && next == PaintTool::ColorPicker {
            *prev = *cur;
        }
        *cur = next;
    };

    // =========================================================================
    // 1. SLIM DARK-MODE STUDIO SUB-BAR: [Draw] [View] | Undo/Redo/New/Import | Export/Sync/Settings Panel
    // =========================================================================
    egui::Frame::new()
        .fill(STUDIO_TABBAR_BG)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            ui.horizontal(|ui| {
                for (tab, label) in [(PaintRibbonTab::Home, "Draw"), (PaintRibbonTab::View, "View")]
                {
                    let is_active = *ribbon_tab == tab;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(48.0, 19.0), Sense::click());
                    let bg = if is_active {
                        STUDIO_RIBBON_BG
                    } else if resp.hovered() {
                        STUDIO_HOVER_FILL
                    } else {
                        Color32::TRANSPARENT
                    };
                    let border = if is_active {
                        Stroke::new(1.0_f32, STUDIO_BORDER)
                    } else {
                        Stroke::NONE
                    };
                    ui.painter().rect(rect, 3.0, bg, border, StrokeKind::Middle);
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        label,
                        FontId::proportional(11.0),
                        if is_active { Color32::WHITE } else { STUDIO_MUTED },
                    );
                    if resp.clicked() {
                        *ribbon_tab = tab;
                    }
                }

                if active_text.is_some() {
                    let (r, _) = ui.allocate_exact_size(Vec2::new(58.0, 19.0), Sense::hover());
                    ui.painter()
                        .rect_filled(r, 3.0, Color32::from_rgb(28, 62, 96));
                    ui.painter().text(
                        r.center(),
                        Align2::CENTER_CENTER,
                        "Text Box",
                        FontId::proportional(10.5),
                        STUDIO_SEL_BORDER,
                    );
                }

                ui.separator();

                if studio_icon_pill(ui, can_undo, "Undo (Ctrl+Z)", draw_undo_arrow) {
                    actions.undo = true;
                }
                if studio_icon_pill(ui, can_redo, "Redo (Ctrl+Y)", draw_redo_arrow) {
                    actions.redo = true;
                }
                if ui
                    .small_button("New")
                    .on_hover_text("Clear canvas to Background color (Ink 2)")
                    .clicked()
                {
                    actions.clear_canvas = true;
                }
                if ui
                    .small_button("Import Image / SVG")
                    .on_hover_text("Import a PNG, JPEG, or SVG as an editable object")
                    .clicked()
                {
                    actions.paste_from_file = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button("Export SVG")
                        .on_hover_text("Export current plotter vectors as .svg")
                        .clicked()
                    {
                        actions.export_svg = true;
                    }
                    if ui
                        .small_button("Sync")
                        .on_hover_text("Re-render all chunks & refresh G-Code")
                        .clicked()
                    {
                        actions.sync_to_plotter = true;
                    }
                    let prev_lbl = if !*show_plotter_preview {
                        "Show Settings"
                    } else if *preview_expanded {
                        "Compact Panel"
                    } else {
                        "Wide Panel"
                    };
                    if ui
                        .selectable_label(*show_plotter_preview && *preview_expanded, prev_lbl)
                        .clicked()
                    {
                        if !*show_plotter_preview {
                            *show_plotter_preview = true;
                            *preview_expanded = false;
                        } else {
                            *preview_expanded = !*preview_expanded;
                        }
                    }
                });
            });
        });

    // =========================================================================
    // 2. COMPACT HORIZONTALLY SCROLLABLE STUDIO RIBBON
    // =========================================================================
    egui::Frame::new()
        .fill(STUDIO_RIBBON_BG)
        .stroke(Stroke::new(1.0_f32, STUDIO_BORDER))
        .inner_margin(egui::Margin::symmetric(5, 3))
        .show(ui, |ui| {
            egui::ScrollArea::horizontal()
                .id_salt("studio_ribbon_hscroll")
                .auto_shrink([false, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
                .show(ui, |ui| match *ribbon_tab {
                    PaintRibbonTab::Home => {
                        ui.spacing_mut().item_spacing = Vec2::new(3.0, 1.0);
                        ui.horizontal(|ui| {
                            // --- 1. CLIPBOARD ---
                            ribbon_group(ui, "Clipboard", |ui| {
                                ui.horizontal(|ui| {
                                    let pid = ui.make_persistent_id("studio_paste_popup");
                                    let presp = studio_tall_btn(
                                        ui,
                                        38.0,
                                        "Paste",
                                        true,
                                        false,
                                        "Paste from clipboard or import PNG/JPG/SVG",
                                        draw_paste_icon,
                                    );
                                    if presp.clicked() {
                                        ui.memory_mut(|m| m.toggle_popup(pid));
                                    }
                                    egui::popup::popup_below_widget(
                                        ui,
                                        pid,
                                        &presp,
                                        egui::PopupCloseBehavior::CloseOnClickOutside,
                                        |ui| {
                                            ui.set_min_width(180.0);
                                            if ui
                                                .add_enabled(
                                                    has_clipboard,
                                                    egui::Button::new("Paste (Ctrl+V)"),
                                                )
                                                .clicked()
                                            {
                                                actions.paste_clipboard = true;
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                            if ui.button("Paste from file (PNG/JPG/SVG)...").clicked() {
                                                actions.paste_from_file = true;
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                        },
                                    );

                                    ui.vertical(|ui| {
                                        ui.add_space(2.0);
                                        if studio_row_btn(
                                            ui,
                                            46.0,
                                            "Cut",
                                            false,
                                            has_selection,
                                            "Cut selection (Ctrl+X)",
                                            draw_cut_glyph,
                                        ) {
                                            actions.cut_selection = true;
                                        }
                                        ui.add_space(2.0);
                                        if studio_row_btn(
                                            ui,
                                            46.0,
                                            "Copy",
                                            false,
                                            has_selection,
                                            "Copy selection (Ctrl+C)",
                                            draw_copy_glyph,
                                        ) {
                                            actions.copy_selection = true;
                                        }
                                    });
                                });
                            });

                            ribbon_divider(ui);

                            // --- 2. TRANSFORM ---
                            ribbon_group(ui, "Transform", |ui| {
                                ui.horizontal(|ui| {
                                    let sid = ui.make_persistent_id("studio_select_popup");
                                    let sresp = studio_tall_btn(
                                        ui,
                                        38.0,
                                        "Select",
                                        true,
                                        *tool == PaintTool::Select,
                                        "Select rectangular or free-form lasso region (also clicks Images/SVGs)",
                                        draw_select_icon,
                                    );
                                    if sresp.clicked() {
                                        if *tool == PaintTool::Select {
                                            ui.memory_mut(|m| m.toggle_popup(sid));
                                        } else {
                                            select_tool(tool, previous_tool, PaintTool::Select);
                                        }
                                    }
                                    if sresp.secondary_clicked() {
                                        ui.memory_mut(|m| m.toggle_popup(sid));
                                    }
                                    egui::popup::popup_below_widget(
                                        ui,
                                        sid,
                                        &sresp,
                                        egui::PopupCloseBehavior::CloseOnClickOutside,
                                        |ui| {
                                            ui.set_min_width(175.0);
                                            if ui
                                                .selectable_label(
                                                    *select_mode == SelectMode::Rectangular,
                                                    "Rectangular selection",
                                                )
                                                .clicked()
                                            {
                                                *select_mode = SelectMode::Rectangular;
                                                select_tool(tool, previous_tool, PaintTool::Select);
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                            if ui
                                                .selectable_label(
                                                    *select_mode == SelectMode::FreeForm,
                                                    "Free-form lasso",
                                                )
                                                .clicked()
                                            {
                                                *select_mode = SelectMode::FreeForm;
                                                select_tool(tool, previous_tool, PaintTool::Select);
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                            ui.separator();
                                            if ui.button("Select all (Ctrl+A)").clicked() {
                                                actions.select_all = true;
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                            if ui
                                                .add_enabled(
                                                    has_selection,
                                                    egui::Button::new("Invert colors"),
                                                )
                                                .clicked()
                                            {
                                                actions.invert_selection = true;
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                            if ui
                                                .add_enabled(
                                                    has_selection,
                                                    egui::Button::new("Delete (Del)"),
                                                )
                                                .clicked()
                                            {
                                                actions.delete_selection = true;
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                            ui.separator();
                                            ui.checkbox(
                                                transparent_selection,
                                                "Transparent selection",
                                            );
                                        },
                                    );

                                    ui.vertical(|ui| {
                                        if studio_row_btn(
                                            ui,
                                            60.0,
                                            "Crop",
                                            false,
                                            has_selection,
                                            "Crop canvas to active selection",
                                            draw_crop_glyph,
                                        ) {
                                            actions.crop_selection = true;
                                        }
                                        if studio_row_btn(
                                            ui,
                                            60.0,
                                            "Resize",
                                            false,
                                            true,
                                            "Resize & Skew canvas (Ctrl+W)",
                                            draw_resize_glyph,
                                        ) {
                                            actions.open_resize_skew = true;
                                        }
                                        let rid = ui.make_persistent_id("studio_rotate_popup");
                                        let (rrect, rresp) = ui.allocate_exact_size(
                                            Vec2::new(60.0, 14.0),
                                            Sense::click(),
                                        );
                                        paint_row_btn_visuals(
                                            ui,
                                            rrect,
                                            &rresp,
                                            "Rotate",
                                            true,
                                            true,
                                            draw_rotate_glyph,
                                        );
                                        let rresp = rresp.on_hover_text("Rotate or flip canvas");
                                        if rresp.clicked() {
                                            ui.memory_mut(|m| m.toggle_popup(rid));
                                        }
                                        egui::popup::popup_below_widget(
                                            ui,
                                            rid,
                                            &rresp,
                                            egui::PopupCloseBehavior::CloseOnClickOutside,
                                            |ui| {
                                                ui.set_min_width(145.0);
                                                if ui.button("Rotate right 90°").clicked() {
                                                    actions.rotate_90_cw = true;
                                                    ui.memory_mut(|m| m.close_popup());
                                                }
                                                if ui.button("Rotate left 90°").clicked() {
                                                    actions.rotate_90_ccw = true;
                                                    ui.memory_mut(|m| m.close_popup());
                                                }
                                                if ui.button("Rotate 180°").clicked() {
                                                    actions.rotate_180 = true;
                                                    ui.memory_mut(|m| m.close_popup());
                                                }
                                                ui.separator();
                                                if ui.button("Flip vertical").clicked() {
                                                    actions.flip_v = true;
                                                    ui.memory_mut(|m| m.close_popup());
                                                }
                                                if ui.button("Flip horizontal").clicked() {
                                                    actions.flip_h = true;
                                                    ui.memory_mut(|m| m.close_popup());
                                                }
                                            },
                                        );
                                    });
                                });
                            });

                            ribbon_divider(ui);

                            // --- 3. TOOLS (Compact 2x3 icon grid) ---
                            ribbon_group(ui, "Tools", |ui| {
                                ui.vertical(|ui| {
                                    ui.add_space(1.0);
                                    ui.horizontal(|ui| {
                                        if studio_tool_cell(
                                            ui,
                                            *tool == PaintTool::Pencil,
                                            "Pencil (Left: Ink 1, Right: Ink 2)",
                                            draw_pencil_icon,
                                        ) {
                                            select_tool(tool, previous_tool, PaintTool::Pencil);
                                        }
                                        if studio_tool_cell(
                                            ui,
                                            *tool == PaintTool::FillBucket,
                                            "Fill Bucket (Left: Ink 1, Right: Ink 2)",
                                            draw_bucket_icon,
                                        ) {
                                            select_tool(tool, previous_tool, PaintTool::FillBucket);
                                        }
                                        if studio_tool_cell(
                                            ui,
                                            *tool == PaintTool::Text,
                                            "Text (Click canvas to type with fonts)",
                                            draw_text_icon,
                                        ) {
                                            select_tool(tool, previous_tool, PaintTool::Text);
                                        }
                                    });
                                    ui.add_space(2.0);
                                    ui.horizontal(|ui| {
                                        if studio_tool_cell(
                                            ui,
                                            *tool == PaintTool::Eraser,
                                            "Eraser (Left: erase, Right: Color Eraser)",
                                            draw_eraser_icon,
                                        ) {
                                            select_tool(tool, previous_tool, PaintTool::Eraser);
                                        }
                                        if studio_tool_cell(
                                            ui,
                                            *tool == PaintTool::ColorPicker,
                                            "Eyedropper (auto-returns to previous tool)",
                                            draw_eyedropper_icon,
                                        ) {
                                            select_tool(tool, previous_tool, PaintTool::ColorPicker);
                                        }
                                        if studio_tool_cell(
                                            ui,
                                            *tool == PaintTool::Magnifier,
                                            "Zoom (Left: zoom in, Right: zoom out)",
                                            draw_magnifier_icon,
                                        ) {
                                            select_tool(tool, previous_tool, PaintTool::Magnifier);
                                        }
                                    });
                                });
                            });

                            ribbon_divider(ui);

                            // --- 4. BRUSHES (All 9 textured brushes) ---
                            ribbon_group(ui, "Brushes", |ui| {
                                let bid = ui.make_persistent_id("studio_brushes_popup");
                                let bresp = studio_tall_btn(
                                    ui,
                                    44.0,
                                    "Brush",
                                    true,
                                    *tool == PaintTool::Brush,
                                    brush_kind.label(),
                                    draw_brush_icon,
                                );
                                if bresp.clicked() {
                                    select_tool(tool, previous_tool, PaintTool::Brush);
                                    ui.memory_mut(|m| m.toggle_popup(bid));
                                }
                                egui::popup::popup_below_widget(
                                    ui,
                                    bid,
                                    &bresp,
                                    egui::PopupCloseBehavior::CloseOnClickOutside,
                                    |ui| {
                                        ui.set_min_width(165.0);
                                        for b in BrushKind::ALL {
                                            if ui
                                                .selectable_label(*brush_kind == b, b.label())
                                                .clicked()
                                            {
                                                *brush_kind = b;
                                                select_tool(tool, previous_tool, PaintTool::Brush);
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                        }
                                    },
                                );
                            });

                            ribbon_divider(ui);

                            // --- 5. SHAPES (All 23 shapes + Outline & Fill) ---
                            ribbon_group(ui, "Shapes", |ui| {
                                ui.horizontal(|ui| {
                                    egui::Frame::new()
                                        .fill(STUDIO_SURFACE)
                                        .stroke(Stroke::new(1.0_f32, STUDIO_BORDER))
                                        .corner_radius(3.0)
                                        .inner_margin(egui::Margin::same(2))
                                        .show(ui, |ui| {
                                            egui::ScrollArea::vertical()
                                                .id_salt("studio_shapes_gallery")
                                                .max_height(38.0)
                                                .max_width(150.0)
                                                .show(ui, |ui| {
                                                    ui.spacing_mut().item_spacing =
                                                        Vec2::new(2.0, 2.0);
                                                    for row in PaintShape::ALL.chunks(7) {
                                                        ui.horizontal(|ui| {
                                                            for &sh in row {
                                                                let is_sel = *tool
                                                                    == PaintTool::Shape
                                                                    && *shape == sh;
                                                                if studio_shape_cell(
                                                                    ui, is_sel, sh,
                                                                ) {
                                                                    *shape = sh;
                                                                    select_tool(
                                                                        tool,
                                                                        previous_tool,
                                                                        PaintTool::Shape,
                                                                    );
                                                                }
                                                            }
                                                        });
                                                    }
                                                });
                                        });

                                    ui.vertical(|ui| {
                                        ui.add_space(1.0);
                                        ui.menu_button(
                                            RichText::new("Outline").size(10.0).color(STUDIO_TEXT),
                                            |ui| {
                                                for st in ShapeStyle::ALL {
                                                    if ui
                                                        .selectable_label(
                                                            *outline_style == st,
                                                            st.label(),
                                                        )
                                                        .clicked()
                                                    {
                                                        *outline_style = st;
                                                        ui.close_menu();
                                                    }
                                                }
                                            },
                                        );
                                        ui.add_space(1.0);
                                        ui.menu_button(
                                            RichText::new("Fill").size(10.0).color(STUDIO_TEXT),
                                            |ui| {
                                                for st in ShapeStyle::ALL {
                                                    if ui
                                                        .selectable_label(
                                                            *fill_style == st,
                                                            st.label(),
                                                        )
                                                        .clicked()
                                                    {
                                                        *fill_style = st;
                                                        ui.close_menu();
                                                    }
                                                }
                                            },
                                        );
                                    });
                                });
                            });

                            ribbon_divider(ui);

                            // --- 6. STROKE SIZE ---
                            ribbon_group(ui, "Stroke", |ui| {
                                let sz_id = ui.make_persistent_id("studio_size_popup");
                                let sz_resp = studio_tall_btn(
                                    ui,
                                    38.0,
                                    &format!("{}px", *stroke_size),
                                    true,
                                    false,
                                    "Brush & shape stroke width",
                                    draw_size_icon,
                                );
                                if sz_resp.clicked() {
                                    ui.memory_mut(|m| m.toggle_popup(sz_id));
                                }
                                egui::popup::popup_below_widget(
                                    ui,
                                    sz_id,
                                    &sz_resp,
                                    egui::PopupCloseBehavior::CloseOnClickOutside,
                                    |ui| {
                                        ui.set_min_width(135.0);
                                        for &px in &SIZE_PRESETS {
                                            let (rect, resp) = ui.allocate_exact_size(
                                                Vec2::new(125.0, 22.0),
                                                Sense::click(),
                                            );
                                            if resp.hovered() || *stroke_size == px {
                                                ui.painter().rect_filled(
                                                    rect,
                                                    3.0,
                                                    STUDIO_SEL_FILL,
                                                );
                                            }
                                            let y = rect.center().y;
                                            ui.painter().line_segment(
                                                [
                                                    Pos2::new(rect.left() + 8.0, y),
                                                    Pos2::new(rect.right() - 34.0, y),
                                                ],
                                                Stroke::new(px as f32, Color32::WHITE),
                                            );
                                            ui.painter().text(
                                                Pos2::new(rect.right() - 6.0, y),
                                                Align2::RIGHT_CENTER,
                                                format!("{px}px"),
                                                FontId::proportional(11.0),
                                                STUDIO_TEXT,
                                            );
                                            if resp.clicked() {
                                                *stroke_size = px;
                                                ui.memory_mut(|m| m.close_popup());
                                            }
                                        }
                                        ui.separator();
                                        ui.horizontal(|ui| {
                                            ui.label("Custom:");
                                            ui.add(
                                                egui::DragValue::new(stroke_size)
                                                    .range(1..=64)
                                                    .suffix(" px"),
                                            );
                                        });
                                    },
                                );
                            });

                            ribbon_divider(ui);

                            // --- 7. INK & SHADES PALETTE ---
                            ribbon_group(ui, "Ink & Shades", |ui| {
                                ui.horizontal(|ui| {
                                    draw_ink_slot(
                                        ui,
                                        "Ink 1",
                                        *color1,
                                        *active_slot == ActiveColorSlot::Color1,
                                        "Primary Ink / Outline (Left-click)",
                                        || *active_slot = ActiveColorSlot::Color1,
                                    );
                                    draw_ink_slot(
                                        ui,
                                        "Ink 2",
                                        *color2,
                                        *active_slot == ActiveColorSlot::Color2,
                                        "Paper / Fill / Eraser (Right-click)",
                                        || *active_slot = ActiveColorSlot::Color2,
                                    );

                                    ui.add_space(2.0);
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(1.5, 1.5);
                                        ui.horizontal(|ui| {
                                            for c in PAINT_PALETTE_SHADES_ROW3 {
                                                draw_dark_swatch(
                                                    ui,
                                                    c,
                                                    active_slot,
                                                    color1,
                                                    color2,
                                                );
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            for c in PAINT_PALETTE_ROW1 {
                                                draw_dark_swatch(
                                                    ui,
                                                    c,
                                                    active_slot,
                                                    color1,
                                                    color2,
                                                );
                                            }
                                        });
                                        ui.horizontal(|ui| {
                                            for c in PAINT_PALETTE_ROW2 {
                                                draw_dark_swatch(
                                                    ui,
                                                    c,
                                                    active_slot,
                                                    color1,
                                                    color2,
                                                );
                                            }
                                        });
                                    });

                                    ui.add_space(2.0);
                                    let ec_id = ui.make_persistent_id("studio_custom_color");
                                    let ec_resp = studio_tall_btn(
                                        ui,
                                        34.0,
                                        "Mix",
                                        false,
                                        false,
                                        "Custom shade / color picker",
                                        draw_color_wheel_icon,
                                    );
                                    if ec_resp.clicked() {
                                        ui.memory_mut(|m| m.toggle_popup(ec_id));
                                    }
                                    egui::popup::popup_below_widget(
                                        ui,
                                        ec_id,
                                        &ec_resp,
                                        egui::PopupCloseBehavior::CloseOnClickOutside,
                                        |ui| {
                                            let target = match *active_slot {
                                                ActiveColorSlot::Color1 => color1,
                                                ActiveColorSlot::Color2 => color2,
                                            };
                                            ui.label(RichText::new("Custom Ink / Shade").strong());
                                            ui.color_edit_button_srgba(target);
                                        },
                                    );
                                });
                            });
                        });
                    }
                    PaintRibbonTab::View => {
                        ui.horizontal(|ui| {
                            ribbon_group(ui, "Zoom", |ui| {
                                ui.horizontal(|ui| {
                                    if ui.button("Zoom In").clicked() {
                                        actions.zoom_in = true;
                                    }
                                    if ui.button("Zoom Out").clicked() {
                                        actions.zoom_out = true;
                                    }
                                    if ui.button("100%").clicked() {
                                        actions.zoom_100 = true;
                                    }
                                    if ui.button("Fit Sheet").clicked() {
                                        actions.fit_canvas = true;
                                    }
                                });
                            });
                            ribbon_divider(ui);
                            ribbon_group(ui, "Overlays", |ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(show_rulers, "Rulers");
                                    ui.checkbox(show_gridlines, "Gridlines");
                                    ui.checkbox(show_status_bar, "Status Bar");
                                });
                            });
                            ribbon_divider(ui);
                            ribbon_group(ui, "Live Preview", |ui| {
                                ui.horizontal(|ui| {
                                    ui.checkbox(show_plotter_preview, "Show Preview");
                                    ui.checkbox(preview_expanded, "50/50 Split");
                                });
                            });
                        });
                    }
                });
        });

    // Contextual Text Bar (only visible when placing text)
    if let Some(tb) = active_text.as_mut() {
        egui::Frame::new()
            .fill(Color32::from_rgb(24, 42, 62))
            .stroke(Stroke::new(1.0_f32, STUDIO_SEL_BORDER))
            .inner_margin(egui::Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Font:").strong().color(STUDIO_SEL_BORDER));
                    egui::ComboBox::from_id_salt("studio_text_font")
                        .selected_text(tb.font.label())
                        .width(155.0)
                        .show_ui(ui, |ui| {
                            for f in SketchFont::ALL {
                                ui.selectable_value(&mut tb.font, f, f.label());
                            }
                        });
                    ui.add(
                        egui::DragValue::new(&mut tb.font_size_px)
                            .range(10.0..=180.0)
                            .speed(1.0)
                            .suffix(" px"),
                    );
                    ui.toggle_value(&mut tb.bold, RichText::new("B").strong());
                    ui.toggle_value(&mut tb.italic, RichText::new("I").italics());
                    ui.toggle_value(&mut tb.underline, RichText::new("U").underline());
                    ui.toggle_value(&mut tb.strikethrough, RichText::new("S").strikethrough());
                    ui.separator();
                    ui.selectable_value(&mut tb.opaque_bg, true, "Opaque");
                    ui.selectable_value(&mut tb.opaque_bg, false, "Transparent");
                    ui.separator();
                    if ui.button(RichText::new("Stamp (Ctrl+Enter)").strong()).clicked() {
                        actions.commit_text = true;
                    }
                    if ui.button("Cancel").clicked() {
                        actions.cancel_text = true;
                    }
                });
            });
    }

    actions
}

/// Ultra-compact auto-width ribbon group (never expands greedily; gives inner scroll areas full space).
fn ribbon_group(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.horizontal(|ui| {
            ui.set_min_height(44.0);
            body(ui);
        });
        ui.label(RichText::new(title).size(9.0).color(STUDIO_MUTED));
    });
}

fn ribbon_divider(ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(5.0, 52.0), Sense::hover());
    ui.painter().line_segment(
        [
            Pos2::new(rect.center().x, rect.top() + 2.0),
            Pos2::new(rect.center().x, rect.bottom() - 2.0),
        ],
        Stroke::new(1.0_f32, STUDIO_SEP),
    );
}

fn studio_icon_pill(
    ui: &mut Ui,
    enabled: bool,
    tip: &str,
    draw_fn: fn(&egui::Painter, Rect, Color32),
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(24.0, 20.0), Sense::click());
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, 3.0, STUDIO_HOVER_FILL);
    }
    let col = if enabled { STUDIO_TEXT } else { STUDIO_DISABLED };
    draw_fn(ui.painter(), rect.shrink(4.0), col);
    resp.on_hover_text(tip).clicked() && enabled
}

fn draw_undo_arrow(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    let y = r.center().y;
    p.line_segment([Pos2::new(r.left() + 2.0, y), Pos2::new(r.right() - 2.0, y)], s);
    p.line_segment([Pos2::new(r.left() + 2.0, y), Pos2::new(r.left() + 6.0, y - 3.5)], s);
    p.line_segment([Pos2::new(r.left() + 2.0, y), Pos2::new(r.left() + 6.0, y + 3.5)], s);
}

fn draw_redo_arrow(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.5_f32, col);
    let y = r.center().y;
    p.line_segment([Pos2::new(r.left() + 2.0, y), Pos2::new(r.right() - 2.0, y)], s);
    p.line_segment([Pos2::new(r.right() - 2.0, y), Pos2::new(r.right() - 6.0, y - 3.5)], s);
    p.line_segment([Pos2::new(r.right() - 2.0, y), Pos2::new(r.right() - 6.0, y + 3.5)], s);
}

fn draw_chevron_down(p: &egui::Painter, c: Pos2, col: Color32) {
    let s = Stroke::new(1.2_f32, col);
    p.line_segment([Pos2::new(c.x - 3.0, c.y - 1.5), Pos2::new(c.x, c.y + 1.5)], s);
    p.line_segment([Pos2::new(c.x, c.y + 1.5), Pos2::new(c.x + 3.0, c.y - 1.5)], s);
}

fn studio_tall_btn(
    ui: &mut Ui,
    width: f32,
    label: &str,
    has_dropdown: bool,
    active: bool,
    tip: &str,
    draw_icon: fn(&egui::Painter, Rect),
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 43.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let (bg, border) = if active {
            (STUDIO_SEL_FILL, Stroke::new(1.0_f32, STUDIO_SEL_BORDER))
        } else if resp.hovered() {
            (STUDIO_HOVER_FILL, Stroke::new(1.0_f32, STUDIO_HOVER_BORDER))
        } else {
            (Color32::TRANSPARENT, Stroke::NONE)
        };
        ui.painter().rect(rect, 3.5, bg, border, StrokeKind::Middle);

        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.top() + 13.0),
            Vec2::new(20.0, 20.0),
        );
        draw_icon(ui.painter(), icon_rect);

        ui.painter().text(
            Pos2::new(rect.center().x, rect.bottom() - if has_dropdown { 12.0 } else { 7.5 }),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(9.5),
            if active { Color32::WHITE } else { STUDIO_TEXT },
        );
        if has_dropdown {
            draw_chevron_down(ui.painter(), Pos2::new(rect.center().x, rect.bottom() - 4.0), STUDIO_MUTED);
        }
    }
    resp.on_hover_text(tip)
}

fn studio_row_btn(
    ui: &mut Ui,
    width: f32,
    label: &str,
    has_dropdown: bool,
    enabled: bool,
    tip: &str,
    draw_icon: fn(&egui::Painter, Rect, Color32),
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 14.0), Sense::click());
    paint_row_btn_visuals(ui, rect, &resp, label, has_dropdown, enabled, draw_icon);
    resp.on_hover_text(tip).clicked() && enabled
}

fn paint_row_btn_visuals(
    ui: &Ui,
    rect: Rect,
    resp: &egui::Response,
    label: &str,
    has_dropdown: bool,
    enabled: bool,
    draw_icon: fn(&egui::Painter, Rect, Color32),
) {
    if !ui.is_rect_visible(rect) {
        return;
    }
    if enabled && resp.hovered() {
        ui.painter().rect(
            rect,
            2.5,
            STUDIO_HOVER_FILL,
            Stroke::new(1.0_f32, STUDIO_HOVER_BORDER),
            StrokeKind::Middle,
        );
    }
    let fg = if enabled { STUDIO_TEXT } else { STUDIO_DISABLED };
    let icon_col = if enabled { STUDIO_SEL_BORDER } else { STUDIO_DISABLED };
    let ir = Rect::from_min_size(Pos2::new(rect.left() + 2.0, rect.top() + 1.5), Vec2::splat(11.0));
    draw_icon(ui.painter(), ir, icon_col);
    ui.painter().text(
        Pos2::new(rect.left() + 15.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(10.0),
        fg,
    );
    if has_dropdown {
        draw_chevron_down(ui.painter(), Pos2::new(rect.right() - 5.0, rect.center().y), STUDIO_MUTED);
    }
}

fn studio_tool_cell(
    ui: &mut Ui,
    active: bool,
    tip: &str,
    draw_fn: fn(&egui::Painter, Rect),
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let (bg, border) = if active {
            (STUDIO_SEL_FILL, Stroke::new(1.2_f32, STUDIO_SEL_BORDER))
        } else if resp.hovered() {
            (STUDIO_HOVER_FILL, Stroke::new(1.0_f32, STUDIO_HOVER_BORDER))
        } else {
            (Color32::from_rgb(31, 39, 49), Stroke::new(1.0_f32, Color32::from_rgb(44, 54, 68)))
        };
        ui.painter().rect(rect, 3.0, bg, border, StrokeKind::Middle);
        draw_fn(ui.painter(), rect.shrink(2.5));
    }
    resp.on_hover_text(tip).clicked()
}

fn draw_ink_slot(
    ui: &mut Ui,
    label: &str,
    color: Color32,
    selected: bool,
    tip: &str,
    on_click: impl FnOnce(),
) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(32.0, 43.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let (bg, border) = if selected {
            (STUDIO_SEL_FILL, Stroke::new(1.2_f32, STUDIO_SEL_BORDER))
        } else if resp.hovered() {
            (STUDIO_HOVER_FILL, Stroke::new(1.0_f32, STUDIO_HOVER_BORDER))
        } else {
            (Color32::TRANSPARENT, Stroke::NONE)
        };
        ui.painter().rect(rect, 3.5, bg, border, StrokeKind::Middle);

        let outer = Rect::from_center_size(
            Pos2::new(rect.center().x, rect.top() + 14.0),
            Vec2::splat(20.0),
        );
        ui.painter().rect(
            outer,
            2.5,
            Color32::from_rgb(65, 76, 90),
            Stroke::new(1.0_f32, Color32::from_rgb(130, 145, 165)),
            StrokeKind::Middle,
        );
        ui.painter().rect_filled(outer.shrink(2.0), 1.5, color);
        ui.painter().text(
            Pos2::new(rect.center().x, rect.bottom() - 7.0),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(9.0),
            if selected { Color32::WHITE } else { STUDIO_TEXT },
        );
    }
    if resp.on_hover_text(tip).clicked() {
        on_click();
    }
}

fn draw_dark_swatch(
    ui: &mut Ui,
    color: Color32,
    active_slot: &mut ActiveColorSlot,
    color1: &mut Color32,
    color2: &mut Color32,
) {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(13.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let border = if resp.hovered() {
            Stroke::new(1.5_f32, STUDIO_TEAL)
        } else {
            Stroke::new(1.0_f32, Color32::from_rgb(76, 88, 102))
        };
        ui.painter()
            .rect(rect, 2.0, color, border, StrokeKind::Middle);
    }
    if resp.clicked() {
        match *active_slot {
            ActiveColorSlot::Color1 => *color1 = color,
            ActiveColorSlot::Color2 => *color2 = color,
        }
    } else if resp.secondary_clicked() {
        *color2 = color;
    }
}

// =========================================================================
// CRISP DARK-MODE VECTOR TOOL GLYPHS
// =========================================================================

fn draw_paste_icon(p: &egui::Painter, r: Rect) {
    let board = Rect::from_min_max(
        Pos2::new(r.left() + 3.0, r.top() + 3.0),
        Pos2::new(r.right() - 6.0, r.bottom() - 3.0),
    );
    p.rect(
        board,
        2.0,
        Color32::from_rgb(66, 86, 110),
        Stroke::new(1.0_f32, Color32::from_rgb(130, 165, 200)),
        StrokeKind::Middle,
    );
    let sheet = Rect::from_min_max(
        Pos2::new(r.center().x - 2.0, r.top() + 8.0),
        Pos2::new(r.right() - 1.0, r.bottom()),
    );
    p.rect(
        sheet,
        1.5,
        Color32::from_rgb(215, 228, 242),
        Stroke::new(1.0_f32, STUDIO_ACCENT),
        StrokeKind::Middle,
    );
}

fn draw_cut_glyph(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.3_f32, col);
    p.line_segment(
        [Pos2::new(r.left() + 2.0, r.top() + 1.0), Pos2::new(r.right() - 2.0, r.bottom() - 3.0)],
        s,
    );
    p.line_segment(
        [Pos2::new(r.right() - 2.0, r.top() + 1.0), Pos2::new(r.left() + 2.0, r.bottom() - 3.0)],
        s,
    );
    p.circle_stroke(Pos2::new(r.left() + 3.0, r.bottom() - 2.5), 2.0, s);
    p.circle_stroke(Pos2::new(r.right() - 3.0, r.bottom() - 2.5), 2.0, s);
}

fn draw_copy_glyph(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.1_f32, col);
    p.rect_stroke(
        Rect::from_min_size(Pos2::new(r.left() + 1.0, r.top() + 1.0), Vec2::new(7.5, 8.5)),
        1.0,
        s,
        StrokeKind::Middle,
    );
    p.rect_stroke(
        Rect::from_min_size(Pos2::new(r.left() + 4.5, r.top() + 4.0), Vec2::new(7.5, 8.5)),
        1.0,
        s,
        StrokeKind::Middle,
    );
}

fn draw_select_icon(p: &egui::Painter, r: Rect) {
    let bx = r.shrink(3.0);
    let s = Stroke::new(1.4_f32, STUDIO_SEL_BORDER);
    let mut x = bx.left();
    while x < bx.right() {
        let e = (x + 3.0).min(bx.right());
        p.line_segment([Pos2::new(x, bx.top()), Pos2::new(e, bx.top())], s);
        p.line_segment([Pos2::new(x, bx.bottom()), Pos2::new(e, bx.bottom())], s);
        x += 5.0;
    }
    let mut y = bx.top();
    while y < bx.bottom() {
        let e = (y + 3.0).min(bx.bottom());
        p.line_segment([Pos2::new(bx.left(), y), Pos2::new(bx.left(), e)], s);
        p.line_segment([Pos2::new(bx.right(), y), Pos2::new(bx.right(), e)], s);
        y += 5.0;
    }
}

fn draw_crop_glyph(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.3_f32, col);
    p.line_segment([Pos2::new(r.left() + 3.0, r.top()), Pos2::new(r.left() + 3.0, r.bottom() - 3.0)], s);
    p.line_segment([Pos2::new(r.left() + 3.0, r.bottom() - 3.0), Pos2::new(r.right(), r.bottom() - 3.0)], s);
    p.line_segment([Pos2::new(r.left(), r.top() + 3.0), Pos2::new(r.right() - 3.0, r.top() + 3.0)], s);
    p.line_segment([Pos2::new(r.right() - 3.0, r.top() + 3.0), Pos2::new(r.right() - 3.0, r.bottom())], s);
}

fn draw_resize_glyph(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.1_f32, col);
    p.rect_stroke(r.shrink(1.0), 1.0, s, StrokeKind::Middle);
    p.rect_filled(
        Rect::from_min_size(Pos2::new(r.left() + 2.0, r.bottom() - 6.0), Vec2::splat(4.5)),
        0.5,
        STUDIO_TEAL,
    );
}

fn draw_rotate_glyph(p: &egui::Painter, r: Rect, col: Color32) {
    let s = Stroke::new(1.3_f32, col);
    p.line_segment([Pos2::new(r.left() + 2.0, r.bottom() - 2.0), Pos2::new(r.right() - 2.0, r.bottom() - 2.0)], s);
    p.line_segment([Pos2::new(r.left() + 2.0, r.bottom() - 2.0), Pos2::new(r.center().x, r.top() + 2.0)], s);
    p.line_segment([Pos2::new(r.center().x, r.top() + 2.0), Pos2::new(r.right() - 2.0, r.bottom() - 2.0)], s);
}

fn draw_pencil_icon(p: &egui::Painter, r: Rect) {
    let p0 = Pos2::new(r.left() + 1.5, r.bottom() - 1.5);
    let p1 = Pos2::new(r.right() - 1.5, r.top() + 1.5);
    p.line_segment([p0, p1], Stroke::new(2.8_f32, Color32::from_rgb(245, 195, 65)));
    p.circle_filled(p0, 1.8, STUDIO_TEXT);
}

fn draw_bucket_icon(p: &egui::Painter, r: Rect) {
    let body = Rect::from_center_size(r.center() + Vec2::new(-1.5, 0.0), Vec2::new(9.0, 9.0));
    p.rect_stroke(body, 1.5, Stroke::new(1.3_f32, STUDIO_TEXT), StrokeKind::Middle);
    p.circle_filled(Pos2::new(r.right() - 1.5, r.bottom() - 2.0), 2.5, STUDIO_TEAL);
}

fn draw_text_icon(p: &egui::Painter, r: Rect) {
    p.text(
        r.center(),
        Align2::CENTER_CENTER,
        "A",
        FontId::proportional(15.0),
        STUDIO_TEXT,
    );
}

fn draw_eraser_icon(p: &egui::Painter, r: Rect) {
    let box_r = Rect::from_center_size(r.center(), Vec2::new(13.0, 8.5));
    p.rect(
        box_r,
        1.5,
        Color32::from_rgb(235, 130, 145),
        Stroke::new(1.0_f32, Color32::from_rgb(245, 185, 195)),
        StrokeKind::Middle,
    );
    let left_half = Rect::from_min_max(box_r.min, Pos2::new(box_r.center().x, box_r.bottom()));
    p.rect_filled(left_half.shrink(1.0), 0.5, Color32::from_rgb(225, 232, 240));
}

fn draw_eyedropper_icon(p: &egui::Painter, r: Rect) {
    p.line_segment(
        [Pos2::new(r.left() + 2.0, r.bottom() - 2.0), Pos2::new(r.right() - 3.5, r.top() + 3.5)],
        Stroke::new(1.8_f32, STUDIO_TEXT),
    );
    p.circle_filled(Pos2::new(r.right() - 2.5, r.top() + 2.5), 2.6, STUDIO_SEL_BORDER);
}

fn draw_magnifier_icon(p: &egui::Painter, r: Rect) {
    let c = Pos2::new(r.center().x - 1.5, r.center().y - 1.5);
    p.circle_stroke(c, 4.8, Stroke::new(1.5_f32, STUDIO_SEL_BORDER));
    p.line_segment(
        [Pos2::new(c.x + 3.4, c.y + 3.4), Pos2::new(r.right() - 1.0, r.bottom() - 1.0)],
        Stroke::new(2.0_f32, STUDIO_TEXT),
    );
}

fn draw_brush_icon(p: &egui::Painter, r: Rect) {
    let swoosh = [
        Pos2::new(r.left() + 2.0, r.bottom() - 4.0),
        Pos2::new(r.left() + 6.0, r.center().y - 1.0),
        Pos2::new(r.center().x + 2.0, r.bottom() - 2.0),
    ];
    for w in swoosh.windows(2) {
        p.line_segment([w[0], w[1]], Stroke::new(2.8_f32, STUDIO_TEAL));
    }
    p.line_segment(
        [Pos2::new(r.center().x - 2.0, r.bottom() - 6.5), Pos2::new(r.right() - 2.0, r.top() + 2.0)],
        Stroke::new(3.5_f32, Color32::from_rgb(195, 155, 110)),
    );
}

fn draw_size_icon(p: &egui::Painter, r: Rect) {
    let ys = [0.18_f32, 0.38, 0.62, 0.86];
    let widths = [1.0_f32, 2.2, 3.6, 5.0];
    for (yf, w) in ys.into_iter().zip(widths) {
        let y = r.top() + r.height() * yf;
        p.line_segment(
            [Pos2::new(r.left() + 2.0, y), Pos2::new(r.right() - 2.0, y)],
            Stroke::new(w, STUDIO_TEXT),
        );
    }
}

fn draw_color_wheel_icon(p: &egui::Painter, r: Rect) {
    let bx = r.shrink(3.0);
    let cols = [
        Color32::from_rgb(235, 75, 85),
        Color32::from_rgb(245, 185, 55),
        STUDIO_TEAL,
        STUDIO_SEL_BORDER,
        Color32::from_rgb(175, 110, 235),
    ];
    let slice_w = bx.width() / cols.len() as f32;
    for (i, c) in cols.into_iter().enumerate() {
        let sr = Rect::from_min_size(
            Pos2::new(bx.left() + i as f32 * slice_w, bx.top()),
            Vec2::new(slice_w + 0.5, bx.height()),
        );
        p.rect_filled(sr, 0.0, c);
    }
    p.rect_stroke(bx, 1.5, Stroke::new(1.0_f32, STUDIO_BORDER), StrokeKind::Middle);
}

#[allow(dead_code)]
fn draw_plotter_preview_icon(p: &egui::Painter, r: Rect) {
    let sheet = r.shrink(3.0);
    p.rect(
        sheet,
        2.0,
        STUDIO_SURFACE,
        Stroke::new(1.2_f32, STUDIO_SEL_BORDER),
        StrokeKind::Middle,
    );
    let pts = [
        Pos2::new(sheet.left() + 3.0, sheet.bottom() - 4.0),
        Pos2::new(sheet.center().x - 2.0, sheet.top() + 5.0),
        Pos2::new(sheet.center().x + 2.0, sheet.bottom() - 6.0),
        Pos2::new(sheet.right() - 3.0, sheet.top() + 6.0),
    ];
    for w in pts.windows(2) {
        p.line_segment([w[0], w[1]], Stroke::new(1.6_f32, STUDIO_TEAL));
    }
    p.circle_filled(Pos2::new(sheet.right() - 3.0, sheet.top() + 6.0), 2.3, Color32::from_rgb(245, 175, 60));
}

fn studio_shape_cell(ui: &mut Ui, active: bool, shape: PaintShape) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::click());
    if ui.is_rect_visible(rect) {
        let (bg, border) = if active {
            (STUDIO_SEL_FILL, Stroke::new(1.0_f32, STUDIO_SEL_BORDER))
        } else if resp.hovered() {
            (STUDIO_HOVER_FILL, Stroke::new(1.0_f32, STUDIO_HOVER_BORDER))
        } else {
            (Color32::TRANSPARENT, Stroke::NONE)
        };
        ui.painter().rect(rect, 2.0, bg, border, StrokeKind::Middle);
        let s = Stroke::new(1.2_f32, if active { Color32::WHITE } else { Color32::from_rgb(130, 190, 240) });
        let p = ui.painter();
        let c = rect.center();
        let rx = 6.0_f32;
        let ry = 5.0_f32;

        match shape {
            PaintShape::Line => {
                p.line_segment(
                    [Pos2::new(c.x - rx, c.y + ry), Pos2::new(c.x + rx, c.y - ry)],
                    s,
                );
            }
            PaintShape::Curve => {
                let pts = [
                    Pos2::new(c.x - rx, c.y + ry * 0.5),
                    Pos2::new(c.x - rx * 0.2, c.y - ry),
                    Pos2::new(c.x + rx * 0.3, c.y + ry),
                    Pos2::new(c.x + rx, c.y - ry * 0.5),
                ];
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], s);
                }
            }
            PaintShape::Oval => {
                p.circle_stroke(c, ry, s);
            }
            PaintShape::Rectangle => {
                p.rect_stroke(
                    Rect::from_center_size(c, Vec2::new(rx * 2.0, ry * 1.8)),
                    0.0,
                    s,
                    StrokeKind::Middle,
                );
            }
            PaintShape::RoundedRect => {
                p.rect_stroke(
                    Rect::from_center_size(c, Vec2::new(rx * 2.0, ry * 1.8)),
                    3.0,
                    s,
                    StrokeKind::Middle,
                );
            }
            PaintShape::Polygon => {
                let pts = [
                    Pos2::new(c.x - rx, c.y + ry),
                    Pos2::new(c.x - rx * 0.5, c.y - ry),
                    Pos2::new(c.x + rx * 0.4, c.y - ry * 0.3),
                    Pos2::new(c.x + rx, c.y + ry),
                    Pos2::new(c.x - rx, c.y + ry),
                ];
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], s);
                }
            }
            PaintShape::Triangle => {
                let pts = [
                    Pos2::new(c.x, c.y - ry),
                    Pos2::new(c.x + rx, c.y + ry),
                    Pos2::new(c.x - rx, c.y + ry),
                    Pos2::new(c.x, c.y - ry),
                ];
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], s);
                }
            }
            PaintShape::RightTriangle => {
                let pts = [
                    Pos2::new(c.x - rx, c.y - ry),
                    Pos2::new(c.x + rx, c.y + ry),
                    Pos2::new(c.x - rx, c.y + ry),
                    Pos2::new(c.x - rx, c.y - ry),
                ];
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], s);
                }
            }
            PaintShape::Diamond => {
                let pts = [
                    Pos2::new(c.x, c.y - ry),
                    Pos2::new(c.x + rx, c.y),
                    Pos2::new(c.x, c.y + ry),
                    Pos2::new(c.x - rx, c.y),
                    Pos2::new(c.x, c.y - ry),
                ];
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], s);
                }
            }
            PaintShape::Pentagon => draw_regular_poly(p, c, rx, 5, -std::f32::consts::FRAC_PI_2, s),
            PaintShape::Hexagon => draw_regular_poly(p, c, rx, 6, 0.0, s),
            PaintShape::RightArrow => {
                p.line_segment([Pos2::new(c.x - rx, c.y), Pos2::new(c.x + rx, c.y)], s);
                p.line_segment([Pos2::new(c.x + 1.0, c.y - 4.0), Pos2::new(c.x + rx, c.y)], s);
                p.line_segment([Pos2::new(c.x + 1.0, c.y + 4.0), Pos2::new(c.x + rx, c.y)], s);
            }
            PaintShape::LeftArrow => {
                p.line_segment([Pos2::new(c.x + rx, c.y), Pos2::new(c.x - rx, c.y)], s);
                p.line_segment([Pos2::new(c.x - 1.0, c.y - 4.0), Pos2::new(c.x - rx, c.y)], s);
                p.line_segment([Pos2::new(c.x - 1.0, c.y + 4.0), Pos2::new(c.x - rx, c.y)], s);
            }
            PaintShape::UpArrow => {
                p.line_segment([Pos2::new(c.x, c.y + ry), Pos2::new(c.x, c.y - ry)], s);
                p.line_segment([Pos2::new(c.x - 4.0, c.y - 1.0), Pos2::new(c.x, c.y - ry)], s);
                p.line_segment([Pos2::new(c.x + 4.0, c.y - 1.0), Pos2::new(c.x, c.y - ry)], s);
            }
            PaintShape::DownArrow => {
                p.line_segment([Pos2::new(c.x, c.y - ry), Pos2::new(c.x, c.y + ry)], s);
                p.line_segment([Pos2::new(c.x - 4.0, c.y + 1.0), Pos2::new(c.x, c.y + ry)], s);
                p.line_segment([Pos2::new(c.x + 4.0, c.y + 1.0), Pos2::new(c.x, c.y + ry)], s);
            }
            PaintShape::FourPointStar => draw_star(p, c, rx, 4, s),
            PaintShape::FivePointStar => draw_star(p, c, rx, 5, s),
            PaintShape::SixPointStar => draw_star(p, c, rx, 6, s),
            PaintShape::RoundedCallout => {
                let r = Rect::from_center_size(Pos2::new(c.x, c.y - 1.0), Vec2::new(11.0, 7.5));
                p.rect_stroke(r, 2.0, s, StrokeKind::Middle);
                p.line_segment(
                    [Pos2::new(c.x - 2.0, r.bottom()), Pos2::new(c.x - 4.0, c.y + 6.0)],
                    s,
                );
            }
            PaintShape::OvalCallout => {
                p.circle_stroke(Pos2::new(c.x, c.y - 1.0), 4.5, s);
                p.line_segment(
                    [Pos2::new(c.x - 2.0, c.y + 3.0), Pos2::new(c.x - 4.5, c.y + 6.0)],
                    s,
                );
            }
            PaintShape::CloudCallout => {
                p.circle_stroke(Pos2::new(c.x - 2.5, c.y), 3.0, s);
                p.circle_stroke(Pos2::new(c.x + 2.5, c.y), 3.0, s);
                p.circle_stroke(Pos2::new(c.x, c.y - 2.0), 3.0, s);
            }
            PaintShape::Heart => {
                let pts = [
                    Pos2::new(c.x, c.y + 5.0),
                    Pos2::new(c.x - 5.5, c.y - 0.5),
                    Pos2::new(c.x - 3.0, c.y - 4.5),
                    Pos2::new(c.x, c.y - 1.8),
                    Pos2::new(c.x + 3.0, c.y - 4.5),
                    Pos2::new(c.x + 5.5, c.y - 0.5),
                    Pos2::new(c.x, c.y + 5.0),
                ];
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], s);
                }
            }
            PaintShape::Lightning => {
                let pts = [
                    Pos2::new(c.x + 1.0, c.y - 6.0),
                    Pos2::new(c.x - 3.5, c.y + 0.5),
                    Pos2::new(c.x + 0.5, c.y + 0.5),
                    Pos2::new(c.x - 1.5, c.y + 6.0),
                ];
                for w in pts.windows(2) {
                    p.line_segment([w[0], w[1]], s);
                }
            }
        }
    }
    resp.on_hover_text(shape.label()).clicked()
}

fn draw_regular_poly(p: &egui::Painter, c: Pos2, r: f32, sides: usize, start_a: f32, s: Stroke) {
    let pts: Vec<Pos2> = (0..=sides)
        .map(|i| {
            let a = start_a + (i as f32 / sides as f32) * std::f32::consts::TAU;
            Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r)
        })
        .collect();
    for w in pts.windows(2) {
        p.line_segment([w[0], w[1]], s);
    }
}

fn draw_star(p: &egui::Painter, c: Pos2, r: f32, points: usize, s: Stroke) {
    let n = points * 2;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let rad = if i % 2 == 0 { r } else { r * 0.42 };
            let a = -std::f32::consts::FRAC_PI_2 + (i as f32 / n as f32) * std::f32::consts::TAU;
            Pos2::new(c.x + a.cos() * rad, c.y + a.sin() * rad)
        })
        .collect();
    for w in pts.windows(2) {
        p.line_segment([w[0], w[1]], s);
    }
}
