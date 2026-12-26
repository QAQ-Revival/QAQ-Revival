//! Select a modular outfit from the package's declarations, including scripts split by the manager.

use super::super::scene::initial_value;
use super::*;
use crate::persist::{ini, layout};

pub(super) fn read(loader: Option<&Path>, scripts: &[Script], fitting: &mut fit::Sources, cancel: &CancelToken) -> Result<Values> {
    let mut wanted = HashSet::new();
    // Colour selectors can set a material for several draws, so they have to be known
    // before collecting the individual ranges.
    for script in scripts {
        for section in &script.sections {
            if !section.commands.iter().any(|c| c.field.is_draw() || matches!(c.field, Field::Diffuse | Field::Index | Field::Coverage)) {
                continue;
            }
            for test in section.commands.iter().filter(|c| c.field == Field::Condition) {
                for var in pattern!(r"\$[\\A-Za-z0-9_\x{80}-\x{10ffff}]+").find_iter(&test.value) {
                    wanted.insert(identifier(var.as_str(), &script.scope));
                }
            }
        }
    }
    wanted.extend(fitting.weights.keys().map(|scope| format!("{scope}\\thigh")));
    let mut values = Values::new();
    for script in scripts {
        for (id, value) in &script.declared {
            if wanted.contains(id.as_str()) {
                values.insert(id.clone(), *value);
            }
        }
    }
    let Some(loader) = loader else { return Ok(values) };
    // Only look up generated IDs. Neither a filename nor a path from the Mod is trusted outside it.
    let bridges: BTreeMap<_, _> = wanted
        .iter()
        .filter_map(|id| {
            let (namespace, _) = id.strip_prefix("$\\")?.rsplit_once('\\')?;
            let hash = namespace.strip_prefix("qaqm\\persist\\bridge_")?;
            (hash.len() == 12 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some((hash, namespace))
        })
        .collect();
    let folders = [layout::state_dir(loader), loader.join("qaqm_cache"), loader.to_owned()];
    let mut remaining = MAX_SCRIPTS;
    for (hash, namespace) in bridges.into_iter().take(512) {
        cancel.check()?;
        let file = format!("qaqm_state_{hash}.ini");
        let Some(path) = folders.iter().map(|dir| dir.join(&file)).find(|path| path.is_file()) else { continue };
        let Ok(size) = path.metadata().map(|data| data.len()) else { continue };
        if size > remaining.min(MAX_SCRIPT) || safe_file(loader, &path).is_err() {
            continue;
        }
        remaining -= size;
        let Ok(text) = fs::read_to_string(path) else { continue };
        if !ini::parse_namespace(&text).is_some_and(|name| name.eq_ignore_ascii_case(namespace)) {
            continue;
        }
        for declaration in ini::parse_declarations(&text) {
            let id = identifier(&declaration.normalized_name, namespace);
            if let Some(body) = fitting.weights.get_mut(&format!("$\\{namespace}")) {
                body.declare(&declaration.normalized_name, &declaration.default_value);
            }
            if wanted.contains(id.as_str())
                && let Some(value) = default_number(&declaration.default_value)
            {
                values.entry(id).or_insert(value);
            }
        }
    }
    Ok(values)
}

/// A gate recalculated from the actual part switches is not itself evidence of a chosen outfit.
fn selected(draw: &Draw, declared: &Values) -> Option<bool> {
    let mut explicit = false;
    let visible = draw.guard.evaluate(&|id, name| {
        if is_lod(name) {
            return Some(draw.lod);
        }
        Some(initial_value(declared, id, name))
    });
    draw.guard.comparisons(&mut |id, name, _, _| {
        if !is_lod(name) && !id.ends_with("_module_active") && declared.contains_key(id.as_ref()) {
            explicit = true;
        }
    });
    explicit.then_some(visible).flatten()
}

/// Modular packages split a character across several scripts. Physical files remain individually
/// inspectable. Never stack exports of whole wardrobes or the raw Meshes/* fallback buffers.
pub(super) fn compose(models: &mut Vec<Model>, declared: &Values, scripts: &[Script]) {
    let module = |name: &str| name.to_ascii_lowercase().starts_with("modules/");
    if !models.iter().any(|model| module(&model.name) || model.name.to_ascii_lowercase().starts_with("body/")) {
        // A single script can also put the alternatives behind a declared $Outfit.
        if let Some(i) = models.iter().position(|m| {
            m.levels.values().flatten().any(|draw| draw.outfit.is_some() && selected(draw, declared) == Some(true))
        }) {
            models[..=i].rotate_right(1);
        }
        return;
    }
    let mut shared = Vec::new();
    let mut chosen = Vec::new();
    let mut fallback = None;
    let mut known = false;
    for model in models.iter() {
        let name = model.name.to_ascii_lowercase();
        let Some(level) = model.levels.values().next() else { continue };
        let states: Vec<_> = level.iter().filter_map(|draw| selected(draw, declared)).collect();
        let common = name.starts_with("modules/zz_basebody/")
            || name.starts_with("body/")
            || name.starts_with("core/head/")
            || name.starts_with("core/merged/")
            || name.starts_with("modules/hair/")
            || name.starts_with("modules/head/")
            || name.starts_with("modules/base") && name.contains("hair");
        if common {
            shared.push(model);
        } else if name.starts_with("target/")
            || name.starts_with("original/")
            || !name.contains('/') && !matches!(name.as_str(), "morph" | "material" | "materials")
        {
            if !model.alternate && (level.iter().any(|d| d.outfit.is_none()) || states.contains(&true)) {
                shared.push(model);
            }
        } else if module(&name) || name.starts_with("nativeoutfit/") || name.starts_with("wardrobe/") {
            known |= !states.is_empty();
            if states.contains(&true) {
                chosen.push(model);
            }
            if fallback.is_none() && (is_outfit_name(&name) || name.contains("originaloutfit")) {
                fallback = Some(model);
            }
        }
    }
    if !known && !shared.iter().any(|m| m.name.to_ascii_lowercase().starts_with("target/")) {
        chosen.extend(fallback);
    }
    let mut layers = shared;
    layers.extend(chosen);
    if layers.is_empty() {
        return;
    }
    if layers.len() == 1 {
        let first = &layers[0].name;
        if let Some(i) = models.iter().position(|m| m.name == *first) {
            models[..=i].rotate_right(1);
        }
        return;
    }
    let mut levels: BTreeMap<i32, Vec<Arc<Draw>>> = BTreeMap::new();
    for lod in layers.iter().flat_map(|layer| layer.levels.keys()) {
        levels.entry(*lod).or_insert_with(|| {
            layers
                .iter()
                .flat_map(|layer| {
                    layer.levels.get(lod).or_else(|| layer.levels.values().next()).into_iter().flatten().cloned()
                })
                .collect()
        });
    }
    for draws in levels.values_mut() {
        apply_masks(draws, scripts);
    }
    models.insert(0, Model { name: t!("desktop.previewDefault"), levels, alternate: false });
}

/// A module hides a body segment by adding a clothing switch to its mask. Keep the link when
/// changing clothes in the preview, but only for switches of the selected garments.
fn apply_masks(draws: &mut [Arc<Draw>], scripts: &[Script]) {
    let mut used = HashSet::new();
    for draw in draws.iter() {
        draw.guard.comparisons(&mut |id, _, _, _| {
            used.insert(id.clone());
        });
    }
    let mut masks: HashMap<String, Vec<Arc<Condition>>> = HashMap::new();
    for script in scripts {
        for section in &script.sections {
            if !section.name.to_ascii_lowercase().starts_with("commandlistsubgroupcheckactive") {
                continue;
            }
            let mut arms = Vec::new();
            for cmd in &section.commands {
                if cmd.field == Field::Condition {
                    conditions::branch(&mut arms, &cmd.value, &script.scope);
                    continue;
                }
                if cmd.field != Field::Assignment {
                    continue;
                }
                let Some((mask, sum)) = cmd.value.split_once('=') else { continue };
                let Some((old, switch)) = sum.split_once('+') else { continue };
                let (mask, switch) = (mask.trim(), switch.trim());
                if !mask.eq_ignore_ascii_case(old.trim())
                    || !is_variable(switch)
                    || !used.contains(identifier(switch, &script.scope).as_str())
                {
                    continue;
                }
                let mut terms: Vec<_> = arms.iter().map(|arm| arm.guard.clone()).collect();
                terms.push(Arc::new(conditions::parse(switch, &script.scope)));
                let off = Condition::Not(Arc::new(Condition::All(terms)));
                masks.entry(identifier(mask, &script.scope)).or_default().push(Arc::new(off));
            }
        }
    }
    for draw in draws {
        let mut extra = Vec::new();
        // A test in an else arm or one side of an OR does not require the mask to be zero.
        let mut required = vec![draw.guard.as_ref()];
        while let Some(test) = required.pop() {
            match test {
                Condition::All(parts) => required.extend(parts.iter().map(Arc::as_ref)),
                Condition::Compare { id, operator: conditions::Operator::Equal, value: 0, .. } => {
                    if let Some(terms) = masks.get(id.as_ref()) {
                        extra.extend(terms.iter().cloned());
                    }
                }
                _ => {}
            }
        }
        if !extra.is_empty() {
            extra.push(draw.guard.clone());
            Arc::make_mut(draw).guard = Arc::new(Condition::All(extra));
        }
    }
}
