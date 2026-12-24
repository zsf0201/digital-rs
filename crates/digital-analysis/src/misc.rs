//! Small analysis helpers (`LabelNumbering`, `SplitPinString`).

/// Java `LabelNumbering`: creates a unique label by inserting a number
/// before the trailing `n`/`^n` (or at the end).
pub struct LabelNumbering {
    name: String,
    pos: usize,
    use_index: bool,
}

impl LabelNumbering {
    pub fn new(name: &str) -> Self {
        let mut pos = name.len();
        let mut use_index = false;
        if name.ends_with("^n") {
            pos = name.len() - 2;
            use_index = !name.contains('_');
        } else if name.ends_with('n') {
            pos = name.len() - 1;
        }
        LabelNumbering {
            name: name.to_string(),
            pos,
            use_index,
        }
    }

    pub fn create(&self, exists: impl Fn(&str) -> bool) -> String {
        if exists(&self.name) {
            let mut n = 1usize;
            loop {
                let l = self.add_number(n);
                if !exists(&l) {
                    return l;
                }
                n += 1;
            }
        } else {
            self.name.clone()
        }
    }

    fn add_number(&self, n: usize) -> String {
        let prefix = &self.name[..self.pos];
        let suffix = &self.name[self.pos..];
        if self.use_index {
            format!("{prefix}_{n}{suffix}")
        } else {
            format!("{prefix}{n}{suffix}")
        }
    }
}

/// Java `SplitPinString`: splits a comma/semicolon separated pin list.
#[derive(Clone, Debug, Default)]
pub struct SplitPinString {
    pins: Vec<String>,
}

impl SplitPinString {
    pub fn create(pin_str: Option<&str>) -> Self {
        let Some(s) = pin_str else {
            return SplitPinString::default();
        };
        if s.trim().is_empty() {
            return SplitPinString::default();
        }
        let pins = s
            .split([',', ';'])
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect();
        SplitPinString { pins }
    }

    pub fn get_pin(&self, i: usize) -> Option<&str> {
        self.pins.get(i).map(|s| s.as_str())
    }
}
