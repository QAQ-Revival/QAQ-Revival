//! Text the way JavaScript writes it, for files and fingerprints the Electron manager, the
//! loaders and their tools also compute.

use std::{fmt::Write as _, io};

use serde::Serialize;

/// `JSON.stringify(value)`. Unlike `serde_json::to_string` a whole number has no fraction,
/// whatever type it is kept in.
pub fn stringify(value: &impl Serialize) -> String {
    let mut output = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut output, Numbers);
    if let Err(error) = value.serialize(&mut serializer) {
        log::error!("JSON: {error}");
    }
    String::from_utf8(output).unwrap_or_default()
}

/// `String(value)` of a number.
pub fn number(value: f64) -> String {
    let mut output = String::new();
    if value.fract() == 0. && value.abs() < 1e21 {
        let _ = write!(output, "{value:.0}");
        return if output == "-0" { "0".into() } else { output };
    }
    let _ = write!(output, "{}", serde_json::json!(value));
    output
}

struct Numbers;

impl serde_json::ser::Formatter for Numbers {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(number(value).as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn numbers_are_written_as_javascript_writes_them() {
        let value = json!({ "a": [1766638800123.4568, 1766638800000.0, 0.5, -0.0, 7], "b": "\u{1}\"\\中" });
        assert_eq!(stringify(&value), "{\"a\":[1766638800123.4568,1766638800000,0.5,0,7],\"b\":\"\\u0001\\\"\\\\中\"}");
        let text = "[1766638800123.4568,1761712345678.1235]";
        assert_eq!(stringify(&serde_json::from_str::<serde_json::Value>(text).unwrap()), text);
    }
}
