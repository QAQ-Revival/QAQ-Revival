//! Single values of `eff.ini`, read and written in place.

/// The lines of a file with the section each is in, in lower case.
fn sections<'a>(lines: &'a [&'a str]) -> impl Iterator<Item = (usize, &'a str, String)> + 'a {
    let mut section = String::new();
    lines.iter().enumerate().map(move |(index, line)| {
        let line = line.trim();
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.strip_suffix(']')) {
            section = name.trim().to_lowercase();
        }
        (index, line, section.clone())
    })
}

fn is_header(line: &str) -> bool {
    line.starts_with('[') && line.ends_with(']')
}

fn name(line: &str) -> String {
    line.split_once('=').map_or(String::new(), |(name, _)| name.trim().to_lowercase())
}

/// Changes one value of `[Hotkeys]` and leaves every other line as it was. `key` is in lower case.
pub fn write_eff_value(text: &str, key: &str, value: &str) -> String {
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let (mark, body) = text.strip_prefix('\u{feff}').map_or(("", text), |body| ("\u{feff}", body));
    let lines: Vec<&str> = body.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line)).collect();
    let entry = format!("{key}={value}");
    let (mut last, mut found) = (None, None);
    for (index, line, section) in sections(&lines) {
        if section != "hotkeys" {
            // Only the first section of that name counts.
            if last.is_some() {
                break;
            }
            continue;
        }
        if is_header(line) {
            if last.is_some() {
                break;
            }
            last = Some(index);
        } else if !line.is_empty() {
            if !line.starts_with([';', '#']) && name(line) == key {
                found = Some(index);
                break;
            }
            last = Some(index);
        }
    }
    let mut lines: Vec<&str> = lines.clone();
    match (found, last) {
        (Some(index), _) => lines[index] = &entry,
        (None, Some(index)) => lines.insert(index + 1, &entry),
        (None, None) => {
            while lines.last().is_some_and(|line| line.trim().is_empty()) {
                lines.pop();
            }
            if !lines.is_empty() {
                lines.push("");
            }
            lines.extend(["[Hotkeys]", &entry, ""]);
        }
    }
    mark.to_owned() + &lines.join(ending)
}

/// `menu_only`: the Mods' own keys stop responding, and only the Ins panel and the control pipe change
/// them.
pub fn is_menu_only(text: &str) -> bool {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let lines: Vec<&str> = text.lines().collect();
    let value = sections(&lines)
        .find(|(_, line, section)| section == "hotkeys" && !is_header(line) && name(line) == "menu_only")
        .and_then(|(_, line, _)| line.split_once('=').map(|(_, value)| value.trim().to_lowercase()));
    matches!(value.as_deref(), Some("true" | "1"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_value_changes_and_every_other_line_stays() {
        let text = "\u{feff}[General]\r\nx=1\r\n\r\n[Hotkeys]\r\n; reload=F9\r\nReload = F10\r\n\r\n[Other]\r\nreload=1\r\n";
        assert_eq!(write_eff_value(text, "reload", "F8"), text.replace("Reload = F10", "reload=F8"));
        let added = write_eff_value(text, "menu_only", "true");
        assert_eq!(added, text.replace("Reload = F10\r\n", "Reload = F10\r\nmenu_only=true\r\n"));
        assert!(is_menu_only(&added) && !is_menu_only(text));
        assert!(!is_menu_only("menu_only=true\n[Hotkeys]\n"));
        assert_eq!(write_eff_value("[General]\nx=1\n\n", "reload", "F8"), "[General]\nx=1\n\n[Hotkeys]\nreload=F8\n");
        assert_eq!(write_eff_value("", "reload", "F8"), "[Hotkeys]\nreload=F8\n");
        assert_eq!(write_eff_value("[Hotkeys]", "reload", "F8"), "[Hotkeys]\nreload=F8");
    }
}
