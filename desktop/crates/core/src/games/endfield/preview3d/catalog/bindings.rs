//! Static bindings shared by several draw lists. No script code or shaders are executed.

use super::*;

pub(super) struct Bindings<'a> {
    namespaces: HashMap<&'a str, &'a Script>,
    sections: HashMap<(&'a str, String), &'a Section>,
    registered: HashMap<(String, String), (&'a Script, &'a Section)>,
    // A recolour output can point at an unmodified texture when all adjustments are zero.
    aliases: HashMap<(&'a str, String), (&'a Script, String)>,
    active: HashSet<String>,
    components: HashMap<(&'a str, u32), Arc<Resource>>,
}

impl<'a> Bindings<'a> {
    pub fn new(scripts: &'a [Script]) -> Self {
        let namespaces =
            scripts.iter().filter(|s| !s.namespace.is_empty()).map(|s| (s.namespace.as_str(), s)).collect();
        let mut result = Self {
            namespaces,
            sections: HashMap::new(),
            registered: HashMap::new(),
            aliases: HashMap::new(),
            active: HashSet::new(),
            components: HashMap::new(),
        };
        for script in scripts {
            let scope = script.scope.as_str();
            for section in &script.sections {
                result.sections.insert((scope, section.name.to_lowercase()), section);
                let mut depth = 0usize;
                for cmd in &section.commands {
                    if cmd.field == Field::Condition {
                        match cmd.value.split_whitespace().next().unwrap_or_default().to_ascii_lowercase().as_str() {
                            "if" => depth += 1,
                            "endif" => depth = depth.saturating_sub(1),
                            _ => {}
                        }
                    }
                    if cmd.field != Field::Assignment {
                        continue;
                    }
                    let Some((left, right)) = cmd.value.split_once('=') else { continue };
                    let name = left.trim().to_lowercase();
                    if name.starts_with('$') {
                        let registration = depth == 0
                            && section.name.eq_ignore_ascii_case("Present")
                            && name.ends_with("loaded")
                            && right.trim() == "1";
                        let lod = scope.ends_with("\\lod")
                            && (name == "$connected" && right.trim() == "1"
                                || name == "$body_draw" && right.contains("$Pool"));
                        if registration || lod {
                            result.active.insert(identifier(&name, scope));
                        }
                        continue;
                    }
                    if name == "resourcecurrentdiffuse"
                        || name == "resourcecurrentnormal"
                        || script.resources.get(&name).is_none()
                    {
                        continue;
                    }
                    let Some((table, source)) = result.reference(script, right.trim()) else { continue };
                    if source.starts_with("resource") {
                        result.aliases.entry((scope, name)).or_insert((table, source));
                    }
                }
            }
            for name in &script.resources.order {
                let Some(map) = script.resources.get(name).filter(|map| map.is_texture()) else { continue };
                let file = label(map.path());
                if let Some(caps) = pattern!(r"(?i)^components-([0-9-]+)\s+t=\w+\s+BC[0-9]+-srgb").captures(&file) {
                    for component in caps[1].split('-').filter_map(|s| s.parse().ok()) {
                        result.components.entry((scope, component)).or_insert_with(|| map.clone());
                    }
                }
            }
        }
        // Some packages register a range list from a module in an empty slot of the host.
        for script in scripts {
            for section in &script.sections {
                if !section.name.eq_ignore_ascii_case("CommandListRegister") {
                    continue;
                }
                for cmd in &section.commands {
                    if cmd.field == Field::Assignment
                        && let Some(caps) =
                            pattern!(r"(?i)^commandlist\\(.+)\\([a-z0-9_]+)\s*=\s*ref\s+(commandlist[a-z0-9_]+)$")
                                .captures(&cmd.value)
                        && let Some(target) = result.sections.get(&(script.scope.as_str(), caps[3].to_lowercase()))
                    {
                        result.registered.insert(
                            (caps[1].to_lowercase(), format!("commandlist{}", caps[2].to_lowercase())),
                            (script, *target),
                        );
                    }
                }
            }
        }
        result
    }

    /// These flags indicate the module is present or the loader is drawing the model.
    /// Do not turn their uninitialized value into a wardrobe switch.
    pub fn pass_condition<'b>(&self, script: &Script, line: &'b str) -> &'b str {
        if let Some((keyword, test)) = line.split_once(char::is_whitespace)
            && keyword.eq_ignore_ascii_case("if")
            && is_variable(test.trim())
            && self.active.contains(&identifier(test.trim(), &script.scope))
        {
            return "if 1";
        }
        line
    }

    pub fn reference(&self, script: &'a Script, value: &str) -> Option<(&'a Script, String)> {
        let name = pattern!(r"(?i)^(?:ref|copy)\s+").replace(value, "").to_lowercase();
        match pattern!(r"^resource\\(.+)\\([^\\]+)$").captures(&name) {
            Some(external) => Some((*self.namespaces.get(&external[1])?, format!("resource{}", &external[2]))),
            None => Some((script, name)),
        }
    }

    pub fn resolve(&self, mut owner: &'a Script, name: &str) -> Option<Arc<Resource>> {
        let mut key = name.to_owned();
        for _ in 0..5 {
            let table = &owner.resources;
            if let Some(resource) = find_file(table, &key) {
                return Some(resource);
            }
            if matches!(key.as_str(), "resourcevirtualfacediffuse" | "resourcevirtualfacedefaultdiffuse")
                && let Some(face) = find_file(table, "resourcefacetexturediffuse")
            {
                return Some(face);
            }
            let (next, alias) = self.aliases.get(&(owner.scope.as_str(), key))?;
            (owner, key) = (next, alias.clone());
        }
        None
    }

    fn target(&self, script: &'a Script, value: &str) -> Option<(&'a Script, &'a Section)> {
        let lower = value.to_lowercase();
        let local = lower.strip_prefix("commandlist")?;
        let (owner, section) = match local.strip_prefix('\\').and_then(|name| name.rsplit_once('\\')) {
            Some((namespace, name)) => (*self.namespaces.get(namespace)?, format!("commandlist{name}")),
            None => (script, lower),
        };
        if !self.registered.is_empty()
            && let Some(target) = self.registered.get(&(owner.scope.clone(), section.clone()))
        {
            return Some(*target);
        }
        Some((owner, *self.sections.get(&(owner.scope.as_str(), section))?))
    }

    /// Only inline one level: a binding helper without draws, or a range list inheriting the caller's
    /// buffers. A complete draw list is already catalogued in its own script.
    pub fn commands(&self, script: &'a Script, section: &Section) -> Result<Vec<Command>> {
        let mut result = Vec::new();
        for cmd in &section.commands {
            if cmd.field != Field::Run {
                if cmd.field != Field::Assignment {
                    result.push(cmd.clone());
                }
                continue;
            }
            let Some((owner, target)) = self.target(script, &cmd.value) else { continue };
            let has = |field| target.commands.iter().any(|c| c.field == field);
            let draws = target.commands.iter().any(|c| c.field.is_draw());
            let binds = has(Field::Index) && has(Field::Position);
            let registered = self.registered.contains_key(&(script.scope.clone(), cmd.value.to_lowercase()));
            if draws && binds && !registered || !draws && !binds && !has(Field::Diffuse) {
                continue;
            }
            for command in &target.commands {
                // A material helper forwards CurrentDiffuse/CurrentNormal set by the caller.
                // These are transient slots, not aliases of the first outfit in the file.
                if matches!(command.field, Field::Diffuse | Field::Normal)
                    && pattern!(r"(?i)^(?:ref\s+)?resourcecurrent(diffuse|normal)$").is_match(&command.value)
                {
                    continue;
                }
                if command.field == Field::Run && command.value.to_ascii_lowercase().ends_with("\\materials\\surface") {
                    result.push(command.clone());
                }
                if matches!(command.field, Field::Run | Field::Assignment) {
                    continue;
                }
                if result.len() >= MAX_DRAWS * 8 {
                    return Err(limit());
                }
                let mut command = command.clone();
                if script.scope != owner.scope {
                    let namespace = &owner.namespace;
                    if command.field == Field::Condition {
                        command.value = pattern!(r"\$([a-zA-Z0-9_]+)")
                            .replace_all(&command.value, |caps: &regex::Captures| {
                                format!(r"$\{namespace}\{}", &caps[1])
                            })
                            .into_owned();
                    } else if let Some(caps) =
                        pattern!(r"(?i)^(?:ref\s+|copy\s+)?resource([^\\\s]+)$").captures(&command.value)
                    {
                        command.value = format!(r"Resource\{namespace}\{}", &caps[1]);
                    }
                }
                result.push(command);
            }
        }
        Ok(result)
    }

    /// Texture overrides without a material binding can still identify an exported component's colour map.
    pub fn component(&self, script: &'a Script, section: &Section) -> Option<Arc<Resource>> {
        let component = pattern!(r"(?i)draw_?component([0-9]+)$").captures(&section.name)?[1].parse().ok()?;
        let inputs = section
            .commands
            .iter()
            .find(|cmd| cmd.field == Field::Run && cmd.value.to_ascii_lowercase().ends_with("textureinputs"))?;
        let (owner, _) = self.target(script, &inputs.value)?;
        self.components.get(&(owner.scope.as_str(), component)).cloned()
    }
}
