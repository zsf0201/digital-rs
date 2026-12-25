//! Plugin manager view controller (COMP-13 / DEVIATION-01).
//!
//! Wraps the stateless [`digital_ui::views::plugin_manager`] renderer around a
//! persistent [`PluginRegistry`] stored under `<config>/plugins`.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use digital_plugin_host::{
    ABI_VERSION, CapabilitySet, PluginError, PluginInfo as HostPluginInfo, PluginManifest,
    PluginRegistry, RuntimeConfig, load_manifest,
};
use digital_ui::views::plugin_manager::{
    self as plugin_manager, PluginCapability, PluginInfo as UiPluginInfo, PluginInstallClicked,
    PluginManagerHandlers, PluginManagerLabels, PluginManagerProps, PluginReload, PluginSelected,
    PluginToggled, PluginUninstall, SearchCleared, SearchFocused, filter_plugins,
};
use digital_ui::{Language, Theme, t};
use gpui::{
    ClickEvent, Context, Div, ElementId, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    IntoElement, KeyDownEvent, ParentElement, Render, Subscription, Window, div, prelude::*, px,
};

use crate::skin;
use crate::text_input::{TextInput, TextInputEvent};
use digital_ui::widgets::{self, space};

/// Overlay height in `layout.row` units.
const PLUGIN_OVERLAY_ROWS: f32 = 20.0;

/// Events emitted by [`PluginView`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginViewEvent {
    /// The manager was closed.
    Close,
    /// Localized message for the shell toast.
    Toast(String),
}

/// Plugin manager overlay backed by the WASM plugin registry.
pub struct PluginView {
    lang: Language,
    dir: PathBuf,
    registry: PluginRegistry,
    plugins: Vec<UiPluginInfo>,
    selected: Option<usize>,
    query: String,
    search_focused: bool,
    search_input: Entity<TextInput>,
    _search_sub: Subscription,
    focus_handle: FocusHandle,
}

impl EventEmitter<PluginViewEvent> for PluginView {}

impl PluginView {
    pub fn new(lang: Language, cx: &mut Context<Self>) -> Self {
        let dir = digital_ui::config::config_dir().join("plugins");
        let _ = std::fs::create_dir_all(&dir);
        let registry = PluginRegistry::open(&dir, RuntimeConfig::default());
        let plugins = map_plugins(&registry, &dir);
        let selected = if plugins.is_empty() { None } else { Some(0) };
        let placeholder = t(lang, "plugins.search");
        let search_input = cx.new(|cx| TextInput::new(placeholder, cx));
        let search_sub = cx.subscribe(
            &search_input,
            |this: &mut Self, _input, event: &TextInputEvent, cx| match event {
                TextInputEvent::Changed(query) => {
                    this.query = query.clone();
                    this.sync_selection();
                    cx.notify();
                }
                TextInputEvent::Submitted(_) => {
                    this.select_first_visible();
                    this.search_focused = false;
                    cx.notify();
                }
            },
        );
        Self {
            lang,
            dir,
            registry,
            plugins,
            selected,
            query: String::new(),
            search_focused: false,
            search_input,
            _search_sub: search_sub,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_language(&mut self, lang: Language, cx: &mut Context<Self>) {
        self.lang = lang;
        let placeholder = t(lang, "plugins.search");
        self.search_input
            .update(cx, |input, cx| input.set_placeholder(placeholder, cx));
        cx.notify();
    }

    /// Re-reads the registry and refreshes the plugin list.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.reload();
        cx.notify();
    }

    fn reload(&mut self) {
        self.plugins = map_plugins(&self.registry, &self.dir);
        self.selected = clamp_selection(self.selected, self.plugins.len());
        self.sync_selection();
    }

    fn sync_selection(&mut self) {
        let visible = filter_plugins(&self.plugins, &self.query);
        self.selected = sync_visible_selection(&visible, self.selected);
    }

    fn select_first_visible(&mut self) {
        let visible = filter_plugins(&self.plugins, &self.query);
        if let Some(&index) = visible.first() {
            self.selected = Some(index);
        }
    }

    fn step_selection(&mut self, forward: bool) {
        let visible = filter_plugins(&self.plugins, &self.query);
        self.selected = step_visible_selection(&visible, self.selected, forward);
    }

    fn toggle_plugin(&mut self, index: usize, enabled: bool, cx: &mut Context<Self>) {
        let Some(plugin) = self.plugins.get(index) else {
            return;
        };
        let id = plugin.id.clone();
        let result = if enabled {
            self.registry.enable(&id)
        } else {
            self.registry.disable(&id)
        };
        match result {
            Ok(()) => {
                self.reload();
                cx.emit(PluginViewEvent::Toast(
                    t(self.lang, "plugins.toggled").to_owned(),
                ));
            }
            Err(error) => {
                cx.emit(PluginViewEvent::Toast(format!(
                    "{}: {error}",
                    t(self.lang, "plugins.error")
                )));
            }
        }
        cx.notify();
    }

    fn uninstall_plugin(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(plugin) = self.plugins.get(index) else {
            return;
        };
        let id = plugin.id.clone();
        match self.registry.uninstall(&id) {
            Ok(()) => {
                self.reload();
                cx.emit(PluginViewEvent::Toast(
                    t(self.lang, "plugins.uninstalled_ok").to_owned(),
                ));
            }
            Err(error) => {
                cx.emit(PluginViewEvent::Toast(format!(
                    "{}: {error}",
                    t(self.lang, "plugins.error")
                )));
            }
        }
        cx.notify();
    }

    fn reload_plugin(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(plugin) = self.plugins.get(index) else {
            return;
        };
        let id = plugin.id.clone();
        match self.registry.reload(&id) {
            Ok(_) => {
                self.reload();
                cx.emit(PluginViewEvent::Toast(
                    t(self.lang, "plugins.reloaded").to_owned(),
                ));
            }
            Err(error) => {
                cx.emit(PluginViewEvent::Toast(format!(
                    "{}: {error}",
                    t(self.lang, "plugins.error")
                )));
            }
        }
        cx.notify();
    }

    fn install_from_dialog(&mut self, cx: &mut Context<Self>) {
        let title = t(self.lang, "plugins.select_wasm");
        let Some(path) = rfd::FileDialog::new()
            .set_title(title)
            .add_filter(title, &["wasm"])
            .pick_file()
        else {
            return;
        };
        match install_wasm_file(&mut self.registry, &path) {
            Ok(id) => {
                self.reload();
                if let Some(index) = self.plugins.iter().position(|plugin| plugin.id == id) {
                    self.selected = Some(index);
                }
                self.query.clear();
                self.search_input
                    .update(cx, |input, cx| input.set_value("", cx));
                cx.emit(PluginViewEvent::Toast(
                    t(self.lang, "plugins.installed_ok").to_owned(),
                ));
            }
            Err(error) => {
                cx.emit(PluginViewEvent::Toast(format!(
                    "{}: {error}",
                    t(self.lang, "plugins.install_failed")
                )));
            }
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let key = ks.key.as_str();
        if key == "escape" {
            cx.stop_propagation();
            if !self.query.is_empty() {
                self.query.clear();
                self.search_input
                    .update(cx, |input, cx| input.set_content("", window, cx));
                self.sync_selection();
                cx.notify();
            } else {
                cx.emit(PluginViewEvent::Close);
            }
            return;
        }
        if key == "up" || key == "down" {
            cx.stop_propagation();
            self.step_selection(key == "down");
            cx.notify();
            return;
        }
        if (key == "enter" || key == "return") && (self.search_focused || !self.query.is_empty()) {
            cx.stop_propagation();
            self.select_first_visible();
            self.search_focused = false;
            cx.notify();
        }
    }

    fn render_titlebar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let tokens = &theme.tokens;
        let lang = self.lang;
        let dir_text = format!("{}: {}", t(lang, "plugins.dir"), self.dir.display());
        let install = widgets::button(
            theme,
            ElementId::Name("plugin-view-install".into()),
            t(lang, "plugins.install"),
            widgets::ButtonVariant::Primary,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        )
        .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
            this.install_from_dialog(cx);
        }));
        let close = widgets::button(
            theme,
            ElementId::Name("plugin-view-close".into()),
            t(lang, "view.close"),
            widgets::ButtonVariant::Ghost,
            widgets::ButtonSize::Sm,
            widgets::ControlState::new(),
            None,
        )
        .on_click(cx.listener(|_, _: &ClickEvent, _window, cx| {
            cx.emit(PluginViewEvent::Close);
        }));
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
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w(px(0.))
                    .gap(px(space::S0))
                    .child(
                        div()
                            .text_size(px(theme.sizes.sm))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tokens.ink)
                            .whitespace_nowrap()
                            .child(t(lang, "plugins.title")),
                    )
                    .child(
                        div()
                            .font_family(theme.fonts.mono.clone())
                            .text_size(px(theme.sizes.xs))
                            .text_color(tokens.ink3)
                            .truncate()
                            .child(dir_text),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(space::S2))
                    .child(install)
                    .child(close),
            )
    }
}

impl Focusable for PluginView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PluginView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let (overlay_w, overlay_h) = skin::fit_overlay_size(
            window,
            theme.layout.left_panel + theme.layout.palette_width,
            theme.layout.row * PLUGIN_OVERLAY_ROWS,
        );
        let props = PluginManagerProps {
            id: "plugin-view".to_owned(),
            plugins: self.plugins.clone(),
            selected: self.selected,
            query: self.query.clone(),
            labels: plugin_labels(self.lang),
        };
        let mut search_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(space::S1))
            .w_full()
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .child(self.search_input.clone()),
            );
        if !self.query.is_empty() {
            let clear = widgets::icon_button_glyph(
                &theme,
                ElementId::Name("plugin-view-search-clear".into()),
                "\u{00d7}",
                widgets::ButtonVariant::Ghost,
                widgets::ButtonSize::Sm,
                widgets::ControlState::new(),
                None,
            )
            .text_color(theme.tokens.ink3)
            .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
                this.query.clear();
                this.search_input
                    .update(cx, |input, cx| input.set_content("", window, cx));
                this.sync_selection();
                this.search_focused = true;
                cx.notify();
            }));
            search_row = search_row.child(clear);
        }
        let search = search_row.into_any_element();
        let this = cx.entity();
        let this_select = this.clone();
        let this_toggle = this.clone();
        let this_install = this.clone();
        let this_uninstall = this.clone();
        let this_reload = this.clone();
        let this_search = this.clone();
        let this_clear = this;
        let handlers = PluginManagerHandlers {
            on_select: Some(Rc::new(move |ev: &PluginSelected, _window, cx| {
                let index = ev.index;
                this_select.update(cx, |view, cx| {
                    view.selected = Some(index);
                    view.search_focused = false;
                    cx.notify();
                });
            })),
            on_toggle: Some(Rc::new(move |ev: &PluginToggled, _window, cx| {
                let index = ev.index;
                let enabled = ev.enabled;
                this_toggle.update(cx, |view, cx| view.toggle_plugin(index, enabled, cx));
            })),
            on_install: Some(Rc::new(move |_: &PluginInstallClicked, _window, cx| {
                this_install.update(cx, |view, cx| view.install_from_dialog(cx));
            })),
            on_uninstall: Some(Rc::new(move |ev: &PluginUninstall, _window, cx| {
                let index = ev.index;
                this_uninstall.update(cx, |view, cx| view.uninstall_plugin(index, cx));
            })),
            on_reload: Some(Rc::new(move |ev: &PluginReload, _window, cx| {
                let index = ev.index;
                this_reload.update(cx, |view, cx| view.reload_plugin(index, cx));
            })),
            on_search_focus: Some(Rc::new(move |_: &SearchFocused, window, cx| {
                this_search.update(cx, |view, cx| {
                    view.search_focused = true;
                    let handle = view.search_input.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    cx.notify();
                });
            })),
            on_search_clear: Some(Rc::new(move |_: &SearchCleared, window, cx| {
                this_clear.update(cx, |view, cx| {
                    view.query.clear();
                    view.search_input
                        .update(cx, |input, cx| input.set_content("", window, cx));
                    view.sync_selection();
                    view.search_focused = true;
                    cx.notify();
                });
            })),
        };
        skin::glass_overlay(&theme)
            .flex()
            .flex_col()
            .w(px(overlay_w))
            .h(px(overlay_h))
            .overflow_hidden()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_titlebar(&theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .child(plugin_manager::render_with_search(
                        &theme,
                        &props,
                        handlers,
                        Some(search),
                    )),
            )
    }
}

fn plugin_labels(lang: Language) -> PluginManagerLabels {
    let mut labels = PluginManagerLabels::from_lang(lang);
    labels.title = String::new();
    labels.empty = t(lang, "plugins.empty").to_owned();
    labels.search_placeholder = t(lang, "plugins.search").to_owned();
    labels.install = String::new();
    labels.uninstall = t(lang, "plugins.uninstall").to_owned();
    labels.reload = t(lang, "plugins.reload").to_owned();
    labels.enable = t(lang, "plugins.enable").to_owned();
    labels.disable = t(lang, "plugins.disable").to_owned();
    labels.capabilities = t(lang, "plugins.capabilities").to_owned();
    labels.granted = t(lang, "plugins.enabled").to_owned();
    labels.denied = t(lang, "plugins.disabled").to_owned();
    labels.elements = t(lang, "help.components").to_owned();
    labels.author = t(lang, "plugins.author").to_owned();
    labels.version = t(lang, "plugins.version").to_owned();
    labels.abi = t(lang, "plugins.abi").to_owned();
    labels.incompatible = t(lang, "plugins.incompatible").to_owned();
    labels.migration_hint = String::new();
    labels.sha256 = String::new();
    labels.path = t(lang, "plugins.dir").to_owned();
    labels.error = t(lang, "plugins.error").to_owned();
    labels.enabled = t(lang, "plugins.enabled").to_owned();
    labels.disabled = t(lang, "plugins.disabled").to_owned();
    labels.no_selection = t(lang, "view.empty").to_owned();
    labels
}

fn clamp_selection(selected: Option<usize>, len: usize) -> Option<usize> {
    if len == 0 {
        return None;
    }
    match selected {
        Some(index) if index < len => Some(index),
        Some(_) => Some(len - 1),
        None => None,
    }
}

fn sync_visible_selection(visible: &[usize], selected: Option<usize>) -> Option<usize> {
    if visible.is_empty() {
        return None;
    }
    match selected {
        Some(index) if visible.contains(&index) => Some(index),
        _ => Some(visible[0]),
    }
}

fn step_visible_selection(
    visible: &[usize],
    selected: Option<usize>,
    forward: bool,
) -> Option<usize> {
    if visible.is_empty() {
        return None;
    }
    let current = selected.and_then(|index| visible.iter().position(|item| *item == index));
    let next = match current {
        Some(position) if forward => (position + 1) % visible.len(),
        Some(position) => (position + visible.len() - 1) % visible.len(),
        None if forward => 0,
        None => visible.len() - 1,
    };
    Some(visible[next])
}

fn map_plugin_info(info: &HostPluginInfo, dir: &Path) -> UiPluginInfo {
    let capabilities = info
        .capabilities
        .iter()
        .map(|capability| {
            let id = capability.as_str().to_owned();
            let granted = info.granted.contains(capability);
            PluginCapability::new(id.clone(), id, granted)
        })
        .collect();
    let path = dir.join(&info.id).to_string_lossy().into_owned();
    UiPluginInfo {
        id: info.id.clone(),
        name: info.name.clone(),
        version: info.version.clone(),
        author: info.author.clone(),
        abi_version: info.abi,
        supported_abi: ABI_VERSION,
        enabled: info.enabled,
        capabilities,
        element_count: usize::from(info.element.is_some()),
        description: (!info.description.is_empty()).then(|| info.description.clone()),
        sha256: (!info.sha256.is_empty()).then(|| info.sha256.clone()),
        path: Some(path),
        error: None,
    }
}

fn map_load_error(id: &str, error: &PluginError, dir: &Path) -> UiPluginInfo {
    UiPluginInfo::new(id, id, "", "", 0, ABI_VERSION)
        .with_error(error.to_string())
        .with_path(dir.join(id).to_string_lossy().into_owned())
}

fn map_plugins(registry: &PluginRegistry, dir: &Path) -> Vec<UiPluginInfo> {
    let mut out: Vec<UiPluginInfo> = registry
        .list()
        .into_iter()
        .map(|info| map_plugin_info(&info, dir))
        .collect();
    for (id, error) in registry.load_errors() {
        out.push(map_load_error(id, error, dir));
    }
    out.sort_by_key(|plugin| plugin.id.clone());
    out
}

fn install_wasm_file(registry: &mut PluginRegistry, wasm_path: &Path) -> Result<String, String> {
    let manifest_path = wasm_path.with_file_name("plugin.toml");
    let result = if manifest_path.is_file() {
        let manifest = load_manifest(&manifest_path).map_err(|error| error.to_string())?;
        let granted = manifest.capabilities.clone();
        registry.install_from_files(&manifest_path, wasm_path, granted)
    } else {
        let stem = wasm_path
            .file_stem()
            .and_then(|name| name.to_str())
            .map(|name| name.trim())
            .filter(|name| !name.is_empty())
            .unwrap_or("plugin");
        let name: String = stem.chars().take(128).collect();
        let wasm = std::fs::read(wasm_path).map_err(|error| error.to_string())?;
        let manifest = PluginManifest::new(name, "0.1.0", "", ABI_VERSION);
        registry.install(manifest, wasm, CapabilitySet::new())
    };
    result
        .map(|handle| handle.id().to_string())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use digital_plugin_host::{Capability, ElementSpec};
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let unique = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "digital-rs-plugin-view-{tag}-{}-{unique}",
                std::process::id()
            ));
            std::fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn host_info(id: &str, name: &str, abi: u32) -> HostPluginInfo {
        HostPluginInfo {
            id: id.to_owned(),
            name: name.to_owned(),
            version: "1.0.0".to_owned(),
            author: "Alice".to_owned(),
            description: "Custom logic gates".to_owned(),
            abi,
            sha256: "abc123".to_owned(),
            enabled: true,
            capabilities: CapabilitySet::new(),
            granted: CapabilitySet::new(),
            element: Some(ElementSpec::new("Gate", Vec::new(), Vec::new())),
        }
    }

    #[test]
    fn empty_dir_opens_with_no_plugins() {
        let dir = TempDir::new("empty");
        let registry = PluginRegistry::open(dir.path(), RuntimeConfig::default());
        assert!(registry.is_empty());
        assert!(registry.load_errors().is_empty());
        assert!(map_plugins(&registry, dir.path()).is_empty());
    }

    #[test]
    fn mapping_preserves_metadata_and_capabilities() {
        let mut capabilities = CapabilitySet::new();
        capabilities.insert(Capability::Filesystem);
        capabilities.insert(Capability::Network);
        let mut granted = CapabilitySet::new();
        granted.insert(Capability::Filesystem);
        let mut host = host_info("gate-pack", "Gate Pack", ABI_VERSION);
        host.capabilities = capabilities;
        host.granted = granted;
        let dir = Path::new("/plugins");
        let mapped = map_plugin_info(&host, dir);
        assert_eq!(mapped.id, "gate-pack");
        assert_eq!(mapped.name, "Gate Pack");
        assert_eq!(mapped.version, "1.0.0");
        assert_eq!(mapped.author, "Alice");
        assert_eq!(mapped.abi_version, ABI_VERSION);
        assert_eq!(mapped.supported_abi, ABI_VERSION);
        assert!(mapped.enabled);
        assert_eq!(mapped.element_count, 1);
        assert_eq!(mapped.description.as_deref(), Some("Custom logic gates"));
        assert_eq!(mapped.sha256.as_deref(), Some("abc123"));
        let expected_path = dir.join("gate-pack").to_string_lossy().into_owned();
        assert_eq!(mapped.path.as_deref(), Some(expected_path.as_str()));
        assert!(mapped.error.is_none());
        assert_eq!(mapped.capabilities.len(), 2);
        let filesystem = mapped
            .capabilities
            .iter()
            .find(|capability| capability.id == "filesystem")
            .expect("filesystem capability");
        assert!(filesystem.granted);
        let network = mapped
            .capabilities
            .iter()
            .find(|capability| capability.id == "network")
            .expect("network capability");
        assert!(!network.granted);

        let mut empty = host;
        empty.description.clear();
        empty.sha256.clear();
        empty.element = None;
        let mapped = map_plugin_info(&empty, dir);
        assert!(mapped.description.is_none());
        assert!(mapped.sha256.is_none());
        assert_eq!(mapped.element_count, 0);
    }

    #[test]
    fn load_errors_are_listed_with_error() {
        let dir = TempDir::new("broken");
        let broken = dir.path().join("broken");
        std::fs::create_dir_all(&broken).expect("create broken plugin dir");
        std::fs::write(broken.join("plugin.toml"), "not valid toml [[[").expect("write manifest");
        let registry = PluginRegistry::open(dir.path(), RuntimeConfig::default());
        assert!(registry.is_empty());
        assert_eq!(registry.load_errors().len(), 1);
        let plugins = map_plugins(&registry, dir.path());
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].id, "broken");
        assert!(plugins[0].error.is_some());
        assert!(!plugins[0].enabled);
        assert_eq!(plugins[0].supported_abi, ABI_VERSION);
    }

    #[test]
    fn filtering_matches_mapped_plugins() {
        let dir = Path::new("/plugins");
        let gate = map_plugin_info(&host_info("gate-pack", "Gate Pack", ABI_VERSION), dir);
        let mut old_host = host_info("old-plugin", "Old Plugin", 0);
        old_host.description = "Legacy importer".to_owned();
        let old = map_plugin_info(&old_host, dir);
        let plugins = vec![gate, old];
        assert_eq!(filter_plugins(&plugins, ""), vec![0, 1]);
        assert_eq!(filter_plugins(&plugins, "gate"), vec![0]);
        assert_eq!(filter_plugins(&plugins, "old"), vec![1]);
        assert!(filter_plugins(&plugins, "zzz").is_empty());
    }

    #[test]
    fn install_rejects_invalid_wasm() {
        let dir = TempDir::new("install");
        let mut registry = PluginRegistry::open(dir.path(), RuntimeConfig::default());
        let wasm_path = dir.path().join("broken.wasm");
        std::fs::write(&wasm_path, b"not a wasm module").expect("write wasm");
        let result = install_wasm_file(&mut registry, &wasm_path);
        assert!(result.is_err());
        assert!(registry.is_empty());
    }

    #[test]
    fn selection_clamps_to_list_bounds() {
        assert_eq!(clamp_selection(None, 0), None);
        assert_eq!(clamp_selection(Some(0), 0), None);
        assert_eq!(clamp_selection(None, 3), None);
        assert_eq!(clamp_selection(Some(1), 3), Some(1));
        assert_eq!(clamp_selection(Some(5), 3), Some(2));
    }

    #[test]
    fn visible_selection_sync_and_step() {
        assert_eq!(sync_visible_selection(&[], Some(0)), None);
        assert_eq!(sync_visible_selection(&[2, 5], Some(5)), Some(5));
        assert_eq!(sync_visible_selection(&[2, 5], Some(1)), Some(2));
        assert_eq!(sync_visible_selection(&[2, 5], None), Some(2));
        assert_eq!(step_visible_selection(&[], Some(0), true), None);
        assert_eq!(step_visible_selection(&[2, 5, 7], Some(5), true), Some(7));
        assert_eq!(step_visible_selection(&[2, 5, 7], Some(7), true), Some(2));
        assert_eq!(step_visible_selection(&[2, 5, 7], Some(2), false), Some(7));
        assert_eq!(step_visible_selection(&[2, 5, 7], None, true), Some(2));
        assert_eq!(step_visible_selection(&[2, 5, 7], None, false), Some(7));
        assert_eq!(step_visible_selection(&[2, 5, 7], Some(99), true), Some(2));
    }
}
