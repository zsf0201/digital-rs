//! Keyboard shortcut reference shown by `Help → Keyboard Shortcuts`.
//!
//! Labels are i18n keys (no display text in this module). The rows mirror
//! `docs/parity/shortcuts.md`: the original Digital bindings first, then the
//! additive shortcuts introduced by the redesign (`Ctrl+K`, `Ctrl+,`,
//! `Ctrl+Shift+S`, `Ctrl+W`).

use digital_ui::Language;

pub struct ShortcutRow {
    /// Key caps shown at the left, already formatted (`"Ctrl+K"`).
    pub keys: &'static str,
    /// i18n key of the action description.
    pub label_key: &'static str,
}

pub struct ShortcutGroup {
    pub title_key: &'static str,
    pub rows: &'static [ShortcutRow],
}

impl ShortcutGroup {
    pub fn title(&self, lang: Language) -> &'static str {
        digital_ui::t(lang, self.title_key)
    }

    pub fn label(&self, row: &ShortcutRow, lang: Language) -> &'static str {
        digital_ui::t(lang, row.label_key)
    }
}

const fn row(keys: &'static str, label_key: &'static str) -> ShortcutRow {
    ShortcutRow { keys, label_key }
}

pub const SHORTCUT_GROUPS: &[ShortcutGroup] = &[
    ShortcutGroup {
        title_key: "shortcuts.group.global",
        rows: &[
            row("Ctrl+N", "cmd.new"),
            row("Ctrl+O", "cmd.open"),
            row("Ctrl+S", "cmd.save"),
            row("Ctrl+Z", "cmd.undo"),
            row("Ctrl+Y", "cmd.redo"),
            row("Ctrl+A", "cmd.select_all"),
            row("Ctrl+F", "menu.find"),
            row("Ctrl++", "menu.zoom_in"),
            row("Ctrl+-", "menu.zoom_out"),
            row("F1", "cmd.fit"),
            row("F4", "cmd.demo_mode"),
            row("F5", "cmd.toggle_left"),
            row("F6", "data_table.title"),
            row("F7", "cmd.fast_forward"),
            row("F8", "cmd.run_tests"),
            row("F9", "cmd.truth_table"),
            row("F11", "cmd.test_runner"),
            row("Ctrl+0…9", "shortcuts.favorite_save"),
            row("0…9", "shortcuts.favorite_restore"),
        ],
    },
    ShortcutGroup {
        title_key: "shortcuts.group.canvas",
        rows: &[
            row("R", "canvas.rotate"),
            row("F", "canvas.flip_wire"),
            row("S", "canvas.split_wire"),
            row("D", "canvas.wire_mode_diag"),
            row("T", "canvas.place_tunnel"),
            row("L", "canvas.repeat_place"),
            row("M", "canvas.merge_wires"),
            row("Q", "canvas.pipette_copy"),
            row("Ctrl+Q", "canvas.pipette_replace"),
            row("P", "canvas.program"),
            row("+ / -", "shortcuts.plus_minus"),
            row("Del", "cmd.delete"),
            row("Esc", "shortcuts.cancel"),
            row("Wheel", "shortcuts.zoom_wheel"),
            row("Right / Middle drag", "shortcuts.pan_drag"),
            row("Drag", "shortcuts.select_drag"),
        ],
    },
    ShortcutGroup {
        title_key: "shortcuts.group.simulation",
        rows: &[
            row("Space", "shortcuts.run_stop"),
            row("V", "cmd.step"),
            row("B", "cmd.run_to_break"),
            row("G", "cmd.run_micro"),
            row("C", "cmd.clock"),
            row("F7", "cmd.fast_forward"),
        ],
    },
    ShortcutGroup {
        title_key: "shortcuts.group.new",
        rows: &[
            row("Ctrl+K", "cmd.palette"),
            row("Ctrl+,", "cmd.settings"),
            row("Ctrl+Shift+S", "cmd.save_as"),
            row("Ctrl+W", "cmd.close"),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_reference_uses_defined_i18n_keys() {
        let known: Vec<&str> = digital_ui::STRINGS.iter().map(|(k, _, _)| *k).collect();
        for group in SHORTCUT_GROUPS {
            assert!(known.contains(&group.title_key), "{}", group.title_key);
            assert!(!group.rows.is_empty());
            for row in group.rows {
                assert!(
                    known.contains(&row.label_key),
                    "missing i18n key {} for {}",
                    row.label_key,
                    row.keys
                );
                assert!(!row.keys.is_empty());
            }
        }
    }

    #[test]
    fn original_and_new_bindings_are_present() {
        let flat: Vec<(&str, &str)> = SHORTCUT_GROUPS
            .iter()
            .flat_map(|g| g.rows.iter().map(|r| (g.title_key, r.keys)))
            .collect();
        for key in [
            "Ctrl+N", "Ctrl+S", "Ctrl+Z", "Ctrl+Y", "F1", "F4", "F5", "F6", "F7", "F8", "F9",
            "F11", "R", "F", "S", "D", "T", "Q", "P", "Del", "Esc", "Space", "V", "C",
        ] {
            assert!(
                flat.iter().any(|(_, k)| *k == key),
                "missing original key {key}"
            );
        }
        let new_group = SHORTCUT_GROUPS
            .iter()
            .find(|g| g.title_key == "shortcuts.group.new")
            .unwrap();
        let keys: Vec<&str> = new_group.rows.iter().map(|r| r.keys).collect();
        assert!(keys.contains(&"Ctrl+K"));
        assert!(keys.contains(&"Ctrl+,"));
        assert!(keys.contains(&"Ctrl+Shift+S"));
        assert!(keys.contains(&"Ctrl+W"));
    }
}
