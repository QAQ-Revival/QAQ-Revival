//! How the scripts of Mods reach texture files, and which of those textures only ever reach a
//! normal texture slot.
//!
//! 3DMigoto-style files declare `[ResourceX] filename = …` and bind the resource by name; EFF
//! packages list replacements as `[Texture…] dds = …`. A texture may be rewritten only when every
//! use of every resource that loads it is a plain sampled slot. Anything else, or anything not
//! recognised, rules it out.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{Arc, LazyLock},
};

use regex::Regex;

use super::scan::Reason;
use crate::prelude::*;

macro_rules! pattern {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($text).unwrap());
    };
}

pattern!(IMAGE, r"(?i)\.(?:dds|png|jpe?g)$");
// Shared material slots of the common shader frameworks, sampled like the game's own textures.
pattern!(
    SAMPLED_SLOT,
    r"^resource\\(?:rabbitfx|gimi|zzmi|srmi|wwmi|efmi|himi)\\(?:diffuse|lightmap|normalmap|materialmap|glowmap|fxmap|specialmap)$"
);
// EFMR's material roles that the game's own shaders sample. Cutout, rain and other masks are not among them.
pattern!(MATERIAL_SLOT, r"^material\.(?:diffuse|normal|lightmap|materialmap|glow|fx|special)$");
// Names that usually mean data read per pixel rather than a picture.
pattern!(
    DATA_NAME,
    concat!(
        r"(?i)palette|lut|ramp|mask|cutout|discard|shape_?key|morph|blend_?shape|weight|position|preset|lookup|noise|font|flow|",
        r"vector|curve|offset|(?:^|[_\-. ])(?:id|uv|data|index)(?:[_\-. ]|$)"
    )
);
pattern!(
    OPERATOR,
    r"(?i)^(ref|reference|unless_null|copy|copy_desc|stereo2mono|resolve_msaa|set_viewport|no_view_cache|raw|vb|ib)(?-u:\b)\s*"
);
pattern!(SLOT, r"^(?:pre\s+|post\s+)?(ps|vs|cs|gs|hs|ds)-(t|u|cb)[0-9]+$");
pattern!(PHASE, r"^(?:pre|post)\s+");
pattern!(RUN, r"^(?:(?:pre|post)\s+)?run$");
pattern!(RESOURCE_NAME, r"(?i)(?-u:\b)Resource[\p{L}\p{N}_\\.\-]*");
pattern!(RESOURCE_KEY, r"^resource[A-Za-z0-9_\\.]*$");
pattern!(OFF, r"(?i)^(?:0+(?:\.0+)?|false)$");
pattern!(ON, r"(?i)^(?:1(?:\.0+)?|true)$");
// Conditions EFMR never meets.
pattern!(OFF_IN_EFMR, r"(?i)^(?:dx12|sli|stereo_active|stereo_available)$");

/// A `[Resource…]` that loads a picture.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Resource {
    name: String,
    file_name: String,
    /// The section says more than the file and its plain kind: format, size or layout.
    pinned: bool,
}

/// One line that names a resource.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Use {
    section: String,
    /// The section runs a custom shader, which may read a texture in any way.
    custom: bool,
    key: String,
    operator: String,
    name: String,
    /// The line's value is nothing but the name.
    whole: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Call {
    caller: String,
    target: String,
    custom: bool,
}

/// What a script says about textures. Names are in lower case.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Script {
    pub file: PathBuf,
    namespace: String,
    /// Where names without a namespace of their own belong: the script's namespace, or the file alone.
    scope: String,
    resources: Vec<Resource>,
    /// Files of an EFF package.
    replacements: Vec<String>,
    uses: Vec<Use>,
    calls: Vec<Call>,
    /// Its condition never holds.
    pub disabled: bool,
    /// Its condition is not known.
    uncertain: bool,
}

/// A script and the Mod it is in.
#[derive(Clone, Debug)]
pub struct LoadedScript {
    pub script: Arc<Script>,
    /// Its Mod is within the scope of the scan.
    pub active: bool,
    /// Its Mod loads at the next launch.
    pub enabled: bool,
    /// Not everything of its Mod could be read.
    pub uncertain: bool,
}

struct Section<'a> {
    name: String,
    lines: Vec<(String, &'a str)>,
}

impl<'a> Section<'a> {
    fn value(&self, key: &str) -> Option<&'a str> {
        self.lines.iter().find(|line| line.0 == key).map(|line| line.1)
    }
    fn keys(&self) -> HashSet<&str> {
        self.lines.iter().map(|line| line.0.as_str()).collect()
    }
}

/// The line without its comment. A `;` in quotes is part of the value.
fn without_comment(line: &str) -> &str {
    let mut rest = 0;
    while let Some(offset) = line[rest..].find(['"', ';']) {
        let at = rest + offset;
        if line.as_bytes()[at] == b';' {
            return line[..at].trim();
        }
        rest = at + 1 + line[at + 1..].find('"').map_or(0, |length| length + 1);
    }
    line.trim()
}

fn unquoted(value: &str) -> &str {
    value.strip_prefix('"').and_then(|value| value.strip_suffix('"')).unwrap_or(value)
}

/// Reads one script. `native` is set for EFMR.
pub fn parse(text: &str, file: &Path, native: bool) -> Script {
    let mut script = Script { file: file.to_path_buf(), ..Default::default() };
    let mut sections: Vec<Section> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(without_comment) {
        if let Some(name) = line.strip_prefix('[').and_then(|line| line.split_once(']')).map(|part| part.0).filter(|name| !name.is_empty()) {
            sections.push(Section { name: name.trim().to_lowercase(), lines: Vec::new() });
            continue;
        }
        let Some((key, value)) = line.split_once('=').map(|(key, value)| (key.trim().to_lowercase(), value.trim())) else { continue };
        if key.is_empty() {
            continue;
        }
        if let Some(section) = sections.last_mut() {
            section.lines.push((key, value));
        } else if key == "namespace" {
            script.namespace = value.to_lowercase();
        } else if key == "condition" {
            if OFF.is_match(value) || native && OFF_IN_EFMR.is_match(value) {
                script.disabled = true;
                return script;
            }
            script.uncertain |= !ON.is_match(value);
        }
    }
    script.scope = if script.namespace.is_empty() { format!("file:{}", paths::comparable(file)) } else { format!("ns:{}", script.namespace) };
    for section in &sections {
        script.add_section(section);
    }
    script
}

impl Script {
    fn add_section(&mut self, section: &Section) {
        if section.name.starts_with("resource") && section.value("filename").is_some() {
            let keys = section.keys();
            let plain = matches!(section.value("type").unwrap_or_default().to_lowercase().as_str(), "" | "texture2d")
                && keys.iter().all(|key| ["filename", "type"].contains(key));
            let pinned = !plain || section.lines.len() != keys.len();
            for (_, value) in section.lines.iter().filter(|line| line.0 == "filename") {
                let file_name = unquoted(value);
                if IMAGE.is_match(file_name) {
                    self.resources.push(Resource { name: section.name.clone(), file_name: file_name.into(), pinned });
                }
            }
            return;
        }
        if section.name.starts_with("texture")
            && let Some(file_name) = section.value("dds").map(unquoted).filter(|name| IMAGE.is_match(name))
        {
            self.replacements.push(file_name.into());
        }
        let runs: Vec<String> = section.lines.iter().filter(|line| RUN.is_match(&line.0)).map(|line| line.1.to_lowercase()).collect();
        // Draws in an override use the game's own shaders; only a custom one may read a texture another way.
        let custom = section.name.starts_with("customshader") || runs.iter().any(|run| run.starts_with("customshader"));
        for target in runs.into_iter().filter(|run| run.starts_with("commandlist") || run.starts_with("customshader")) {
            self.calls.push(Call { caller: section.name.clone(), target, custom });
        }
        for (key, value) in &section.lines {
            let operator = OPERATOR.captures(value);
            let operand = operator.as_ref().map_or(*value, |found| &value[found[0].len()..]).trim();
            for name in RESOURCE_NAME.find_iter(operand) {
                self.uses.push(Use {
                    section: section.name.clone(),
                    custom,
                    key: key.clone(),
                    operator: operator.as_ref().map(|found| found[1].to_lowercase()).unwrap_or_default(),
                    name: name.as_str().to_lowercase(),
                    whole: name.len() == operand.len(),
                });
            }
        }
    }

    /// The global identity of a name this script writes.
    fn resolve(&self, name: &str, prefix: &str) -> Name {
        let parts: Vec<&str> = name.split('\\').collect();
        if parts.len() > 2 && parts[0] == prefix {
            let bare = format!("{prefix}{}", parts[parts.len() - 1]);
            let scope = format!("ns:{}", parts[1..parts.len() - 1].join("\\"));
            return Name { key: format!("{scope}|{bare}"), scope, bare, qualified: true };
        }
        Name { key: format!("{}|{name}", self.scope), scope: self.scope.clone(), bare: name.to_owned(), qualified: false }
    }

    fn command(&self, name: &str) -> String {
        self.resolve(name, "commandlist").key
    }
}

struct Name {
    key: String,
    scope: String,
    bare: String,
    /// Written with its namespace.
    qualified: bool,
}

#[derive(Debug, PartialEq, Eq)]
enum Binding {
    /// A normal texture slot.
    Sampled,
    /// Another resource name, judged by that name's own uses.
    Alias(String),
    /// Anything else: the resource must not change.
    Other,
}

/// What one line does with the resource it names.
fn classify(item: &Use, custom: bool) -> Binding {
    let key = PHASE.replace(&item.key, "");
    if custom || !item.whole || !["", "ref", "reference", "unless_null"].contains(&item.operator.as_str()) {
        return Binding::Other;
    }
    // A command list runs inside the override that called it, with that override's shaders.
    let in_override = item.section.starts_with("textureoverride") || item.section.starts_with("commandlist");
    let sampled = |sampled: bool| if sampled { Binding::Sampled } else { Binding::Other };
    if key == "this" {
        return sampled(in_override);
    }
    if let Some(slot) = SLOT.captures(&key) {
        return sampled(&slot[1] == "ps" && &slot[2] == "t" && in_override);
    }
    if SAMPLED_SLOT.is_match(&key) || MATERIAL_SLOT.is_match(&key) {
        return Binding::Sampled;
    }
    if RESOURCE_KEY.is_match(&key) { Binding::Alias(key.into_owned()) } else { Binding::Other }
}

/// The command lists a custom shader calls or that bind a slot for one. Neither side proves
/// ordinary sampling.
fn custom_commands(scripts: &[LoadedScript]) -> HashSet<String> {
    let mut callers: HashMap<String, Vec<String>> = HashMap::new();
    let mut callees: HashMap<String, Vec<String>> = HashMap::new();
    let mut seeds = HashSet::new();
    for LoadedScript { script, .. } in scripts {
        for call in &script.calls {
            let from = script.command(&call.caller);
            if call.custom {
                seeds.insert(from.clone());
            }
            if !call.target.starts_with("customshader") {
                let to = script.command(&call.target);
                callees.entry(from.clone()).or_default().push(to.clone());
                callers.entry(to).or_default().push(from);
            }
        }
    }
    // Up and down apart: a custom caller says nothing about other callers of the same helper.
    let related = |edges: &HashMap<String, Vec<String>>| {
        let mut seen = seeds.clone();
        let mut queue: Vec<String> = seeds.iter().cloned().collect();
        while let Some(command) = queue.pop() {
            for next in edges.get(&command).into_iter().flatten() {
                if seen.insert(next.clone()) {
                    queue.push(next.clone());
                }
            }
        }
        seen
    };
    let mut all = related(&callers);
    all.extend(related(&callees));
    all
}

struct UseIn<'a> {
    item: &'a Use,
    from: &'a LoadedScript,
    custom: bool,
    /// Names a namespace no script declares.
    unresolved: bool,
}

#[derive(Default)]
struct Graph<'a> {
    uses: HashMap<String, Vec<UseIn<'a>>>,
    unresolved: HashMap<String, Vec<UseIn<'a>>>,
    definitions: HashMap<String, usize>,
}

impl<'a> Graph<'a> {
    fn new(scripts: &'a [LoadedScript]) -> Self {
        let custom = custom_commands(scripts);
        let declared: HashSet<String> =
            scripts.iter().filter(|item| !item.script.namespace.is_empty()).map(|item| format!("ns:{}", item.script.namespace)).collect();
        let mut graph = Self::default();
        for from in scripts {
            for resource in &from.script.resources {
                *graph.definitions.entry(from.script.resolve(&resource.name, "resource").key).or_default() += 1;
            }
            for item in &from.script.uses {
                let target = from.script.resolve(&item.name, "resource");
                let custom = item.custom || custom.contains(&from.script.command(&item.section));
                if target.qualified && !declared.contains(&target.scope) {
                    graph.unresolved.entry(target.bare).or_default().push(UseIn { item, from, custom, unresolved: true });
                }
                graph.uses.entry(target.key).or_default().push(UseIn { item, from, custom, unresolved: false });
            }
        }
        graph
    }

    /// Follows every use of a resource through aliases. Unknown lines count against it.
    fn judge(&self, from: &LoadedScript, resource: &Resource) -> Option<Reason> {
        let start = from.script.resolve(&resource.name, "resource");
        let mut seen = HashSet::from([start.key.clone()]);
        let mut queue = VecDeque::from([start]);
        let mut first = true;
        let (mut sampled, mut other, mut uncertain) = (false, false, from.uncertain || from.script.uncertain);
        while let Some(current) = queue.pop_front() {
            let uses: Vec<&UseIn> =
                self.uses.get(&current.key).into_iter().flatten().chain(self.unresolved.get(&current.bare).into_iter().flatten()).collect();
            uncertain |= self.definitions.get(&current.key).is_some_and(|count| *count > 1) || uses.is_empty() && !first;
            first = false;
            for used in uses {
                let mut binding = classify(used.item, used.custom);
                // A framework slot normally ends the chain. When the framework's own consumer is
                // in the same loader it is followed too.
                let slot = PHASE.replace(&used.item.key, "");
                if binding == Binding::Sampled
                    && SAMPLED_SLOT.is_match(&slot)
                    && self.uses.contains_key(&used.from.script.resolve(&slot, "resource").key)
                {
                    binding = Binding::Alias(slot.into_owned());
                }
                uncertain |= used.unresolved || used.from.uncertain || used.from.script.uncertain;
                let inactive = !used.from.active || from.enabled && !used.from.enabled;
                match binding {
                    Binding::Sampled => sampled |= !inactive,
                    Binding::Other => other = true,
                    Binding::Alias(target) => {
                        let next = used.from.script.resolve(&target, "resource");
                        uncertain |= inactive || seen.contains(&next.key);
                        if seen.insert(next.key.clone()) {
                            queue.push_back(next);
                        }
                    }
                }
            }
        }
        if resource.pinned {
            Some(Reason::Pinned)
        } else if other {
            Some(Reason::DataUse)
        } else if uncertain {
            Some(Reason::Uncertain)
        } else if !sampled {
            Some(Reason::Unused)
        } else {
            None
        }
    }
}

/// What the scripts of a loader say about one file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    /// Something within the scope loads it.
    pub active: bool,
    /// Why it must stay as it is.
    pub reason: Option<Reason>,
}

/// Judges every texture file the scripts of one loader name, by [`paths::comparable`].
pub fn judge(scripts: &[LoadedScript]) -> HashMap<String, Verdict> {
    let graph = Graph::new(scripts);
    let mut verdicts: HashMap<String, Verdict> = HashMap::new();
    for from in scripts {
        let folder = from.script.file.parent().unwrap_or(Path::new(""));
        let mut record = |file_name: &str, reason: Option<Reason>| {
            let verdict = verdicts.entry(paths::comparable(folder.join(file_name))).or_default();
            verdict.active |= from.active;
            verdict.reason = verdict.reason.or(reason);
        };
        for resource in &from.script.resources {
            record(&resource.file_name, graph.judge(from, resource));
        }
        for file_name in &from.script.replacements {
            record(file_name, Some(Reason::ReplacementPackage));
        }
    }
    for (file, verdict) in &mut verdicts {
        let stem = Path::new(file).file_stem().unwrap_or_default().to_string_lossy();
        if verdict.reason.is_none() && DATA_NAME.is_match(&stem) {
            verdict.reason = Some(Reason::DataName);
        }
    }
    verdicts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn judged(files: &[(&str, &str)]) -> impl Fn(&str) -> Option<Reason> {
        let scripts: Vec<_> = files
            .iter()
            .map(|(file, text)| LoadedScript {
                script: Arc::new(parse(text, &Path::new(r"C:\Mods").join(file), false)),
                active: true,
                enabled: true,
                uncertain: false,
            })
            .collect();
        let verdicts = judge(&scripts);
        move |file| verdicts[&paths::comparable(Path::new(r"C:\Mods").join(file))].reason
    }

    #[test]
    fn a_texture_is_convertible_only_when_every_use_is_a_normal_slot() {
        let reason = judged(&[(
            "mod.ini",
            r"
[TextureOverrideBody]
hash = 1234 ; a comment = ResourceSkin
this = ResourceBody
ps-t1 = ResourceNormal
[TextureOverrideHair]
Resource\RabbitFX\Diffuse = ref ResourceHair
run = CommandList\RabbitFX\Run
[CommandListComposite]
cs-t0 = ResourceSkin
run = CustomShaderBlend
[CustomShaderTint]
ps-t0 = ResourceTint
[CommandListPreset]
ResourcePreset = ref ResourceOutfit
[CommandListUse]
cs-t3 = ResourcePreset
[CommandListLayout]
ResourceOut = copy_desc ResourceLayout
[TextureOverrideFixed]
this = ResourceFixed
[TextureOverrideMask]
this = ResourceMask
[ResourceBody]
filename = Body.dds
[ResourceNormal]
filename = Textures/Body_N.dds
[ResourceHair]
filename = Hair.dds
[ResourceSkin]
filename = Skin.dds
[ResourceTint]
filename = Tint.dds
[ResourceOutfit]
filename = Outfit.dds
[ResourceLayout]
filename = Layout.dds
[ResourceFixed]
filename = Fixed.dds
format = R8G8B8A8_UNORM
[ResourceIdle]
filename = Idle.dds
[ResourceMask]
filename = BodyMask.dds",
        )]);
        for name in ["Body.dds", r"Textures\body_n.dds", "Hair.dds"] {
            assert_eq!(reason(name), None, "{name}");
        }
        for name in ["Skin.dds", "Tint.dds", "Outfit.dds", "Layout.dds"] {
            assert_eq!(reason(name), Some(Reason::DataUse), "{name}");
        }
        assert_eq!(reason("Fixed.dds"), Some(Reason::Pinned));
        assert_eq!(reason("Idle.dds"), Some(Reason::Unused));
        assert_eq!(reason("BodyMask.dds"), Some(Reason::DataName));
    }

    #[test]
    fn a_namespace_is_shared_by_every_file() {
        let reason = judged(&[
            (r"Shared\lib.ini", "namespace = Local\\Shared\n[ResourcePattern]\nfilename = Pattern.dds\n[ResourceSafe]\nfilename = Safe.dds"),
            (
                r"Outfit\mod.ini",
                "[TextureOverrideA]\nthis = Resource\\Local\\Shared\\Pattern\nps-t0 = Resource\\Local\\Shared\\Safe\n[CommandListB]\ncs-t2 = Resource\\Local\\Shared\\Pattern",
            ),
            (r"Eff\mod.ini", "[Mod]\nformat=3\n[TextureT_1]\ndds=textures/T_1.dds"),
            (r"Loose\mod.ini", "[ResourceDecal]\nfilename = Decal.dds\n[CommandListX]\nvs-t0 = Resource\\Unknown\\Space\\Decal"),
        ]);
        assert_eq!(reason(r"Shared\Pattern.dds"), Some(Reason::DataUse));
        assert_eq!(reason(r"Shared\Safe.dds"), None);
        assert_eq!(reason(r"Eff\textures\T_1.dds"), Some(Reason::ReplacementPackage));
        assert_eq!(reason(r"Loose\Decal.dds"), Some(Reason::DataUse), "an unknown namespace counts against that name");
    }

    #[test]
    fn custom_shaders_behind_command_lists_and_framework_consumers_count() {
        let reason = judged(&[
            (
                "provider.ini",
                "namespace=Materials\n[ResourceA]\nfilename=a.dds\n[ResourceB]\nfilename=b.dds\n[CommandListBind]\nps-t0=ResourceA\n[TextureOverrideBody]\nResource\\RabbitFX\\Diffuse=ref ResourceB",
            ),
            ("consumer.ini", "[CustomShaderX]\nrun=CommandListLocal\n[CommandListLocal]\nrun=CommandList\\Materials\\Bind"),
            ("framework.ini", "namespace=RabbitFX\n[CommandListBlend]\ncs-t0=ResourceDiffuse"),
        ]);
        assert_eq!([reason("a.dds"), reason("b.dds")], [Some(Reason::DataUse); 2]);
    }

    #[test]
    fn quotes_and_comments_split_a_line_right() {
        assert_eq!(without_comment(r#" filename = "a;b.dds" ; note"#), r#"filename = "a;b.dds""#);
        assert_eq!(without_comment("; all"), "");
        assert_eq!(without_comment(r#"x = "open ; y"#), r#"x = "open"#);
    }
}
