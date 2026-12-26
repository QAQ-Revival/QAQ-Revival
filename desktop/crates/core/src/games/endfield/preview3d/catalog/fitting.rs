//! Collect only the declared inputs of the static fitting pass. No shader or command list is run.

use super::*;

pub(super) fn sources(root: &Path, scripts: &[Script]) -> fit::Sources {
    let mut result = fit::Sources::default();
    for script in scripts {
        if script.namespace.ends_with("\\visibility")
            && let Some(index) = script.resources.get("resourceoriginal").filter(|r| r.is_buffer())
            && let Some(masks) = script.resources.get("resourcecoverage").filter(|r| r.is_buffer())
        {
            let mut tests = BTreeMap::new();
            for section in &script.sections {
                let mut arms = Vec::new();
                for cmd in &section.commands {
                    if cmd.field == Field::Condition {
                        conditions::branch(&mut arms, &cmd.value, &script.scope);
                    } else if cmd.field == Field::Coverage && !arms.is_empty() {
                        let Some(component) = "xyzw".find(&cmd.value[..1]) else { continue };
                        let Some(slot) = cmd.value[1..].parse::<usize>().ok().filter(|v| (140..156).contains(v)) else {
                            continue;
                        };
                        let guard = Condition::All(arms.iter().map(|a| a.guard.clone()).collect());
                        tests.insert(4 * (slot - 140) + component, Arc::new(guard));
                    }
                }
            }
            if !tests.is_empty() {
                result.coverage.insert(index.path().to_owned(), (masks.path().to_owned(), tests));
            }
        }
        let mut bias = [0.; 5];
        for cmd in script.sections.iter().flat_map(|s| &s.commands) {
            if matches!(cmd.field, Field::Shape | Field::ShapeSparse | Field::Fit)
                && let Some(found) = pattern!(r"(?i)(\$\\[^\s,()]+)\\thigh\b").captures(&cmd.value)
            {
                result.weights.entry(found[1].to_lowercase()).or_default();
            }
            if cmd.field != Field::Fit {
                continue;
            }
            let Some((name, rhs)) = cmd.value.split_once('=') else { continue };
            let (name, rhs) = (name.trim().to_lowercase(), rhs.trim());
            if name == "cs" && is_relative(rhs) {
                let path = paths::resolve(script.file.parent().unwrap_or(root).join(rhs));
                if paths::is_inside(&path, root) {
                    if rhs.to_ascii_lowercase().ends_with("legcontour.hlsl") {
                        result.contour = Some(path);
                    } else {
                        result.unfold = Some(path);
                    }
                }
            } else if let Some(variable) = name.strip_prefix("global ").and_then(|s| s.split_whitespace().last()) {
                result
                    .weights
                    .entry(format!("$\\{}", script.scope.to_lowercase()))
                    .or_default()
                    .declare(local_name(variable), rhs);
            } else if let Some(column) = ["x78", "y78", "z78", "w78", "x79"].iter().position(|&s| s == name)
                && let Some((var, offset)) = rhs.split_once(" - ")
                && local_name(var.trim()).eq_ignore_ascii_case(fit::KEYS[column])
                && let Some(value) = offset.trim().parse::<f32>().ok().filter(|v| v.abs() <= 4.)
            {
                bias[column] = value;
            }
        }
        let table = &script.resources;
        for name in &table.order {
            let Some(resource) = table.get(name).filter(|r| r.is_buffer()) else { continue };
            let path = resource.path();
            result.files.insert(key(path), path.to_owned());
            if let Some((prefix, suffix)) = name.rsplit_once("base")
                && let Some(deltas) = table.get(&format!("{prefix}deltas{suffix}")).filter(|v| v.is_buffer())
            {
                result.morphs.insert(path.to_owned(), (deltas.path().to_owned(), bias));
            }
        }
    }
    if result.contour.is_none() || !result.files.keys().any(|key| key.ends_with("clearancenormalcontrols.buf")) {
        return fit::Sources::default();
    }
    result
}
