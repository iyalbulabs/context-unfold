//! Current configuration discovery, scoped to explicitly selected directories.
use crate::{
    Diagnostic, Evidence, Item, Kind, MAX_FILE_BYTES, Relationship, State, hash, measure_text,
    source,
};
use std::{
    fs,
    io::{self, BufRead, BufReader, Read},
    path::{Path, PathBuf},
};

fn read_regular(path: &Path) -> io::Result<Option<String>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(value) => value,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a bounded regular file",
        ));
    }
    let mut text = String::new();
    fs::File::open(path)?
        .take(MAX_FILE_BYTES + 1)
        .read_to_string(&mut text)?;
    if text.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "file exceeds limit",
        ));
    }
    Ok(Some(text))
}

fn report(evidence: &mut Evidence, path: &Path, message: &'static str) {
    evidence.diagnostics.push(Diagnostic {
        source: source(path, None),
        message,
    });
}

fn configured_item(
    evidence: &mut Evidence,
    path: &Path,
    scope: &Path,
    label: String,
    kind: Kind,
    text: Option<&str>,
    encoding: Option<&str>,
) {
    let id = format!("baseline:{}", evidence.items.len());
    evidence.items.push(Item {
        id,
        label,
        kind,
        state: State::Configured,
        source: source(path, None),
        scope: scope.to_string_lossy().into_owned(),
        timestamp: None,
        content_hash: text.map(hash),
        measurement: text.map(|text| measure_text(text, encoding)),
        model: evidence.model.clone(),
        record_hash: None,
    });
}

/// Only known encoding mappings are accepted. Unknown models stay unknown.
pub fn encoding_for_model(model: &str) -> Option<&'static str> {
    use tiktoken_rs::tokenizer::{Tokenizer, get_tokenizer};
    // The upstream tiktoken model mapping includes this family.
    if model.starts_with("gpt-5") {
        return Some("o200k_base");
    }
    match get_tokenizer(model) {
        Some(Tokenizer::Cl100kBase) => Some("cl100k_base"),
        Some(Tokenizer::O200kBase) => Some("o200k_base"),
        _ => None,
    }
}

#[derive(serde::Deserialize)]
struct Config {
    model: Option<String>,
    project_doc_fallback_filenames: Option<Vec<String>>,
    #[serde(default)]
    mcp_servers: std::collections::BTreeMap<String, ServerConfig>,
    memories: Option<MemoryConfig>,
}

#[derive(serde::Deserialize)]
struct ServerConfig {
    enabled: Option<bool>,
}

#[derive(serde::Deserialize)]
struct MemoryConfig {
    use_memories: Option<bool>,
}

fn config(path: &Path, evidence: &mut Evidence) -> Option<Config> {
    match read_regular(path) {
        Ok(Some(text)) => match toml::from_str(&text) {
            Ok(value) => Some(value),
            Err(_) => {
                report(evidence, path, "invalid configuration TOML");
                None
            }
        },
        Ok(None) => None,
        Err(_) => {
            report(evidence, path, "configuration unavailable");
            None
        }
    }
}

fn instructions(dir: &Path, names: &[String], evidence: &mut Evidence, encoding: Option<&str>) {
    for name in names {
        let path = dir.join(name);
        match read_regular(&path) {
            Ok(Some(text)) if !text.trim().is_empty() => {
                configured_item(
                    evidence,
                    &path,
                    dir,
                    name.clone(),
                    Kind::Instruction,
                    Some(&text),
                    encoding,
                );
                references(evidence, &path, dir, &text);
                break;
            }
            Ok(_) => {}
            Err(_) => {
                report(
                    evidence,
                    &path,
                    "instruction is not a regular readable file or exceeds the size limit",
                );
                break;
            }
        }
    }
}

/// Exact relative Markdown links are direct reference evidence. Do not open
/// referred files, follow symlinks, or infer that the agent read them.
fn references(evidence: &mut Evidence, instruction: &Path, scope: &Path, text: &str) {
    let Some(parent_id) = evidence.items.last().map(|item| item.id.clone()) else {
        return;
    };
    for (index, line) in text.lines().enumerate() {
        for (offset, _) in line.match_indices("](") {
            let Some((target, _)) = line[offset + 2..].split_once(')') else {
                continue;
            };
            let target = target.split('#').next().unwrap_or_default();
            if target.is_empty() || target.chars().any(char::is_whitespace) || target.contains(':')
            {
                continue;
            }
            let relative = Path::new(target);
            if relative.components().any(|part| {
                !matches!(
                    part,
                    std::path::Component::Normal(_) | std::path::Component::CurDir
                )
            }) {
                continue;
            }
            let path = scope.join(relative);
            let mut current = scope.to_path_buf();
            let mut accessible = true;
            for component in relative.components() {
                current.push(component);
                if !fs::symlink_metadata(&current).is_ok_and(|meta| !meta.file_type().is_symlink())
                {
                    accessible = false;
                    break;
                }
            }
            if !accessible || !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
                continue;
            }
            let target_id =
                if let Some(existing) = evidence.items.iter().find(|item| {
                    item.kind == Kind::File && item.source.path == path.to_string_lossy()
                }) {
                    existing.id.clone()
                } else {
                    configured_item(
                        evidence,
                        &path,
                        scope,
                        target.to_owned(),
                        Kind::File,
                        None,
                        None,
                    );
                    evidence
                        .items
                        .last()
                        .expect("newly inserted file")
                        .id
                        .clone()
                };
            evidence.relationships.push(Relationship {
                source_id: parent_id.clone(),
                target_id,
                relation: "references",
                evidence: source(instruction, Some(index + 1)),
                certainty: "observed",
            });
        }
    }
}

fn real_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

fn skills(root: &Path, evidence: &mut Evidence, encoding: Option<&str>) {
    skills_bounded(root, root, 0, 5, evidence, encoding);
}

fn skills_bounded(
    base_root: &Path,
    current: &Path,
    depth: usize,
    max_depth: usize,
    evidence: &mut Evidence,
    encoding: Option<&str>,
) {
    if depth > max_depth || !real_dir(current) {
        return;
    }
    let Ok(entries) = fs::read_dir(current) else {
        if depth == 0 {
            report(evidence, current, "skill directory unavailable");
        }
        return;
    };
    let mut paths: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    for dir in paths {
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if name.starts_with('.') || !real_dir(&dir) {
            continue;
        }
        let path = dir.join("SKILL.md");
        if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
            let rel_label = dir
                .strip_prefix(base_root)
                .ok()
                .map(|rel| rel.to_string_lossy().replace('\\', "/"))
                .filter(|rel| !rel.is_empty())
                .unwrap_or_else(|| name.clone());
            let header = skill_header(&path).ok().flatten();
            // Only source frontmatter is measured; rendered prompt descriptors
            // and full skill content remain unavailable.
            configured_item(
                evidence,
                &path,
                base_root,
                rel_label,
                Kind::Skill,
                header.as_deref(),
                encoding,
            );
        }
        skills_bounded(base_root, &dir, depth + 1, max_depth, evidence, encoding);
    }
}

pub(crate) fn skill_header(path: &Path) -> io::Result<Option<String>> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Ok(None);
    }
    let mut reader = BufReader::new(fs::File::open(path)?.take(64 * 1024));
    let mut header = String::new();
    reader.read_line(&mut header)?;
    if header.trim() != "---" {
        return Ok(None);
    }
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(None);
        }
        header.push_str(&line);
        if line.trim() == "---" {
            return Ok(Some(header));
        }
    }
}

fn workspace_chain(workspace: &Path) -> Vec<PathBuf> {
    let root = workspace
        .ancestors()
        .find(|dir| dir.join(".git").exists())
        .unwrap_or(workspace);
    let mut chain: Vec<_> = workspace
        .ancestors()
        .take_while(|dir| *dir != root)
        .map(Path::to_path_buf)
        .collect();
    chain.push(root.to_path_buf());
    chain.reverse();
    chain
}

/// Inspect the selected working directory, its Git-root instruction chain, and
/// optionally the explicitly authorized Codex home. No credential files are opened.
pub fn discover(
    workspace: &Path,
    codex_home: Option<&Path>,
    encoding: Option<&str>,
) -> io::Result<Evidence> {
    let workspace = workspace.canonicalize()?;
    if !workspace.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a workspace directory",
        ));
    }
    let mut evidence = Evidence::default();
    let home = codex_home.map(Path::canonicalize).transpose()?;
    let chain = workspace_chain(&workspace);
    let mut configs = Vec::new();
    if let Some(home) = &home {
        configs.push(home.join("config.toml"));
    }
    for dir in &chain {
        if real_dir(&dir.join(".codex")) {
            configs.push(dir.join(".codex/config.toml"));
        }
    }
    let mut fallback = Vec::new();
    for path in configs {
        if let Some(value) = config(&path, &mut evidence) {
            if let Some(model) = value.model {
                evidence.model = Some(model);
            }
            if let Some(names) = value.project_doc_fallback_filenames {
                fallback = names
                    .into_iter()
                    .filter(|name| {
                        Path::new(name).components().count() == 1
                            && !name.starts_with('.')
                            && name.ends_with(".md")
                    })
                    .collect();
            }
            for (name, settings) in value.mcp_servers {
                if settings.enabled == Some(false) {
                    continue;
                }
                configured_item(
                    &mut evidence,
                    &path,
                    path.parent().unwrap_or(&workspace),
                    format!("MCP server: {name}"),
                    Kind::ToolDefinition,
                    None,
                    None,
                );
            }
            if value.memories.and_then(|memories| memories.use_memories) == Some(true) {
                configured_item(
                    &mut evidence,
                    &path,
                    path.parent().unwrap_or(&workspace),
                    "Local memory enabled in configuration".into(),
                    Kind::Memory,
                    None,
                    None,
                );
            }
        }
    }
    let selected = encoding.or_else(|| evidence.model.as_deref().and_then(encoding_for_model));
    let mut names = vec!["AGENTS.override.md".to_owned(), "AGENTS.md".to_owned()];
    if let Some(home) = &home {
        instructions(home, &names, &mut evidence, selected);
        skills(&home.join("skills"), &mut evidence, selected);
    }
    names.extend(fallback);
    for dir in chain {
        instructions(&dir, &names, &mut evidence, selected);
        if real_dir(&dir.join(".agents")) {
            skills(&dir.join(".agents/skills"), &mut evidence, selected);
        }
        if real_dir(&dir.join(".codex")) {
            skills(&dir.join(".codex/skills"), &mut evidence, selected);
        }
    }
    Ok(evidence)
}

/// Current provider-specific configuration. Only conventional files in the
/// authorized workspace or known harness home are examined. Hook bodies and
/// agent definitions are intentionally represented by metadata.
pub fn provider_configuration(
    provider: crate::catalog::Provider,
    workspace: Option<&Path>,
    codex_home: Option<&Path>,
    evidence: &mut Evidence,
    encoding: Option<&str>,
) {
    use crate::catalog::Provider;
    let mut roots = Vec::new();
    if let Some(workspace) = workspace {
        roots.push((workspace.to_path_buf(), false));
    }
    if let (Some(codex_home), Some(home)) =
        (codex_home, std::env::var_os("HOME").map(PathBuf::from))
    {
        let dir = match provider {
            Provider::ClaudeCode => home.join(".claude"),
            Provider::GeminiCli => home.join(".gemini"),
            Provider::CopilotCli => home.join(".copilot"),
            Provider::VscodeChat | Provider::Copilot => home.join(".config/Code/User"),
            Provider::Codex => codex_home.to_path_buf(),
            _ => return,
        };
        roots.push((dir, true));
    }
    for (root, global) in roots {
        if !real_dir(&root) {
            continue;
        }
        let (instruction, config_dir, agent_dir) = match provider {
            Provider::ClaudeCode => ("CLAUDE.md", if global { "" } else { ".claude" }, "agents"),
            Provider::GeminiCli => ("GEMINI.md", if global { "" } else { ".gemini" }, "agents"),
            Provider::CopilotCli | Provider::VscodeChat | Provider::Copilot => (
                if global {
                    "copilot-instructions.md"
                } else {
                    ".github/copilot-instructions.md"
                },
                if global { "" } else { ".github" },
                "agents",
            ),
            Provider::Codex => ("AGENTS.md", if global { "" } else { ".codex" }, "agents"),
            _ => continue,
        };
        let before = evidence.items.len();
        if provider != Provider::Codex {
            let path = root.join(instruction);
            if path.parent().is_some_and(real_dir) {
                instructions(&root, &[instruction.into()], evidence, encoding);
            }
        }
        let config_root = root.join(config_dir);
        if real_dir(&config_root) {
            let agents = config_root.join(agent_dir);
            if let Some(entries) = real_dir(&agents)
                .then(|| fs::read_dir(&agents).ok())
                .flatten()
            {
                for file in entries.filter_map(Result::ok).take(256) {
                    let path = file.path();
                    if !file.file_type().is_ok_and(|ty| ty.is_file())
                        || !matches!(
                            path.extension().and_then(|ext| ext.to_str()),
                            Some("md" | "toml")
                        )
                    {
                        continue;
                    }
                    if let Some(name) = path.file_stem() {
                        configured_item(
                            evidence,
                            &path,
                            &root,
                            name.to_string_lossy().trim_end_matches(".agent").to_owned(),
                            Kind::Agent,
                            None,
                            None,
                        );
                    }
                }
            }
            #[derive(serde::Deserialize)]
            struct HookConfig {
                #[serde(default)]
                hooks: std::collections::BTreeMap<String, serde::de::IgnoredAny>,
            }
            let configs = if provider == Provider::CopilotCli
                || provider == Provider::VscodeChat
                || provider == Provider::Copilot
            {
                vec!["hooks.json"]
            } else {
                vec!["settings.json", "settings.local.json", "hooks.json"]
            };
            let mut config_paths = configs
                .into_iter()
                .map(|name| config_root.join(name))
                .collect::<Vec<_>>();
            let hook_dir = config_root.join("hooks");
            if let Some(entries) = real_dir(&hook_dir)
                .then(|| fs::read_dir(&hook_dir).ok())
                .flatten()
            {
                config_paths.extend(
                    entries
                        .filter_map(Result::ok)
                        .take(256)
                        .filter(|entry| entry.file_type().is_ok_and(|ty| ty.is_file()))
                        .map(|entry| entry.path())
                        .filter(|path| path.extension().is_some_and(|ext| ext == "json")),
                );
            }
            for path in config_paths {
                if let Some(config) = read_regular(&path)
                    .ok()
                    .flatten()
                    .and_then(|text| serde_json::from_str::<HookConfig>(&text).ok())
                {
                    for event in config.hooks.keys() {
                        configured_item(
                            evidence,
                            &path,
                            &root,
                            event.clone(),
                            Kind::Hook,
                            None,
                            None,
                        );
                    }
                }
            }
            if !global
                && (provider == Provider::CopilotCli
                    || provider == Provider::VscodeChat
                    || provider == Provider::Copilot)
            {
                let dirs = config_root.join("instructions");
                if let Some(entries) = real_dir(&dirs).then(|| fs::read_dir(&dirs).ok()).flatten() {
                    for entry in entries.filter_map(Result::ok).take(256) {
                        let path = entry.path();
                        if let Some(name) =
                            path.file_name().and_then(|v| v.to_str()).filter(|name| {
                                name.ends_with(".instructions.md")
                                    && entry.file_type().is_ok_and(|ty| ty.is_file())
                            })
                        {
                            instructions(&dirs, &[name.into()], evidence, encoding);
                        }
                    }
                }
            }
        }
        if global {
            for (index, item) in evidence.items.iter_mut().enumerate().skip(before) {
                item.id = format!("inventory:provider:{index}");
            }
        }
    }
}

/// Explicit preview for a previously measured instruction. Refuse a changed
/// file, and omit potentially sensitive lines before returning visible text.
pub fn instruction_preview(item: &Item) -> io::Result<Option<String>> {
    let path = Path::new(&item.source.path);
    let text = match item.kind {
        Kind::Instruction => read_regular(path)?,
        Kind::Skill => skill_header(path)?,
        _ => return Ok(None),
    };
    let Some(text) = text else {
        return Ok(None);
    };
    if item.content_hash.as_deref() != Some(hash(&text).as_str()) {
        return Ok(None);
    }
    Ok(Some(redact(&text).0))
}

/// Conservative line-based redaction. No claim of exhaustive secret detection.
pub(crate) fn redact(text: &str) -> (String, bool) {
    let mut private_block = false;
    let mut changed = false;
    let mut output = String::new();
    for line in text.split_inclusive('\n') {
        let lower = line.to_ascii_lowercase();
        if lower.contains("-----begin") && lower.contains("private key") {
            private_block = true;
        }
        let sensitive = private_block
            || [
                "secret",
                "password",
                "credential",
                "api_key",
                "api-key",
                "apikey",
                "bearer ",
                "access_token",
                "refresh_token",
                "auth_token",
                "api_token",
                "id_token",
                "session_token",
                "token=",
                "token:",
                "sk-",
                "ghp_",
                "github_pat_",
                "akia",
                "authorization",
                "://",
                "private key",
                "access_key",
                "access-key",
                "passwd",
                "ssh-rsa",
                "session_cookie",
                "cookie:",
                "set-cookie",
                "x-api-key",
                "eyj",
            ]
            .iter()
            .any(|word| lower.contains(word))
            || line
                .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '_' && ch != '-')
                .any(|word| {
                    word.len() >= 32
                        && word.chars().any(|ch| ch.is_ascii_digit())
                        && word.chars().any(|ch| ch.is_ascii_alphabetic())
                });
        if lower.contains("-----end") && lower.contains("private key") {
            private_block = false;
        }
        if sensitive {
            changed = true;
            output.push_str("[redacted]");
            if line.ends_with('\n') {
                output.push('\n');
            }
        } else {
            output.push_str(line);
        }
    }
    (output, changed)
}

/// Current local capabilities. A cached descriptor is evidence of availability,
/// never proof that it was selected or included in a historical request.
pub fn inventory(home: &Path, encoding: Option<&str>) -> Evidence {
    let mut evidence = Evidence::default();
    if !real_dir(home) {
        return evidence;
    }
    let config_path = home.join("config.toml");
    if let Some(value) = config(&config_path, &mut evidence) {
        evidence.model = value.model;
        for (name, settings) in value.mcp_servers {
            if settings.enabled == Some(false) {
                continue;
            }
            configured_item(
                &mut evidence,
                &config_path,
                home,
                format!("MCP server: {name}"),
                Kind::ToolDefinition,
                None,
                None,
            );
        }
    }
    let selected = encoding.or_else(|| evidence.model.as_deref().and_then(encoding_for_model));
    instructions(
        home,
        &["AGENTS.override.md".into(), "AGENTS.md".into()],
        &mut evidence,
        selected,
    );
    if let Some(user_home) = std::env::var_os("HOME").map(PathBuf::from) {
        let root = user_home.join(".agents");
        if real_dir(&root) {
            skills(&root.join("skills"), &mut evidence, selected);
        }
        let claude_root = user_home.join(".claude");
        if real_dir(&claude_root) {
            skills(&claude_root.join("skills"), &mut evidence, selected);
            let claude_marketplaces = claude_root.join("plugins/marketplaces");
            if real_dir(&claude_root.join("plugins")) && real_dir(&claude_marketplaces) {
                if let Ok(entries) = fs::read_dir(&claude_marketplaces) {
                    let mut dirs: Vec<_> = entries
                        .filter_map(Result::ok)
                        .map(|e| e.path())
                        .filter(|p| real_dir(p))
                        .collect();
                    dirs.sort();
                    for market in dirs {
                        skills(&market.join("skills"), &mut evidence, selected);
                    }
                }
            }
        }
    }
    skills(&home.join("skills"), &mut evidence, selected);
    skills(&home.join("skills/.system"), &mut evidence, selected);
    for item in &mut evidence.items {
        if item.kind == Kind::Skill {
            item.state = State::Available;
        }
    }
    let cache = home.join("plugins/cache");
    if real_dir(&home.join("plugins")) && real_dir(&cache) {
        // Only known plugin cache layout: marketplace/plugin/version/skills.
        // Never inspect scripts, auth, or arbitrary plugin configuration.
        fn dirs(path: &Path) -> Vec<PathBuf> {
            if !real_dir(path) {
                return Vec::new();
            }
            let mut paths: Vec<_> = fs::read_dir(path)
                .into_iter()
                .flatten()
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| real_dir(path))
                .collect();
            paths.sort();
            paths
        }
        let mut seen = std::collections::HashSet::new();
        for marketplace in dirs(&cache) {
            for plugin in dirs(&marketplace) {
                let mut versions = dirs(&plugin);
                versions.reverse();
                for version in versions {
                    let root = version.join("skills");
                    for skill in dirs(&root) {
                        let name = skill
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        let path = skill.join("SKILL.md");
                        if !fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file()) {
                            continue;
                        }
                        if !seen.insert((marketplace.clone(), plugin.clone(), name.clone())) {
                            continue;
                        }
                        let descriptor = skill_header(&path).ok().flatten();
                        configured_item(
                            &mut evidence,
                            &path,
                            &root,
                            name,
                            Kind::Skill,
                            descriptor.as_deref(),
                            selected,
                        );
                        if let Some(item) = evidence.items.last_mut() {
                            item.state = State::Available;
                        }
                    }
                    // Read only MCP declaration names from each known plugin manifest.
                    let manifest = version.join(".mcp.json");
                    if let Ok(Some(text)) = read_regular(&manifest) {
                        #[derive(serde::Deserialize)]
                        struct Manifest {
                            #[serde(rename = "mcpServers", default)]
                            servers: std::collections::BTreeMap<String, serde::de::IgnoredAny>,
                        }
                        if let Ok(value) = serde_json::from_str::<Manifest>(&text) {
                            for name in value.servers.keys() {
                                let key =
                                    (marketplace.clone(), plugin.clone(), format!("mcp:{name}"));
                                if seen.insert(key) {
                                    configured_item(
                                        &mut evidence,
                                        &manifest,
                                        &version,
                                        format!("Plugin MCP: {name}"),
                                        Kind::ToolDefinition,
                                        None,
                                        None,
                                    );
                                    if let Some(item) = evidence.items.last_mut() {
                                        item.state = State::Available;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    evidence
}
