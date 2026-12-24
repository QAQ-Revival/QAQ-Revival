//! Text the way JavaScript writes it, for files and fingerprints the Electron manager, the
//! loaders and their tools also compute.

use std::{fmt::Write as _, io};

use serde::Serialize;
use serde_json::ser::{Formatter, PrettyFormatter};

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

/// `JSON.stringify(value, null, 2)`, for files people open.
pub fn stringify_pretty(value: &impl Serialize) -> String {
    let mut output = Vec::new();
    let mut serializer = serde_json::Serializer::with_formatter(&mut output, Pretty(PrettyFormatter::new()));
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

impl Formatter for Numbers {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(number(value).as_bytes())
    }
}

struct Pretty(PrettyFormatter<'static>);

impl Formatter for Pretty {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(number(value).as_bytes())
    }
    fn begin_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_array(writer)
    }
    fn end_array<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array(writer)
    }
    fn begin_array_value<W: ?Sized + io::Write>(&mut self, writer: &mut W, first: bool) -> io::Result<()> {
        self.0.begin_array_value(writer, first)
    }
    fn end_array_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_array_value(writer)
    }
    fn begin_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object(writer)
    }
    fn end_object<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object(writer)
    }
    fn begin_object_key<W: ?Sized + io::Write>(&mut self, writer: &mut W, first: bool) -> io::Result<()> {
        self.0.begin_object_key(writer, first)
    }
    fn begin_object_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.begin_object_value(writer)
    }
    fn end_object_value<W: ?Sized + io::Write>(&mut self, writer: &mut W) -> io::Result<()> {
        self.0.end_object_value(writer)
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
