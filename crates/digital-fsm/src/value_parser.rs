//! Output assignment parser (port of `de.neemann.digital.fsm.ValueParser`).
//!
//! Assignments look like `R=1,Y=1` or `D=0001`; multi-character values are
//! split into individual bits named `D0`, `D1`, ... (least significant bit
//! first, matching the Java implementation). `x`/`X` denotes don't care (`2`).

use std::collections::BTreeMap;

use crate::error::FsmError;
use crate::truth_table::ModelAnalyserInfo;

#[derive(Clone, Debug, Default)]
pub struct ValueParser {
    values: String,
    value_map: BTreeMap<String, u8>,
}

impl ValueParser {
    pub fn new(values: impl Into<String>) -> Self {
        ValueParser {
            values: values.into(),
            value_map: BTreeMap::new(),
        }
    }

    pub fn values(&self) -> &str {
        &self.values
    }

    /// Parses the assignments without collecting bus information.
    pub fn parse(&mut self) -> Result<BTreeMap<String, u8>, FsmError> {
        self.parse_into(None)
    }

    /// Parses the assignments and records multi-bit output buses in `info`.
    pub fn parse_with_info(
        &mut self,
        info: &mut ModelAnalyserInfo,
    ) -> Result<BTreeMap<String, u8>, FsmError> {
        self.parse_into(Some(info))
    }

    fn parse_into(
        &mut self,
        mut info: Option<&mut ModelAnalyserInfo>,
    ) -> Result<BTreeMap<String, u8>, FsmError> {
        for tok in self.values.split([';', ',']).filter(|s| !s.is_empty()) {
            let Some(p) = tok.find('=') else {
                return Err(FsmError::InvalidOutputAssignment(self.values.clone()));
            };
            let key = tok[..p].trim();
            let val_str = tok[p + 1..].trim().to_lowercase();
            let chars: Vec<char> = val_str.chars().collect();
            if chars.len() == 1 {
                set_var_by_char(&mut self.value_map, key, chars[0])?;
            } else {
                let mut names = Vec::with_capacity(chars.len());
                for (i, ch) in chars.iter().rev().enumerate() {
                    let name = format!("{key}{i}");
                    set_var_by_char(&mut self.value_map, &name, *ch)?;
                    names.push(name);
                }
                if let Some(info) = info.as_deref_mut() {
                    info.add_output_bus(key, names);
                }
            }
        }
        Ok(self.value_map.clone())
    }
}

fn set_var_by_char(map: &mut BTreeMap<String, u8>, key: &str, ch: char) -> Result<(), FsmError> {
    let value = match ch {
        '0' => 0,
        '1' => 1,
        'x' => 2,
        other => return Err(FsmError::InvalidOutputAssignment(other.to_string())),
    };
    map.insert(key.to_string(), value);
    Ok(())
}

/// Convenience wrapper around [`ValueParser::parse`].
pub fn parse_values(values: &str) -> Result<BTreeMap<String, u8>, FsmError> {
    ValueParser::new(values).parse()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_single_and_dont_care() {
        let v = parse_values("A=1").unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v["A"], 1);

        let v = parse_values("A=1, B=X").unwrap();
        assert_eq!(v.len(), 2);
        assert_eq!(v["A"], 1);
        assert_eq!(v["B"], 2);
    }

    #[test]
    fn parses_multi_bit_and_bus_info() {
        let mut info = ModelAnalyserInfo::new();
        let v = ValueParser::new("A=1101")
            .parse_with_info(&mut info)
            .unwrap();
        assert_eq!(v.len(), 4);
        assert_eq!(v["A0"], 1);
        assert_eq!(v["A1"], 0);
        assert_eq!(v["A2"], 1);
        assert_eq!(v["A3"], 1);
        assert_eq!(info.output_buses.len(), 1);
        assert_eq!(info.output_buses[0].bus_name, "A");
        assert_eq!(
            info.output_buses[0].signal_names,
            vec!["A0", "A1", "A2", "A3"]
        );
    }

    #[test]
    fn separators_and_errors() {
        let v = parse_values("A=1;B=0,,C=x,").unwrap();
        assert_eq!(v.len(), 3);
        assert_eq!(v["A"], 1);
        assert_eq!(v["B"], 0);
        assert_eq!(v["C"], 2);
        assert_eq!(
            parse_values("A").unwrap_err().to_string(),
            "Wrong assignment to output (''A'')!"
        );
        assert_eq!(
            parse_values("A=12").unwrap_err().to_string(),
            "Wrong assignment to output (''2'')!"
        );
        assert_eq!(
            parse_values("A=Q").unwrap_err().to_string(),
            "Wrong assignment to output (''q'')!"
        );
    }
}
