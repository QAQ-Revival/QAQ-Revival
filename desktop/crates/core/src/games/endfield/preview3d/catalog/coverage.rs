//! Some modular bodies use a table of index buffers cut to fit different clothes.
//! Translate the two table layouts into ordinary guarded ranges, without running the scripts.

use super::{Command, Field, Script, Section, is_variable};
use std::collections::HashMap;

struct Row {
    guard: String,
    index: String,
    numbers: HashMap<String, u32>,
}

struct Table {
    binding: String,
    rows: Vec<Row>,
}

/// Invert the selector into a test on the actual switches for each possible table key.
fn keys(lines: &mut impl Iterator<Item = String>) -> Option<(&'static str, Vec<String>)> {
    let first = lines.next()?;
    if let Some(sum) = first.strip_prefix("local$variant=") {
        let [a, b, c]: [&str; 3] = sum.split('+').collect::<Vec<_>>().try_into().ok()?;
        let vars = [a.strip_suffix("*1")?, b.strip_suffix("*2")?, c.strip_suffix("*4")?];
        if !vars.iter().all(|name| is_variable(name)) {
            return None;
        }
        let test = |key: u32| {
            let bit = |i: usize| format!("{} == {}", vars[i], (key >> i) & 1);
            [0, 1, 2].map(bit).join(" && ")
        };
        return Some(("$variant", (0..8).map(test).collect()));
    }

    // With the top off the script uses a sentinel style, not the dress switch.
    let off = first.strip_prefix("local$style=")?.parse::<u32>().ok().filter(|v| *v <= 15)?;
    let enabled = lines.next()?;
    let top = lines.next()?;
    if lines.next()? != "endif" {
        return None;
    }
    let request = lines.next()?;
    let enabled = enabled.strip_prefix("if")?;
    let top = top.strip_prefix("$style=")?;
    let bottom = request.strip_prefix("local$request=$style*4+")?;
    if ![enabled, top, bottom].into_iter().all(is_variable) {
        return None;
    }
    let test = |key: u32| {
        let style = key / 4;
        let gate = if style == off { format!("!{enabled}") } else { format!("{enabled} && {top} == {style}") };
        format!("({gate} && {bottom} == {})", key % 4)
    };
    Some(("$request", (0..(off + 1) * 4).map(test).collect()))
}

fn read(section: &Section) -> Option<Table> {
    if section.commands.len() > 1024 || section.commands.iter().any(|c| c.value.len() > 512) {
        return None;
    }
    let mut lines = section.commands.iter().map(|c| c.value.split_whitespace().collect::<String>());
    let (selector, tests) = keys(&mut lines)?;
    let previous = lines.next()?;
    let previous = previous.strip_prefix(&format!("if{selector}!="))?;
    if !is_variable(previous) || lines.next()? != format!("{previous}={selector}") {
        return None;
    }
    let mut remaining = tests.into_iter().map(Some).collect::<Vec<_>>();
    let mut rows = Vec::new();
    let mut binding = None;
    loop {
        let line = lines.next()?;
        if line == "endif" {
            break;
        }
        let mut options = Vec::new();
        for case in line.strip_prefix("if")?.split("||") {
            let key = case.strip_prefix(&format!("{selector}=="))?.parse::<usize>().ok()?;
            options.push(remaining.get_mut(key)?.take()?);
        }
        let assignment = lines.next()?;
        let (name, source) = assignment.split_once("=ref")?;
        if !name.starts_with("ResourceActive") || !source.starts_with("Resource") || !source.contains("SkinVisibility")
        {
            return None;
        }
        let target = format!("ref{name}");
        if binding.as_ref().is_some_and(|previous| previous != &target) {
            return None;
        }
        binding = Some(target);
        let mut numbers = HashMap::new();
        loop {
            let value = lines.next()?;
            if value == "endif" {
                break;
            }
            let (var, n) = value.split_once('=')?;
            numbers.insert(var.to_owned(), n.parse().ok()?);
        }
        rows.push(Row { guard: options.join(" || "), index: source.to_owned(), numbers });
    }
    if remaining.iter().any(Option::is_some) || lines.next().is_some() {
        return None;
    }
    Some(Table { binding: binding?, rows })
}

fn ranges(table: &Table, text: &str, output: &mut Vec<Command>) -> Option<()> {
    let [count, first, "0"]: [&str; 3] = text.split(',').map(str::trim).collect::<Vec<_>>().try_into().ok()? else {
        return None;
    };
    let head = matches!(first, "$SkinHeadFirst" | "$ScalpStart");
    let limb =
        count.strip_prefix("$SkinCount").and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| (2..=7).contains(&n));
    let shared =
        head || limb && table.rows.iter().all(|row| row.numbers.get(count) == table.rows[0].numbers.get(count));
    // The limb and scalp segments common to every row are repeated at different offsets in each file.
    for row in &table.rows {
        let len = if head { count.parse().ok()? } else { *row.numbers.get(count)? };
        let start = row.numbers.get(first)?;
        if len == 0 {
            continue;
        }
        if !shared {
            output.push(Command { field: Field::Condition, value: format!("if {}", row.guard) });
        }
        output.push(Command { field: Field::Index, value: row.index.clone() });
        output.push(Command { field: Field::Draw, value: format!("{len},{start},0") });
        if shared {
            break;
        }
        output.push(Command { field: Field::Condition, value: "endif".into() });
    }
    Some(())
}

fn rewrite(section: &Section, table: &Table) -> Option<Vec<Command>> {
    let mut output = Vec::new();
    let mut bound = false;
    for cmd in &section.commands {
        match cmd.field {
            Field::Index => {
                if bound || cmd.value.split_whitespace().collect::<String>() != table.binding {
                    return None;
                }
                bound = true;
            }
            Field::Condition if bound && count_test(&cmd.value) => {
                // Zero-length ranges have already been omitted.
                output.push(Command { field: Field::Condition, value: "if 1".into() });
            }
            Field::Draw if bound => ranges(table, &cmd.value, &mut output)?,
            _ => output.push(cmd.clone()),
        }
        if output.len() > 1024 {
            return None;
        }
    }
    bound.then_some(output)
}

fn count_test(line: &str) -> bool {
    line.split_whitespace()
        .collect::<String>()
        .strip_prefix("if$SkinCount")
        .and_then(|s| s.strip_suffix(">0"))
        .is_some_and(|n| n.parse::<u8>().is_ok())
}

pub(super) fn expand(script: &mut Script) {
    for selector in ["CommandListSelectNativeSkin", "CommandListSelectNativeCoverage"] {
        let Some(table) = script.sections.iter().find(|s| s.name.eq_ignore_ascii_case(selector)).and_then(read) else {
            continue;
        };
        for section in &mut script.sections {
            if section.commands.iter().any(|c| c.field == Field::Run && c.value.eq_ignore_ascii_case(selector))
                && let Some(commands) = rewrite(section, &table)
            {
                section.commands = commands;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::conditions;
    use super::*;

    #[test]
    fn coverage_follows_the_clothes_and_shares_unchanged_segments() {
        let mut text = String::from(
            "local $style = 2\nif $on\n$style = $dress\nendif\nlocal $request = $style*4 + $bottom\nif $request != $last\n$last = $request\n",
        );
        for key in 0..12 {
            text += &format!(
                "if $request == {key}\nResourceActiveSkinIB = ref ResourceSkinVisibility{key}\n$SkinCount0 = {}\n$SkinFirst0 = 0\n$SkinCount2 = 6\n$SkinFirst2 = {}\nendif\n",
                key * 3,
                key * 3
            );
        }
        text += "endif";
        let mut section = Section {
            name: "CommandListSelectNativeSkin".into(),
            commands: text.lines().map(|line| Command { field: Field::Assignment, value: line.into() }).collect(),
        };
        let table = read(&section).unwrap();
        let selected = |on| {
            table
                .rows
                .iter()
                .filter(|row| {
                    conditions::parse(&row.guard, "").evaluate(&|_, name| match name {
                        "on" => Some(on),
                        "dress" | "bottom" => Some(1),
                        _ => None,
                    }) == Some(true)
                })
                .map(|row| row.index.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(selected(1), ["ResourceSkinVisibility5"]);
        assert_eq!(selected(0), ["ResourceSkinVisibility9"]);
        let mut out = Vec::new();
        ranges(&table, "$SkinCount0, $SkinFirst0, 0", &mut out).unwrap();
        assert_eq!(out.iter().filter(|c| c.field == Field::Draw).count(), 11);
        out.clear();
        ranges(&table, "$SkinCount2, $SkinFirst2, 0", &mut out).unwrap();
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].value, "6,0,0");
        section.commands.pop();
        assert!(read(&section).is_none());
    }
}
