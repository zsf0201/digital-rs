//! SF Symbols-inspired line icon set (24×24 grid, 1.75 px stroke, round caps).
//!
//! Icons are embedded as SVG bytes and rendered through GPUI's `svg()` element,
//! which tints the alpha mask with the current text colour. Keeping the set in
//! one place guarantees a consistent stroke weight and optical size across the
//! whole application.

use gpui::{Rgba, Styled, Svg, svg};

macro_rules! line_icon {
    ($body:literal) => {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#000000" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">"##,
            $body,
            "</svg>"
        )
        .as_bytes()
    };
}

macro_rules! fill_icon {
    ($body:literal) => {
        concat!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#000000" stroke="none">"##,
            $body,
            "</svg>"
        )
        .as_bytes()
    };
}

/// Every icon in the set, keyed by its SF Symbols-like name.
pub static ICONS: &[(&str, &[u8])] = &[
    // --- primitives -------------------------------------------------------
    ("plus", line_icon!(r##"<path d="M12 5v14M5 12h14"/>"##)),
    ("minus", line_icon!(r##"<path d="M5 12h14"/>"##)),
    ("xmark", line_icon!(r##"<path d="M6 6l12 12M18 6L6 18"/>"##)),
    (
        "checkmark",
        line_icon!(r##"<path d="M5 12.5l4.5 4.5L19 7.5"/>"##),
    ),
    (
        "chevron.left",
        line_icon!(r##"<path d="M14.5 6l-6 6 6 6"/>"##),
    ),
    (
        "chevron.right",
        line_icon!(r##"<path d="M9.5 6l6 6-6 6"/>"##),
    ),
    ("chevron.up", line_icon!(r##"<path d="M6 14.5l6-6 6 6"/>"##)),
    (
        "chevron.down",
        line_icon!(r##"<path d="M6 9.5l6 6 6-6"/>"##),
    ),
    (
        "chevron.up.chevron.down",
        line_icon!(r##"<path d="M8 9.5l4-4 4 4M8 14.5l4 4 4-4"/>"##),
    ),
    (
        "ellipsis",
        line_icon!(r##"<path d="M5 12h.01M12 12h.01M19 12h.01" stroke-width="2.5"/>"##),
    ),
    // --- files & edit -----------------------------------------------------
    (
        "doc.badge.plus",
        line_icon!(
            r##"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5M12 12v6M9 15h6"/>"##
        ),
    ),
    (
        "folder",
        line_icon!(
            r##"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>"##
        ),
    ),
    (
        "square.and.arrow.down",
        line_icon!(
            r##"<path d="M12 3v12M8 11l4 4 4-4M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>"##
        ),
    ),
    (
        "square.and.arrow.up",
        line_icon!(
            r##"<path d="M12 15V3M8 7l4-4 4 4M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2"/>"##
        ),
    ),
    (
        "doc.on.doc",
        line_icon!(
            r##"<rect x="9" y="9" width="12" height="12" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h8a2 2 0 0 1 2 2v1"/>"##
        ),
    ),
    (
        "scissors",
        line_icon!(
            r##"<circle cx="6" cy="6" r="2.5"/><circle cx="6" cy="18" r="2.5"/><path d="M8 8l12 12M8 16L20 4"/>"##
        ),
    ),
    (
        "doc.on.clipboard",
        line_icon!(
            r##"<rect x="5" y="4" width="14" height="17" rx="2"/><path d="M9 4V3h6v1M9 10h6M9 14h6M9 18h4"/>"##
        ),
    ),
    (
        "trash",
        line_icon!(
            r##"<path d="M4 7h16M9 7V5a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M10 11v6M14 11v6"/>"##
        ),
    ),
    (
        "arrow.uturn.backward",
        line_icon!(r##"<path d="M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3"/>"##),
    ),
    (
        "arrow.uturn.forward",
        line_icon!(r##"<path d="M15 14l5-5-5-5M20 9H10a6 6 0 0 0 0 12h3"/>"##),
    ),
    (
        "square.and.pencil",
        line_icon!(
            r##"<path d="M11 4H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-5"/><path d="M18.5 3.5a2.1 2.1 0 0 1 3 3L12 16l-4 1 1-4z"/>"##
        ),
    ),
    (
        "doc.text",
        line_icon!(
            r##"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5M9 13h6M9 17h6"/>"##
        ),
    ),
    // --- search & system --------------------------------------------------
    (
        "magnifyingglass",
        line_icon!(r##"<circle cx="11" cy="11" r="7"/><path d="M16.5 16.5L21 21"/>"##),
    ),
    (
        "gearshape",
        line_icon!(
            r##"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>"##
        ),
    ),
    (
        "slider.horizontal.3",
        line_icon!(
            r##"<path d="M4 7h9M17 7h3M4 12h3M11 12h9M4 17h11M19 17h1"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="12" r="2"/><circle cx="17" cy="17" r="2"/>"##
        ),
    ),
    (
        "questionmark.circle",
        line_icon!(
            r##"<circle cx="12" cy="12" r="9"/><path d="M9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.4-1 .9-1 1.7M12 17h.01"/>"##
        ),
    ),
    (
        "info.circle",
        line_icon!(r##"<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>"##),
    ),
    (
        "keyboard",
        line_icon!(
            r##"<rect x="3" y="6" width="18" height="12" rx="2"/><path d="M7 10h.01M10 10h.01M13 10h.01M16 10h.01M8 14h8"/>"##
        ),
    ),
    (
        "command",
        line_icon!(
            r##"<path d="M9 6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3z"/>"##
        ),
    ),
    (
        "paintpalette",
        line_icon!(
            r##"<path d="M12 3a9 9 0 1 0 0 18c1.2 0 2-.8 2-1.8 0-.6-.3-1-.6-1.4-.3-.4-.5-.8-.5-1.3 0-1 .8-1.8 1.8-1.8H17a4 4 0 0 0 4-4c0-4.4-4-7.7-9-7.7z"/><circle cx="7.5" cy="11" r="1"/><circle cx="10" cy="7.5" r="1"/><circle cx="14.5" cy="7.5" r="1"/>"##
        ),
    ),
    (
        "globe",
        line_icon!(
            r##"<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18"/>"##
        ),
    ),
    (
        "sun.max",
        line_icon!(
            r##"<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>"##
        ),
    ),
    (
        "moon",
        line_icon!(r##"<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"/>"##),
    ),
    (
        "circle.lefthalf.filled",
        line_icon!(
            r##"<circle cx="12" cy="12" r="9"/><path d="M12 3a9 9 0 0 0 0 18z" fill="#000000" stroke="none"/>"##
        ),
    ),
    (
        "power",
        line_icon!(r##"<path d="M12 4v8M7 7a7 7 0 1 0 10 0"/>"##),
    ),
    // --- simulation -------------------------------------------------------
    (
        "play.fill",
        fill_icon!(r##"<path d="M7 4.8l12 7.2-12 7.2z"/>"##),
    ),
    (
        "stop.fill",
        fill_icon!(r##"<rect x="6" y="6" width="12" height="12" rx="2"/>"##),
    ),
    (
        "forward.end.fill",
        fill_icon!(
            r##"<path d="M5 5l9 7-9 7z"/><rect x="16" y="5" width="3" height="14" rx="1"/>"##
        ),
    ),
    (
        "arrow.counterclockwise",
        line_icon!(r##"<path d="M4 4v6h6M4.5 10a8 8 0 1 1 2 8"/>"##),
    ),
    (
        "clock",
        line_icon!(r##"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>"##),
    ),
    (
        "bolt",
        line_icon!(r##"<path d="M13 3L5 14h6l-1 7 8-11h-6z"/>"##),
    ),
    // --- view & canvas ----------------------------------------------------
    (
        "minus.magnifyingglass",
        line_icon!(r##"<circle cx="11" cy="11" r="7"/><path d="M16.5 16.5L21 21M8 11h6"/>"##),
    ),
    (
        "plus.magnifyingglass",
        line_icon!(
            r##"<circle cx="11" cy="11" r="7"/><path d="M16.5 16.5L21 21M8 11h6M11 8v6"/>"##
        ),
    ),
    (
        "arrow.up.left.and.arrow.down.right",
        line_icon!(r##"<path d="M9 4H4v5M15 20h5v-5M4 4l6 6M20 20l-6-6"/>"##),
    ),
    (
        "grid",
        line_icon!(
            r##"<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M4 10h16M4 15h16M10 4v16M15 4v16"/>"##
        ),
    ),
    (
        "sidebar.left",
        line_icon!(r##"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M9 4v16"/>"##),
    ),
    (
        "sidebar.right",
        line_icon!(r##"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M15 4v16"/>"##),
    ),
    (
        "cursorarrow",
        line_icon!(r##"<path d="M5 3l14 7-6 2-2 6z"/>"##),
    ),
    (
        "line.diagonal",
        line_icon!(
            r##"<path d="M5 19L19 5"/><circle cx="5" cy="19" r="1.5"/><circle cx="19" cy="5" r="1.5"/>"##
        ),
    ),
    (
        "rotate.right",
        line_icon!(r##"<path d="M20 4v6h-6M20 10a8 8 0 1 0-2 7"/>"##),
    ),
    (
        "tag",
        line_icon!(r##"<path d="M3 12l9-9h8v8l-9 9z"/><circle cx="16" cy="8" r="1.2"/>"##),
    ),
    (
        "square.on.square",
        line_icon!(
            r##"<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>"##
        ),
    ),
    (
        "waveform",
        line_icon!(r##"<path d="M3 12h2l2-6 3 12 3-9 2 5 2-2h4"/>"##),
    ),
    (
        "list.bullet.rectangle",
        line_icon!(
            r##"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 9h10M7 13h10M7 17h6"/>"##
        ),
    ),
    (
        "cpu",
        line_icon!(
            r##"<rect x="7" y="7" width="10" height="10" rx="2"/><rect x="10" y="10" width="4" height="4" rx="1"/><path d="M9 3v4M15 3v4M9 17v4M15 17v4M3 9h4M3 15h4M17 9h4M17 15h4"/>"##
        ),
    ),
    (
        "memorychip",
        line_icon!(
            r##"<rect x="5" y="7" width="14" height="10" rx="2"/><path d="M9 11h6M9 14h6M8 4v3M12 4v3M16 4v3M8 17v3M12 17v3M16 17v3"/>"##
        ),
    ),
    (
        "tablecells",
        line_icon!(
            r##"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M3 10h18M3 15h18M9 4v16M15 4v16"/>"##
        ),
    ),
    (
        "chevron.left.forwardslash.chevron.right",
        line_icon!(r##"<path d="M8 8l-4 4 4 4M16 8l4 4-4 4M13.5 6l-3 12"/>"##),
    ),
    (
        "point.3.connected.trianglepath.dotted",
        line_icon!(
            r##"<circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="12" cy="18" r="2.5"/><path d="M8.5 6h7M7.2 8.3l3.6 7.4M16.8 8.3l-3.6 7.4"/>"##
        ),
    ),
    (
        "puzzlepiece.extension",
        line_icon!(
            r##"<path d="M9 4a2 2 0 1 1 4 0v1h3a1 1 0 0 1 1 1v3h1a2 2 0 1 1 0 4h-1v3a1 1 0 0 1-1 1h-3v-1a2 2 0 1 0-4 0v1H6a1 1 0 0 1-1-1v-3H4a2 2 0 1 1 0-4h1V6a1 1 0 0 1 1-1h3z"/>"##
        ),
    ),
    (
        "book",
        line_icon!(
            r##"<path d="M4 5a2 2 0 0 1 2-2h13v16H6a2 2 0 0 0-2 2z"/><path d="M4 19a2 2 0 0 1 2-2h13"/>"##
        ),
    ),
    (
        "terminal",
        line_icon!(
            r##"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M7 9l3 3-3 3M13 15h4"/>"##
        ),
    ),
    (
        "eye",
        line_icon!(
            r##"<path d="M2 12s4-7 10-7 10 7 10 7-4 7-10 7-10-7-10-7z"/><circle cx="12" cy="12" r="3"/>"##
        ),
    ),
    (
        "lock",
        line_icon!(
            r##"<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"##
        ),
    ),
    (
        "arrow.triangle.2.circlepath",
        line_icon!(
            r##"<path d="M4 12a8 8 0 0 1 14-5M20 12a8 8 0 0 1-14 5"/><path d="M18 3v4h-4M6 21v-4h4"/>"##
        ),
    ),
    (
        "arrow.down.doc",
        line_icon!(r##"<path d="M12 4v11M8 11l4 4 4-4M5 20h14"/>"##),
    ),
    (
        "arrow.up.doc",
        line_icon!(r##"<path d="M12 16V5M8 9l4-4 4 4M5 20h14"/>"##),
    ),
    // --- status -----------------------------------------------------------
    (
        "exclamationmark.triangle",
        line_icon!(r##"<path d="M12 4l9 16H3z"/><path d="M12 10v4M12 17h.01"/>"##),
    ),
    (
        "xmark.octagon",
        line_icon!(r##"<path d="M8 3h8l5 5v8l-5 5H8l-5-5V8z"/><path d="M9 9l6 6M15 9l-6 6"/>"##),
    ),
    (
        "checkmark.circle",
        line_icon!(r##"<circle cx="12" cy="12" r="9"/><path d="M8 12.5l2.8 2.8L16 9.5"/>"##),
    ),
    (
        "rectangle.portrait.and.arrow.right",
        line_icon!(
            r##"<rect x="4" y="4" width="12" height="16" rx="2"/><path d="M12 12h9M18 9l3 3-3 3"/>"##
        ),
    ),
    (
        "square.grid.2x2",
        line_icon!(
            r##"<rect x="4" y="4" width="7" height="7" rx="1.5"/><rect x="13" y="4" width="7" height="7" rx="1.5"/><rect x="4" y="13" width="7" height="7" rx="1.5"/><rect x="13" y="13" width="7" height="7" rx="1.5"/>"##
        ),
    ),
    // --- component library element glyphs --------------------------------
    (
        "elem.and",
        line_icon!(r##"<path d="M2 9h4M2 15h4M6 6h6a6 6 0 0 1 0 12H6zM18 12h4"/>"##),
    ),
    (
        "elem.nand",
        line_icon!(
            r##"<path d="M2 9h4M2 15h4M6 6h5a6 6 0 0 1 0 12H6zM17 12h1M21 12h1"/><circle cx="19" cy="12" r="2"/>"##
        ),
    ),
    (
        "elem.or",
        line_icon!(
            r##"<path d="M2 9h4M2 15h4M6 6c2 4 2 8 0 12M6 6c6 0 10 2 12 6-2 4-6 6-12 6M18 12h4"/>"##
        ),
    ),
    (
        "elem.nor",
        line_icon!(
            r##"<path d="M2 9h3M2 15h3M5 6c2 4 2 8 0 12M5 6c6 0 10 2 12 6-2 4-6 6-12 6M17 12h1M21 12h1"/><circle cx="19" cy="12" r="2"/>"##
        ),
    ),
    (
        "elem.xor",
        line_icon!(
            r##"<path d="M2 9h3M2 15h3M4 6c2 4 2 8 0 12M7 6c2 4 2 8 0 12M7 6c6 0 10 2 12 6-2 4-6 6-12 6M19 12h3"/>"##
        ),
    ),
    (
        "elem.xnor",
        line_icon!(
            r##"<path d="M2 9h2M2 15h2M3 6c2 4 2 8 0 12M6 6c2 4 2 8 0 12M6 6c6 0 10 2 12 6-2 4-6 6-12 6M18 12h1M22 12h0"/><circle cx="20" cy="12" r="2"/>"##
        ),
    ),
    (
        "elem.not",
        line_icon!(
            r##"<path d="M2 12h4M6 6l10 6-10 6zM16 12h1M21 12h1"/><circle cx="19" cy="12" r="2"/>"##
        ),
    ),
    (
        "elem.buffer",
        line_icon!(r##"<path d="M2 12h4M6 6l10 6-10 6zM16 12h6"/>"##),
    ),
    (
        "elem.io",
        line_icon!(r##"<path d="M3 12h14M12 7l5 5-5 5M19 6v12"/>"##),
    ),
    (
        "elem.led",
        line_icon!(
            r##"<circle cx="12" cy="12" r="4"/><path d="M12 3v2M12 19v2M3 12h2M19 12h2M6 6l1.5 1.5M16.5 16.5L18 18M18 6l-1.5 1.5M7.5 16.5L6 18"/>"##
        ),
    ),
    (
        "elem.clock",
        line_icon!(r##"<path d="M2 15h4V9h4v6h4V9h4v6h4"/>"##),
    ),
    (
        "elem.const",
        line_icon!(
            r##"<rect x="5" y="5" width="14" height="14" rx="2"/><path d="M12 9v6M10 11l2-2"/>"##
        ),
    ),
    (
        "elem.ground",
        line_icon!(r##"<path d="M12 4v8M6 12h12M8 16h8M10 20h4"/>"##),
    ),
    (
        "elem.pull",
        line_icon!(r##"<path d="M12 3v6M12 15v6M9 9h6v6H9z"/>"##),
    ),
    (
        "elem.arithmetic",
        line_icon!(
            r##"<rect x="4" y="4" width="16" height="16" rx="2"/><path d="M8 12h8M12 8v8"/>"##
        ),
    ),
    (
        "elem.mux",
        line_icon!(r##"<path d="M4 5h16l-5 7 5 7H4l5-7z"/>"##),
    ),
    (
        "elem.splitter",
        line_icon!(r##"<path d="M3 12h6M9 12l6-5h5M9 12l6 5h5"/>"##),
    ),
    (
        "elem.flipflop",
        line_icon!(
            r##"<rect x="5" y="5" width="14" height="14" rx="1.5"/><path d="M5 9l3 3-3 3"/>"##
        ),
    ),
    (
        "elem.switch",
        line_icon!(r##"<path d="M4 16l12-8M16 8h4M4 16h4"/><circle cx="8" cy="16" r="1.5"/>"##),
    ),
];

/// Raw SVG bytes for `name`, if the icon exists.
pub fn icon_svg(name: &str) -> Option<&'static [u8]> {
    ICONS.iter().find(|(n, _)| *n == name).map(|(_, svg)| *svg)
}

/// A tinted, sized icon element ready to be placed in a view.
pub fn icon(name: &str, size: f32, color: Rgba) -> Svg {
    let bytes = icon_svg(name).unwrap_or_else(|| icon_svg("questionmark.circle").unwrap());
    svg()
        .data(bytes)
        .size(gpui::px(size))
        .text_color(color)
        .flex_none()
}

/// Number of icons in the set.
pub fn icon_count() -> usize {
    ICONS.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_a_valid_svg_document() {
        for (name, bytes) in ICONS {
            let text = std::str::from_utf8(bytes).expect("utf8 svg");
            assert!(text.starts_with("<svg "), "{name}: missing <svg>");
            assert!(text.ends_with("</svg>"), "{name}: missing </svg>");
            assert!(text.contains("viewBox=\"0 0 24 24\""), "{name}: viewBox");
        }
    }

    #[test]
    fn icon_names_are_unique() {
        let mut names: Vec<&str> = ICONS.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        let before = names.len();
        names.dedup();
        assert_eq!(before, names.len());
    }

    #[test]
    fn lookup_returns_known_icons() {
        assert!(icon_svg("plus").is_some());
        assert!(icon_svg("gearshape").is_some());
        assert!(icon_svg("does.not.exist").is_none());
        assert!(icon_count() >= 50);
    }
}
