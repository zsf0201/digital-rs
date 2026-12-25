//! WASM plugin manager view: plugin list, ABI compatibility, capability
//! declarations and enable / disable / install / uninstall actions.

use gpui::{
    Div, ElementId, FontWeight, ParentElement, SharedString, StatefulInteractiveElement, Styled,
    div, prelude::*, px,
};

use super::Handler;
use crate::i18n::{Language, t};
use crate::theme::Theme;
use crate::widgets::{self, Tone, space, transparent};

/// Plugin row height as a multiple of `layout.row`.
const PLUGIN_ROW_RATIO: f32 = 2.0;

/// One capability declared by a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCapability {
    pub id: String,
    pub label: String,
    pub granted: bool,
    pub description: Option<String>,
}

impl PluginCapability {
    pub fn new(id: impl Into<String>, label: impl Into<String>, granted: bool) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            granted,
            description: None,
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// Metadata for one installed plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub abi_version: u32,
    pub supported_abi: u32,
    pub enabled: bool,
    pub capabilities: Vec<PluginCapability>,
    pub element_count: usize,
    pub description: Option<String>,
    pub sha256: Option<String>,
    pub path: Option<String>,
    pub error: Option<String>,
}

impl PluginInfo {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        version: impl Into<String>,
        author: impl Into<String>,
        abi_version: u32,
        supported_abi: u32,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            version: version.into(),
            author: author.into(),
            abi_version,
            supported_abi,
            enabled: false,
            capabilities: Vec::new(),
            element_count: 0,
            description: None,
            sha256: None,
            path: None,
            error: None,
        }
    }

    pub fn with_capability(mut self, capability: PluginCapability) -> Self {
        self.capabilities.push(capability);
        self
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn with_element_count(mut self, count: usize) -> Self {
        self.element_count = count;
        self
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn with_sha256(mut self, sha256: impl Into<String>) -> Self {
        self.sha256 = Some(sha256.into());
        self
    }

    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    pub fn with_error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }
}

/// Derived runtime status of a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginStatus {
    Enabled,
    Disabled,
    Incompatible,
    Error,
}

/// True when the plugin's ABI version matches the host ABI.
pub fn abi_compatible(plugin: &PluginInfo) -> bool {
    plugin.abi_version == plugin.supported_abi
}

/// True when the plugin may be enabled.
pub fn can_enable(plugin: &PluginInfo) -> bool {
    plugin.error.is_none() && abi_compatible(plugin)
}

/// Derives the display status of a plugin.
pub fn plugin_status(plugin: &PluginInfo) -> PluginStatus {
    if plugin.error.is_some() {
        PluginStatus::Error
    } else if !abi_compatible(plugin) {
        PluginStatus::Incompatible
    } else if plugin.enabled {
        PluginStatus::Enabled
    } else {
        PluginStatus::Disabled
    }
}

/// Semantic tone for a plugin status.
pub fn status_tone(status: PluginStatus) -> Tone {
    match status {
        PluginStatus::Enabled => Tone::Ok,
        PluginStatus::Disabled => Tone::Neutral,
        PluginStatus::Incompatible => Tone::Warn,
        PluginStatus::Error => Tone::Err,
    }
}

/// Shape/character redundancy for a plugin status.
pub fn status_glyph(status: PluginStatus) -> &'static str {
    match status {
        PluginStatus::Enabled => "\u{2713}",
        PluginStatus::Disabled => "\u{2013}",
        PluginStatus::Incompatible => "!",
        PluginStatus::Error => "\u{00d7}",
    }
}

/// Case-insensitive filter over name, id, author, version, description and
/// capability labels. Empty query returns all indices.
pub fn filter_plugins(plugins: &[PluginInfo], query: &str) -> Vec<usize> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return (0..plugins.len()).collect();
    }
    plugins
        .iter()
        .enumerate()
        .filter(|(_, plugin)| {
            let mut haystack = format!(
                "{} {} {} {} {}",
                plugin.name,
                plugin.id,
                plugin.author,
                plugin.version,
                plugin.description.as_deref().unwrap_or("")
            );
            for capability in &plugin.capabilities {
                haystack.push(' ');
                haystack.push_str(&capability.label);
                haystack.push(' ');
                haystack.push_str(&capability.id);
            }
            haystack.to_lowercase().contains(&needle)
        })
        .map(|(index, _)| index)
        .collect()
}

/// Number of currently enabled (and compatible) plugins.
pub fn enabled_count(plugins: &[PluginInfo]) -> usize {
    plugins
        .iter()
        .filter(|plugin| plugin_status(plugin) == PluginStatus::Enabled)
        .count()
}

/// `(granted, total)` capability counts.
pub fn capability_counts(plugin: &PluginInfo) -> (usize, usize) {
    let granted = plugin
        .capabilities
        .iter()
        .filter(|capability| capability.granted)
        .count();
    (granted, plugin.capabilities.len())
}

/// Glyph used for a capability id (symbols only; labels come from props).
pub fn capability_icon(id: &str) -> &'static str {
    match id {
        "logic-elements" => "\u{25c8}",
        "test-generator" => "\u{2713}",
        "importer" => "\u{21e5}",
        "hdl-template" => "\u{2261}",
        "filesystem" => "\u{25a4}",
        "network" => "\u{21c4}",
        "clock" => "\u{25f7}",
        _ => "\u{2022}",
    }
}

/// Height of one plugin row.
pub fn plugin_row_height(theme: &Theme) -> f32 {
    theme.layout.row * PLUGIN_ROW_RATIO
}

/// Width of the plugin list column.
pub fn list_width(theme: &Theme) -> f32 {
    theme.layout.left_panel
}

/// Labels for the plugin manager. `from_lang` fills the shared i18n keys;
/// callers override the remaining strings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginManagerLabels {
    pub title: String,
    pub empty: String,
    pub search_placeholder: String,
    pub install: String,
    pub uninstall: String,
    pub reload: String,
    pub enable: String,
    pub disable: String,
    pub capabilities: String,
    pub granted: String,
    pub denied: String,
    pub elements: String,
    pub author: String,
    pub version: String,
    pub abi: String,
    pub incompatible: String,
    pub migration_hint: String,
    pub sha256: String,
    pub path: String,
    pub error: String,
    pub enabled: String,
    pub disabled: String,
    pub no_selection: String,
}

impl PluginManagerLabels {
    pub fn from_lang(lang: Language) -> Self {
        Self {
            title: t(lang, "settings.plugins").to_owned(),
            empty: t(lang, "palette.empty").to_owned(),
            ..Self::default()
        }
    }
}

/// Props accepted by [`render`] / [`render_with_handlers`].
#[derive(Clone, Debug)]
pub struct PluginManagerProps {
    pub id: String,
    pub plugins: Vec<PluginInfo>,
    pub selected: Option<usize>,
    pub query: String,
    pub labels: PluginManagerLabels,
}

impl Default for PluginManagerProps {
    fn default() -> Self {
        Self {
            id: "plugin-manager".to_owned(),
            plugins: Vec::new(),
            selected: None,
            query: String::new(),
            labels: PluginManagerLabels::default(),
        }
    }
}

/// Emitted when a plugin row is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginSelected {
    pub index: usize,
}

/// Emitted when a plugin's enable switch is toggled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginToggled {
    pub index: usize,
    pub enabled: bool,
}

/// Emitted when the install button is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginInstallClicked;

/// Emitted when uninstall is clicked for a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginUninstall {
    pub index: usize,
}

/// Emitted when reload is clicked for a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PluginReload {
    pub index: usize,
}

/// Emitted when the search box is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchFocused;

/// Emitted when the search clear button is clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchCleared;

/// Optional callbacks for the plugin manager.
#[derive(Clone, Default)]
pub struct PluginManagerHandlers {
    pub on_select: Option<Handler<PluginSelected>>,
    pub on_toggle: Option<Handler<PluginToggled>>,
    pub on_install: Option<Handler<PluginInstallClicked>>,
    pub on_uninstall: Option<Handler<PluginUninstall>>,
    pub on_reload: Option<Handler<PluginReload>>,
    pub on_search_focus: Option<Handler<SearchFocused>>,
    pub on_search_clear: Option<Handler<SearchCleared>>,
}

/// Renders the plugin manager without callbacks.
pub fn render(theme: &Theme, props: &PluginManagerProps) -> Div {
    render_with_handlers(theme, props, PluginManagerHandlers::default())
}

/// Renders the plugin manager with optional callbacks.
pub fn render_with_handlers(
    theme: &Theme,
    props: &PluginManagerProps,
    handlers: PluginManagerHandlers,
) -> Div {
    render_with_search(theme, props, handlers, None)
}

/// Renders the plugin manager with an optional caller-supplied search input
/// element (for example an IME-capable text field) replacing the built-in
/// search box.
pub fn render_with_search(
    theme: &Theme,
    props: &PluginManagerProps,
    handlers: PluginManagerHandlers,
    search: Option<gpui::AnyElement>,
) -> Div {
    let tokens = &theme.tokens;
    let root = div()
        .flex()
        .flex_col()
        .size_full()
        .bg(tokens.bg)
        .text_color(tokens.ink)
        .child(render_header(theme, props, &handlers, search));
    if props.plugins.is_empty() {
        return root.child(div().flex_1().flex().items_center().justify_center().child(
            widgets::empty_state(theme, props.labels.empty.clone(), None),
        ));
    }
    let visible = filter_plugins(&props.plugins, &props.query);
    let mut body = div().flex().flex_row().flex_1().min_h(px(0.));
    body = body.child(render_list(theme, props, &visible, &handlers));
    body = body.child(render_detail(theme, props, &handlers));
    root.child(body)
}

fn render_header(
    theme: &Theme,
    props: &PluginManagerProps,
    handlers: &PluginManagerHandlers,
    search: Option<gpui::AnyElement>,
) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let mut left = div().flex().flex_row().items_center().gap(px(space::S2));
    if !labels.title.is_empty() {
        left = left.child(
            div()
                .text_size(px(theme.sizes.sm))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink)
                .whitespace_nowrap()
                .child(labels.title.clone()),
        );
    }
    left = left.child(
        div()
            .font_family(theme.fonts.mono.clone())
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.ink3)
            .whitespace_nowrap()
            .child(format!(
                "{} / {}",
                enabled_count(&props.plugins),
                props.plugins.len()
            )),
    );

    let search = if let Some(search) = search {
        div()
            .flex_1()
            .max_w(px(theme.layout.palette_width))
            .child(search)
            .into_any_element()
    } else {
        let mut search = widgets::input_container(
            theme,
            ElementId::Name(SharedString::from(format!("{}-search", props.id))),
            widgets::InputState::new(),
            None,
        )
        .flex_1()
        .max_w(px(theme.layout.palette_width));
        if let Some(callback) = &handlers.on_search_focus {
            let callback = callback.clone();
            search = search.on_click(move |_, window, cx| callback(&SearchFocused, window, cx));
        }
        if props.query.is_empty() {
            if !labels.search_placeholder.is_empty() {
                search = search.child(widgets::input_placeholder(
                    theme,
                    labels.search_placeholder.clone(),
                ));
            }
        } else {
            search = search.child(props.query.clone());
        }
        if !props.query.is_empty() {
            let mut clear = widgets::icon_button_glyph(
                theme,
                ElementId::Name(SharedString::from(format!("{}-clear", props.id))),
                "\u{00d7}",
                widgets::ButtonVariant::Ghost,
                widgets::ButtonSize::Sm,
                widgets::ControlState::new(),
                None,
            )
            .text_color(tokens.ink3);
            if let Some(callback) = &handlers.on_search_clear {
                let callback = callback.clone();
                clear = clear.on_click(move |_, window, cx| callback(&SearchCleared, window, cx));
            }
            search = search.child(clear);
        }
        search.into_any_element()
    };

    let mut right = div().flex().flex_row().items_center().gap(px(space::S2));
    if !labels.install.is_empty() {
        let mut install = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("{}-install", props.id))),
            labels.install.clone(),
            widgets::ButtonVariant::Primary,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        );
        if let Some(callback) = &handlers.on_install {
            let callback = callback.clone();
            install =
                install.on_click(move |_, window, cx| callback(&PluginInstallClicked, window, cx));
        }
        right = right.child(install);
    }

    div()
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(space::S3))
        .h(px(theme.layout.toolbar))
        .px(px(space::S3))
        .bg(tokens.surface)
        .border_b_1()
        .border_color(tokens.line)
        .child(left)
        .child(search)
        .child(right)
}

fn render_list(
    theme: &Theme,
    props: &PluginManagerProps,
    visible: &[usize],
    handlers: &PluginManagerHandlers,
) -> gpui::Stateful<Div> {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let row_h = plugin_row_height(theme);
    let mut list = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-list",
            props.id
        ))))
        .flex()
        .flex_col()
        .w(px(list_width(theme)))
        .flex_shrink_0()
        .h_full()
        .overflow_y_scroll()
        .bg(tokens.surface)
        .border_r_1()
        .border_color(tokens.line);
    if visible.is_empty() {
        list = list.child(
            div()
                .p(px(space::S3))
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(labels.empty.clone()),
        );
    }
    for &index in visible {
        let plugin = &props.plugins[index];
        let selected = props.selected == Some(index);
        let status = plugin_status(plugin);
        let clear = transparent(tokens.surface);
        let mut row = div()
            .id(ElementId::named_usize(
                SharedString::from(format!("{}-plugin", props.id)),
                index,
            ))
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .h(px(row_h))
            .pr(px(space::S3))
            .pl(px(space::S2))
            .bg(if selected { tokens.accent_soft } else { clear })
            .border_b_1()
            .border_color(tokens.line)
            .cursor_pointer()
            .hover(|style| style.bg(tokens.hover))
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(widgets::ACCENT_STROKE))
                    .h(px(row_h - space::S2))
                    .rounded(px(theme.radii.xs))
                    .bg(if selected { tokens.accent } else { clear }),
            )
            .child(widgets::status_dot(theme, status_tone(status), space::S2))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(space::S0))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(space::S1))
                            .child(
                                div()
                                    .text_size(px(theme.sizes.sm))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tokens.ink)
                                    .truncate()
                                    .child(plugin.name.clone()),
                            )
                            .child(
                                div()
                                    .font_family(theme.fonts.mono.clone())
                                    .text_size(px(theme.sizes.xs))
                                    .text_color(tokens.ink3)
                                    .whitespace_nowrap()
                                    .child(plugin.version.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(space::S1))
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .truncate()
                            .child(plugin.author.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S1))
                    .child(widgets::badge(
                        theme,
                        format!("{} {}", labels.abi, plugin.abi_version),
                    ))
                    .child(
                        div()
                            .text_size(px(theme.sizes.xs))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(status_tone(status).color(tokens))
                            .child(status_glyph(status).to_owned()),
                    ),
            );
        let callback = handlers.on_toggle.clone();
        let enabled = plugin.enabled;
        let can_toggle = can_enable(plugin);
        let switch = widgets::switch(
            theme,
            ElementId::Name(SharedString::from(format!("{}-toggle-{index}", props.id))),
            enabled,
            widgets::ControlState {
                disabled: !can_toggle,
                selected: enabled,
            },
            None,
            move |event, window, cx| {
                cx.stop_propagation();
                if let Some(callback) = &callback {
                    callback(
                        &PluginToggled {
                            index,
                            enabled: event.0,
                        },
                        window,
                        cx,
                    );
                }
            },
        );
        row = row.child(switch);
        if let Some(callback) = &handlers.on_select {
            let callback = callback.clone();
            row = row.on_click(move |_, window, cx| {
                callback(&PluginSelected { index }, window, cx);
            });
        }
        list = list.child(row);
    }
    list
}

fn render_detail(
    theme: &Theme,
    props: &PluginManagerProps,
    handlers: &PluginManagerHandlers,
) -> Div {
    let tokens = &theme.tokens;
    let labels = &props.labels;
    let Some(index) = props.selected else {
        return div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(widgets::empty_state(
                theme,
                if labels.no_selection.is_empty() {
                    labels.empty.clone()
                } else {
                    labels.no_selection.clone()
                },
                None,
            ));
    };
    let Some(plugin) = props.plugins.get(index) else {
        return div()
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .child(widgets::empty_state(theme, labels.empty.clone(), None));
    };
    let status = plugin_status(plugin);
    let compatible = abi_compatible(plugin);
    let (granted, total) = capability_counts(plugin);

    let mut body = div()
        .id(ElementId::Name(SharedString::from(format!(
            "{}-detail",
            props.id
        ))))
        .flex()
        .flex_col()
        .gap(px(space::S3))
        .flex_1()
        .min_h(px(0.))
        .p(px(space::S4))
        .overflow_y_scroll();

    let mut title_row = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(theme.sizes.lg))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink)
                .child(plugin.name.clone()),
        )
        .child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(plugin.version.clone()),
        )
        .child(widgets::status_badge(
            theme,
            status_label(status, labels),
            status_tone(status),
        ));
    if !compatible {
        title_row = title_row.child(widgets::status_badge(
            theme,
            format!("{} {}", labels.abi, plugin.abi_version),
            Tone::Warn,
        ));
    }
    body = body.child(title_row);

    let mut meta = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(space::S3))
        .text_size(px(theme.sizes.xs))
        .text_color(tokens.ink2);
    if !labels.author.is_empty() {
        meta = meta.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S1))
                .child(format!("{}:", labels.author))
                .child(div().text_color(tokens.ink).child(plugin.author.clone())),
        );
    }
    if !labels.elements.is_empty() {
        meta = meta.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S1))
                .child(format!("{}:", labels.elements))
                .child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_color(tokens.ink)
                        .child(plugin.element_count.to_string()),
                ),
        );
    }
    if !labels.abi.is_empty() {
        meta = meta.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S1))
                .child(format!("{}:", labels.abi))
                .child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_color(if compatible { tokens.ink } else { tokens.warn })
                        .child(format!("{} / {}", plugin.abi_version, plugin.supported_abi)),
                ),
        );
    }
    body = body.child(meta);

    if let Some(description) = &plugin.description {
        body = body.child(
            div()
                .text_size(px(theme.sizes.sm))
                .text_color(tokens.ink2)
                .child(description.clone()),
        );
    }
    if let Some(error) = &plugin.error {
        let mut banner = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S2))
            .rounded(px(theme.radii.sm))
            .bg(tokens.raised)
            .border_1()
            .border_color(tokens.err)
            .text_size(px(theme.sizes.xs))
            .text_color(tokens.err)
            .child(widgets::status_dot(theme, Tone::Err, space::S2));
        if !labels.error.is_empty() {
            banner = banner.child(format!("{}:", labels.error));
        }
        banner = banner.child(
            div()
                .flex_1()
                .min_w(px(0.))
                .text_color(tokens.ink)
                .child(error.clone()),
        );
        body = body.child(banner);
    }
    if !compatible && !labels.migration_hint.is_empty() {
        body = body.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .px(px(space::S3))
                .py(px(space::S2))
                .rounded(px(theme.radii.sm))
                .bg(tokens.raised)
                .border_1()
                .border_color(tokens.warn)
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink2)
                .child(widgets::status_dot(theme, Tone::Warn, space::S2))
                .child(labels.migration_hint.clone()),
        );
    }

    let mut hashes = div().flex().flex_col().gap(px(space::S1));
    if let Some(sha256) = &plugin.sha256 {
        hashes = hashes.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .text_size(px(theme.sizes.xs))
                .child(div().text_color(tokens.ink3).child(labels.sha256.clone()))
                .child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_color(tokens.ink2)
                        .truncate()
                        .child(sha256.clone()),
                ),
        );
    }
    if let Some(path) = &plugin.path {
        hashes = hashes.child(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(space::S2))
                .text_size(px(theme.sizes.xs))
                .child(div().text_color(tokens.ink3).child(labels.path.clone()))
                .child(
                    div()
                        .font_family(theme.fonts.mono.clone())
                        .text_color(tokens.ink2)
                        .truncate()
                        .child(path.clone()),
                ),
        );
    }
    body = body.child(hashes);

    // Capability declarations.
    let cap_header = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::S2))
        .child(
            div()
                .text_size(px(theme.sizes.xs))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tokens.ink2)
                .child(labels.capabilities.clone()),
        )
        .child(
            div()
                .font_family(theme.fonts.mono.clone())
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(format!("{granted} / {total}")),
        );
    body = body.child(cap_header);
    let mut caps = div()
        .flex()
        .flex_col()
        .rounded(px(theme.radii.sm))
        .border_1()
        .border_color(tokens.line)
        .overflow_hidden();
    if plugin.capabilities.is_empty() {
        caps = caps.child(
            div()
                .px(px(space::S3))
                .py(px(space::S2))
                .text_size(px(theme.sizes.xs))
                .text_color(tokens.ink3)
                .child(labels.empty.clone()),
        );
    }
    for capability in &plugin.capabilities {
        let tone = if capability.granted {
            Tone::Ok
        } else {
            Tone::Neutral
        };
        let mut row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S2))
            .px(px(space::S3))
            .py(px(space::S2))
            .border_b_1()
            .border_color(tokens.line)
            .child(
                div()
                    .font_family(theme.fonts.mono.clone())
                    .text_size(px(theme.sizes.sm))
                    .text_color(tokens.ink2)
                    .child(capability_icon(&capability.id)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .gap(px(space::S0))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .text_color(tokens.ink)
                            .child(capability.label.clone()),
                    ),
            );
        if let Some(description) = &capability.description {
            row = row.child(
                div()
                    .text_size(px(theme.sizes.xs))
                    .text_color(tokens.ink3)
                    .truncate()
                    .child(description.clone()),
            );
        }
        row = row.child(widgets::status_badge(
            theme,
            if capability.granted {
                labels.granted.clone()
            } else {
                labels.denied.clone()
            },
            tone,
        ));
        caps = caps.child(row);
    }
    body = body.child(caps);

    // Actions.
    let mut actions = div().flex().flex_row().items_center().gap(px(space::S2));
    if !labels.enable.is_empty() || !labels.disable.is_empty() {
        let label = if plugin.enabled {
            labels.disable.clone()
        } else {
            labels.enable.clone()
        };
        if !label.is_empty() {
            let mut toggle = widgets::button(
                theme,
                ElementId::Name(SharedString::from(format!("{}-enable", props.id))),
                label,
                if plugin.enabled {
                    widgets::ButtonVariant::Secondary
                } else {
                    widgets::ButtonVariant::Primary
                },
                widgets::ButtonSize::Sm,
                widgets::ControlState {
                    disabled: !can_enable(plugin),
                    selected: plugin.enabled,
                },
                None,
            );
            if can_enable(plugin) {
                let callback = handlers.on_toggle.clone();
                let enabled = plugin.enabled;
                toggle = toggle.on_click(move |_, window, cx| {
                    if let Some(callback) = &callback {
                        callback(
                            &PluginToggled {
                                index,
                                enabled: !enabled,
                            },
                            window,
                            cx,
                        );
                    }
                });
            }
            actions = actions.child(toggle);
        }
    }
    if !labels.reload.is_empty() {
        let mut reload = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("{}-reload", props.id))),
            labels.reload.clone(),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        );
        if let Some(callback) = &handlers.on_reload {
            let callback = callback.clone();
            reload = reload.on_click(move |_, window, cx| {
                callback(&PluginReload { index }, window, cx);
            });
        }
        actions = actions.child(reload);
    }
    if !labels.uninstall.is_empty() {
        let mut uninstall = widgets::button(
            theme,
            ElementId::Name(SharedString::from(format!("{}-uninstall", props.id))),
            labels.uninstall.clone(),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        );
        if let Some(callback) = &handlers.on_uninstall {
            let callback = callback.clone();
            uninstall = uninstall.on_click(move |_, window, cx| {
                callback(&PluginUninstall { index }, window, cx);
            });
        }
        actions = actions.child(uninstall);
    }
    body = body.child(actions);

    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w(px(0.))
        .min_h(px(0.))
        .bg(tokens.bg)
        .child(body)
}

fn status_label(status: PluginStatus, labels: &PluginManagerLabels) -> String {
    match status {
        PluginStatus::Enabled => labels.enabled.clone(),
        PluginStatus::Disabled => labels.disabled.clone(),
        PluginStatus::Incompatible => labels.incompatible.clone(),
        PluginStatus::Error => labels.error.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens::ThemeId;

    fn sample_plugins() -> Vec<PluginInfo> {
        vec![
            PluginInfo::new("gate-pack", "Gate Pack", "1.2.0", "Alice", 1, 1)
                .with_enabled(true)
                .with_element_count(4)
                .with_description("Custom logic gates")
                .with_capability(
                    PluginCapability::new("logic-elements", "Logic elements", true)
                        .with_description("Provide logic elements"),
                )
                .with_capability(PluginCapability::new("clock", "Clock", false)),
            PluginInfo::new("old-plugin", "Old Plugin", "0.9.0", "Bob", 0, 1)
                .with_enabled(true)
                .with_capability(PluginCapability::new("importer", "Importer", true)),
            PluginInfo::new("broken", "Broken", "2.0.0", "Carol", 1, 1)
                .with_error("trap during init"),
        ]
    }

    #[test]
    fn abi_and_status_derivation() {
        let plugins = sample_plugins();
        assert!(abi_compatible(&plugins[0]));
        assert!(!abi_compatible(&plugins[1]));
        assert!(can_enable(&plugins[0]));
        assert!(!can_enable(&plugins[1]));
        assert!(!can_enable(&plugins[2]));
        assert_eq!(plugin_status(&plugins[0]), PluginStatus::Enabled);
        assert_eq!(plugin_status(&plugins[1]), PluginStatus::Incompatible);
        assert_eq!(plugin_status(&plugins[2]), PluginStatus::Error);
        let disabled = PluginInfo::new("d", "D", "1.0", "A", 1, 1);
        assert_eq!(plugin_status(&disabled), PluginStatus::Disabled);
        assert_eq!(status_tone(PluginStatus::Enabled), Tone::Ok);
        assert_eq!(status_tone(PluginStatus::Disabled), Tone::Neutral);
        assert_eq!(status_tone(PluginStatus::Incompatible), Tone::Warn);
        assert_eq!(status_tone(PluginStatus::Error), Tone::Err);
        assert_ne!(
            status_glyph(PluginStatus::Enabled),
            status_glyph(PluginStatus::Error)
        );
    }

    #[test]
    fn filtering_is_case_insensitive_and_matches_capabilities() {
        let plugins = sample_plugins();
        assert_eq!(filter_plugins(&plugins, ""), vec![0, 1, 2]);
        assert_eq!(filter_plugins(&plugins, "  "), vec![0, 1, 2]);
        assert_eq!(filter_plugins(&plugins, "GATE"), vec![0]);
        assert_eq!(filter_plugins(&plugins, "bob"), vec![1]);
        assert_eq!(filter_plugins(&plugins, "importer"), vec![1]);
        assert_eq!(filter_plugins(&plugins, "logic elements"), vec![0]);
        assert_eq!(filter_plugins(&plugins, "1.2.0"), vec![0]);
        assert!(filter_plugins(&plugins, "zzz").is_empty());
    }

    #[test]
    fn counts_and_capability_icons() {
        let plugins = sample_plugins();
        assert_eq!(enabled_count(&plugins), 1);
        assert_eq!(capability_counts(&plugins[0]), (1, 2));
        assert_eq!(capability_counts(&plugins[2]), (0, 0));
        assert_eq!(capability_icon("logic-elements"), "\u{25c8}");
        assert_eq!(capability_icon("filesystem"), "\u{25a4}");
        assert_eq!(capability_icon("unknown"), "\u{2022}");
    }

    #[test]
    fn layout_metrics_derive_from_theme() {
        let t = Theme::from_id(ThemeId::ClearLight);
        assert_eq!(plugin_row_height(&t), t.layout.row * 2.0);
        assert_eq!(list_width(&t), t.layout.left_panel);
    }

    #[test]
    fn labels_use_i18n_defaults() {
        let zh = PluginManagerLabels::from_lang(Language::Zh);
        assert_eq!(zh.title, t(Language::Zh, "settings.plugins"));
        assert_eq!(zh.empty, t(Language::Zh, "palette.empty"));
        let en = PluginManagerLabels::from_lang(Language::En);
        assert_eq!(en.title, t(Language::En, "settings.plugins"));
    }
}
