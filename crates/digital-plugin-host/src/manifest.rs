//! `plugin.toml` manifest parsing and capability declarations.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

/// The only ABI version understood by this host.
pub const ABI_VERSION: u32 = 1;

/// Capabilities a plugin may declare in its manifest.  ABI 1 does not expose
/// any host imports for these capabilities yet, so they are declarative and
/// must be granted by the user before a plugin is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    Filesystem,
    Network,
    Clock,
}

impl Capability {
    pub fn parse(value: &str) -> Result<Self, ManifestError> {
        match value.trim().to_ascii_lowercase().as_str() {
            "filesystem" | "fs" | "file" => Ok(Capability::Filesystem),
            "network" | "net" | "tcp" => Ok(Capability::Network),
            "clock" | "time" => Ok(Capability::Clock),
            other => Err(ManifestError::UnknownCapability(other.to_string())),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Capability::Filesystem => "filesystem",
            Capability::Network => "network",
            Capability::Clock => "clock",
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A set of capabilities, kept sorted for deterministic serialization.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CapabilitySet {
    caps: BTreeSet<Capability>,
}

impl CapabilitySet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, capability: Capability) -> bool {
        self.caps.insert(capability)
    }

    pub fn remove(&mut self, capability: Capability) -> bool {
        self.caps.remove(&capability)
    }

    pub fn contains(&self, capability: Capability) -> bool {
        self.caps.contains(&capability)
    }

    pub fn is_empty(&self) -> bool {
        self.caps.is_empty()
    }

    pub fn len(&self) -> usize {
        self.caps.len()
    }

    pub fn iter(&self) -> impl Iterator<Item = Capability> + '_ {
        self.caps.iter().copied()
    }

    pub fn is_subset_of(&self, other: &CapabilitySet) -> bool {
        self.caps.is_subset(&other.caps)
    }

    /// Capabilities in `self` that are not present in `granted`.
    pub fn missing_from(&self, granted: &CapabilitySet) -> Vec<Capability> {
        self.caps.difference(&granted.caps).copied().collect()
    }

    pub fn to_strings(&self) -> Vec<String> {
        self.iter().map(|c| c.as_str().to_string()).collect()
    }
}

impl FromIterator<Capability> for CapabilitySet {
    fn from_iter<T: IntoIterator<Item = Capability>>(iter: T) -> Self {
        Self {
            caps: iter.into_iter().collect(),
        }
    }
}

/// Errors while parsing or validating a `plugin.toml` manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManifestError {
    Io(String),
    Parse(String),
    MissingField(&'static str),
    InvalidField {
        field: &'static str,
        message: String,
    },
    UnknownCapability(String),
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ManifestError::Io(message) => write!(f, "could not read manifest: {message}"),
            ManifestError::Parse(message) => write!(f, "invalid plugin.toml: {message}"),
            ManifestError::MissingField(field) => {
                write!(f, "plugin.toml is missing required field `{field}`")
            }
            ManifestError::InvalidField { field, message } => {
                write!(f, "invalid plugin.toml field `{field}`: {message}")
            }
            ManifestError::UnknownCapability(capability) => {
                write!(f, "unknown capability `{capability}`")
            }
        }
    }
}

impl std::error::Error for ManifestError {}

/// Parsed `plugin.toml` manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginManifest {
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    pub abi: u32,
    pub capabilities: CapabilitySet,
}

impl PluginManifest {
    pub fn new(
        name: impl Into<String>,
        version: impl Into<String>,
        author: impl Into<String>,
        abi: u32,
    ) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
            author: author.into(),
            description: String::new(),
            abi,
            capabilities: CapabilitySet::new(),
        }
    }

    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    pub fn with_capabilities(mut self, capabilities: impl IntoIterator<Item = Capability>) -> Self {
        self.capabilities = capabilities.into_iter().collect();
        self
    }

    /// Stable identifier used for the installation directory and registry
    /// lookups (slug of the display name).
    pub fn id(&self) -> String {
        slugify(&self.name)
    }

    pub fn validate(&self) -> Result<(), ManifestError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ManifestError::InvalidField {
                field: "name",
                message: "must not be empty".into(),
            });
        }
        if name.len() > 128 {
            return Err(ManifestError::InvalidField {
                field: "name",
                message: "must be at most 128 characters".into(),
            });
        }
        if name == "." || name == ".." || name.contains(['/', '\\', ':']) {
            return Err(ManifestError::InvalidField {
                field: "name",
                message: "must not contain path separators".into(),
            });
        }
        if name.chars().any(char::is_control) {
            return Err(ManifestError::InvalidField {
                field: "name",
                message: "must not contain control characters".into(),
            });
        }
        if self.version.trim().is_empty() {
            return Err(ManifestError::InvalidField {
                field: "version",
                message: "must not be empty".into(),
            });
        }
        if self.version.len() > 64 {
            return Err(ManifestError::InvalidField {
                field: "version",
                message: "must be at most 64 characters".into(),
            });
        }
        if self.author.len() > 256 {
            return Err(ManifestError::InvalidField {
                field: "author",
                message: "must be at most 256 characters".into(),
            });
        }
        if self.description.len() > 4096 {
            return Err(ManifestError::InvalidField {
                field: "description",
                message: "must be at most 4096 characters".into(),
            });
        }
        Ok(())
    }

    /// Serializes the manifest in the canonical `[plugin]` table form.
    pub fn to_toml(&self) -> String {
        let mut out = String::from("[plugin]\n");
        out.push_str(&format!("name = {}\n", toml_string(&self.name)));
        out.push_str(&format!("version = {}\n", toml_string(&self.version)));
        out.push_str(&format!("author = {}\n", toml_string(&self.author)));
        out.push_str(&format!(
            "description = {}\n",
            toml_string(&self.description)
        ));
        out.push_str(&format!("abi = {}\n", self.abi));
        let caps: Vec<String> = self
            .capabilities
            .iter()
            .map(|c| toml_string(c.as_str()))
            .collect();
        out.push_str(&format!("capabilities = [{}]\n", caps.join(", ")));
        out
    }
}

fn toml_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "plugin".to_string()
    } else {
        out
    }
}

/// Parses a `plugin.toml` string.  Both a `[plugin]` table and top-level keys
/// are accepted.
pub fn parse_manifest(source: &str) -> Result<PluginManifest, ManifestError> {
    let value: toml::Value = source
        .parse()
        .map_err(|e: toml::de::Error| ManifestError::Parse(e.to_string()))?;
    let root = value
        .as_table()
        .ok_or_else(|| ManifestError::Parse("manifest root must be a table".into()))?;
    let table = match root.get("plugin") {
        Some(plugin) => plugin
            .as_table()
            .ok_or_else(|| ManifestError::Parse("`plugin` must be a table".into()))?,
        None => root,
    };

    let name = required_string(table, "name")?;
    let version = required_string(table, "version")?;
    let author = optional_string(table, "author")?.unwrap_or_default();
    let description = optional_string(table, "description")?.unwrap_or_default();
    let abi = match table.get("abi") {
        Some(v) => {
            let n = v.as_integer().ok_or_else(|| ManifestError::InvalidField {
                field: "abi",
                message: "must be an integer".into(),
            })?;
            u32::try_from(n).map_err(|_| ManifestError::InvalidField {
                field: "abi",
                message: "must be a non-negative 32-bit integer".into(),
            })?
        }
        None => return Err(ManifestError::MissingField("abi")),
    };

    let mut capabilities = CapabilitySet::new();
    if let Some(value) = table.get("capabilities") {
        match value {
            toml::Value::Array(items) => {
                for item in items {
                    let s = item.as_str().ok_or_else(|| ManifestError::InvalidField {
                        field: "capabilities",
                        message: "must be an array of strings".into(),
                    })?;
                    capabilities.insert(Capability::parse(s)?);
                }
            }
            toml::Value::String(s) => {
                capabilities.insert(Capability::parse(s)?);
            }
            _ => {
                return Err(ManifestError::InvalidField {
                    field: "capabilities",
                    message: "must be an array of strings".into(),
                });
            }
        }
    }

    let manifest = PluginManifest {
        name,
        version,
        author,
        description,
        abi,
        capabilities,
    };
    manifest.validate()?;
    Ok(manifest)
}

fn required_string(table: &toml::Table, field: &'static str) -> Result<String, ManifestError> {
    match table.get(field) {
        Some(v) => v
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| ManifestError::InvalidField {
                field,
                message: "must be a string".into(),
            }),
        None => Err(ManifestError::MissingField(field)),
    }
}

fn optional_string(
    table: &toml::Table,
    field: &'static str,
) -> Result<Option<String>, ManifestError> {
    match table.get(field) {
        Some(v) => {
            v.as_str()
                .map(|s| Some(s.to_string()))
                .ok_or_else(|| ManifestError::InvalidField {
                    field,
                    message: "must be a string".into(),
                })
        }
        None => Ok(None),
    }
}

/// Reads and parses a `plugin.toml` file.
pub fn load_manifest(path: &Path) -> Result<PluginManifest, ManifestError> {
    let source = std::fs::read_to_string(path)
        .map_err(|e| ManifestError::Io(format!("{}: {e}", path.display())))?;
    parse_manifest(&source)
}
