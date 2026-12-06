#![allow(dead_code)]

use egui::Color32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintRibbonTab {
    Home,
    View,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintTool {
    Select,
    Pencil,
    FillBucket,
    Text,
    Eraser,
    ColorPicker,
    Magnifier,
    Brush,
    Shape,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectMode {
    Rectangular,
    FreeForm,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrushKind {
    Brush,
    Calligraphy1,
    Calligraphy2,
    Airbrush,
    Oil,
    Crayon,
    Marker,
    NaturalPencil,
    Watercolor,
}

impl BrushKind {
    pub const ALL: [BrushKind; 9] = [
        BrushKind::Brush,
        BrushKind::Calligraphy1,
        BrushKind::Calligraphy2,
        BrushKind::Airbrush,
        BrushKind::Oil,
        BrushKind::Crayon,
        BrushKind::Marker,
        BrushKind::NaturalPencil,
        BrushKind::Watercolor,
    ];

    pub fn label(self) -> &'static str {
        match self {
            BrushKind::Brush => "Brush",
            BrushKind::Calligraphy1 => "Calligraphy brush 1",
            BrushKind::Calligraphy2 => "Calligraphy brush 2",
            BrushKind::Airbrush => "Airbrush",
            BrushKind::Oil => "Oil brush",
            BrushKind::Crayon => "Crayon",
            BrushKind::Marker => "Marker",
            BrushKind::NaturalPencil => "Natural pencil",
            BrushKind::Watercolor => "Watercolor brush",
        }
    }
}

/// All 23 classic Windows 10 MS Paint shapes in exact gallery order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaintShape {
    Line,
    Curve,
    Oval,
    Rectangle,
    RoundedRect,
    Polygon,
    Triangle,
    RightTriangle,
    Diamond,
    Pentagon,
    Hexagon,
    RightArrow,
    LeftArrow,
    UpArrow,
    DownArrow,
    FourPointStar,
    FivePointStar,
    SixPointStar,
    RoundedCallout,
    OvalCallout,
    CloudCallout,
    Heart,
    Lightning,
}

impl PaintShape {
    pub const ALL: [PaintShape; 23] = [
        PaintShape::Line,
        PaintShape::Curve,
        PaintShape::Oval,
        PaintShape::Rectangle,
        PaintShape::RoundedRect,
        PaintShape::Polygon,
        PaintShape::Triangle,
        PaintShape::RightTriangle,
        PaintShape::Diamond,
        PaintShape::Pentagon,
        PaintShape::Hexagon,
        PaintShape::RightArrow,
        PaintShape::LeftArrow,
        PaintShape::UpArrow,
        PaintShape::DownArrow,
        PaintShape::FourPointStar,
        PaintShape::FivePointStar,
        PaintShape::SixPointStar,
        PaintShape::RoundedCallout,
        PaintShape::OvalCallout,
        PaintShape::CloudCallout,
        PaintShape::Heart,
        PaintShape::Lightning,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PaintShape::Line => "Line",
            PaintShape::Curve => "Curve",
            PaintShape::Oval => "Oval",
            PaintShape::Rectangle => "Rectangle",
            PaintShape::RoundedRect => "Rounded rectangle",
            PaintShape::Polygon => "Polygon",
            PaintShape::Triangle => "Triangle",
            PaintShape::RightTriangle => "Right triangle",
            PaintShape::Diamond => "Diamond",
            PaintShape::Pentagon => "Pentagon",
            PaintShape::Hexagon => "Hexagon",
            PaintShape::RightArrow => "Right arrow",
            PaintShape::LeftArrow => "Left arrow",
            PaintShape::UpArrow => "Up arrow",
            PaintShape::DownArrow => "Down arrow",
            PaintShape::FourPointStar => "Four-point star",
            PaintShape::FivePointStar => "Five-point star",
            PaintShape::SixPointStar => "Six-point star",
            PaintShape::RoundedCallout => "Rounded rectangular callout",
            PaintShape::OvalCallout => "Oval callout",
            PaintShape::CloudCallout => "Cloud callout",
            PaintShape::Heart => "Heart",
            PaintShape::Lightning => "Lightning",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShapeStyle {
    None,
    Solid,
    Crayon,
    Marker,
    Oil,
    NaturalPencil,
    Watercolor,
}

impl ShapeStyle {
    pub const ALL: [ShapeStyle; 7] = [
        ShapeStyle::None,
        ShapeStyle::Solid,
        ShapeStyle::Crayon,
        ShapeStyle::Marker,
        ShapeStyle::Oil,
        ShapeStyle::NaturalPencil,
        ShapeStyle::Watercolor,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ShapeStyle::None => "No outline / fill",
            ShapeStyle::Solid => "Solid color",
            ShapeStyle::Crayon => "Crayon",
            ShapeStyle::Marker => "Marker",
            ShapeStyle::Oil => "Oil",
            ShapeStyle::NaturalPencil => "Natural pencil",
            ShapeStyle::Watercolor => "Watercolor",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveColorSlot {
    Color1,
    Color2,
}

/// Exact Windows 10 MS Paint Row 1 colors (matching screenshot left-to-right).
pub const PAINT_PALETTE_ROW1: [Color32; 10] = [
    Color32::from_rgb(0, 0, 0),       // Black
    Color32::from_rgb(127, 127, 127), // Gray-50%
    Color32::from_rgb(136, 0, 21),    // Dark Red
    Color32::from_rgb(237, 28, 36),   // Red
    Color32::from_rgb(255, 127, 39),  // Orange
    Color32::from_rgb(255, 242, 0),   // Yellow
    Color32::from_rgb(34, 177, 76),   // Green
    Color32::from_rgb(0, 162, 232),   // Turquoise
    Color32::from_rgb(63, 72, 204),   // Indigo
    Color32::from_rgb(163, 73, 164),  // Purple
];

/// Exact Windows 10 MS Paint Row 2 colors (matching screenshot left-to-right).
pub const PAINT_PALETTE_ROW2: [Color32; 10] = [
    Color32::from_rgb(255, 255, 255), // White
    Color32::from_rgb(195, 195, 195), // Gray-25%
    Color32::from_rgb(185, 122, 87),  // Brown
    Color32::from_rgb(255, 174, 201), // Rose
    Color32::from_rgb(255, 201, 14),  // Gold
    Color32::from_rgb(239, 228, 176), // Light Yellow
    Color32::from_rgb(181, 230, 29),  // Lime
    Color32::from_rgb(153, 217, 234), // Light Turquoise
    Color32::from_rgb(112, 146, 190), // Blue-Gray
    Color32::from_rgb(200, 191, 231), // Lavender
];

/// Row 3: 10 curated Black-to-White shades right in Paint's custom-color row for pen plotter shading!
pub const PAINT_PALETTE_SHADES_ROW3: [Color32; 10] = [
    Color32::from_rgb(20, 20, 20),
    Color32::from_rgb(44, 44, 44),
    Color32::from_rgb(68, 68, 68),
    Color32::from_rgb(92, 92, 92),
    Color32::from_rgb(116, 116, 116),
    Color32::from_rgb(142, 142, 142),
    Color32::from_rgb(168, 168, 168),
    Color32::from_rgb(194, 194, 194),
    Color32::from_rgb(220, 220, 220),
    Color32::from_rgb(242, 242, 242),
];

pub const SIZE_PRESETS: [u32; 4] = [1, 3, 5, 8];
