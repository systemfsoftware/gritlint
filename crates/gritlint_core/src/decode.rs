use crate::domain::{
    CompiledRule, EmbeddedFile, FixtureCase, FixtureLayout, FixtureRule, FixtureUnit, Guidance,
    IgnoreGlobs, Language, NonEmpty, Pack, PackName, ParamName, ParsedRule, PathPolicy, RawTree,
    ReasonCode, RelPath, RuleId, RuleName, RuleSource, SelectedFile, SelectedFiles, SourcePath,
    Sources,
};
use crate::error::{FrontmatterProblem, GritlintError};
use globset::{Glob, GlobSetBuilder};
use rayon::prelude::*;
use regex::Regex;
use schemars::{JsonSchema, Schema, schema_for};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const MANIFEST: &str = "pack.json";
const RULES_DIR: &str = "rules";
const EXPECTED_LOCATIONS: &str = "expected-locations.txt";

static FILE_ARGUMENT: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"file\(\s*(\$[A-Za-z_][A-Za-z0-9_]*)").ok());

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(description = "Configuration read from gritlint.json at the scan root.")]
pub struct GritlintConfig {
    #[serde(rename = "$schema", default)]
    #[schemars(description = "Path or URL of this schema, for editors.")]
    pub schema: Option<String>,
    #[serde(default)]
    #[schemars(
        description = "Bundled packs to enable, each mapped to its parameters. A pack that is not listed never runs."
    )]
    pub packs: BTreeMap<String, BTreeMap<String, String>>,
    #[serde(default)]
    #[schemars(
        description = "Consumer rule files or directories (.md or .grit), resolved against this file's directory. Their ids are local/<stem>."
    )]
    pub rules: Vec<PathBuf>,
    #[serde(default)]
    #[schemars(description = "Gitignore-style globs of paths the scan skips.")]
    pub ignore: Vec<String>,
}

impl GritlintConfig {
    pub fn parse(text: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(text)
    }

    #[must_use]
    pub fn schema() -> Schema {
        schema_for!(Self)
    }

    #[must_use]
    pub fn schema_for_packs(packs: &[Pack]) -> Schema {
        let mut schema = Self::schema();
        let properties: serde_json::Map<String, Value> = packs
            .iter()
            .map(|pack| {
                let params: serde_json::Map<String, Value> = pack
                    .required_params()
                    .iter()
                    .map(|param| (param.as_str().to_owned(), json!({ "type": "string" })))
                    .collect();
                let required: Vec<&str> = pack
                    .required_params()
                    .iter()
                    .map(ParamName::as_str)
                    .collect();
                let entry = json!({
                    "type": "object",
                    "properties": params,
                    "required": required,
                    "additionalProperties": false,
                });
                (pack.name().as_str().to_owned(), entry)
            })
            .collect();
        if let Some(packs_schema) = schema
            .as_object_mut()
            .and_then(|root| root.get_mut("properties"))
            .and_then(|root_properties| root_properties.get_mut("packs"))
            .and_then(Value::as_object_mut)
        {
            packs_schema.insert("properties".into(), Value::Object(properties));
            packs_schema.insert("additionalProperties".into(), Value::Bool(false));
        }
        schema
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Manifest {
    #[serde(default)]
    required_params: Vec<String>,
}

pub fn enabled_packs(
    config: &GritlintConfig,
    config_path: &Path,
) -> Result<BTreeMap<PackName, BTreeMap<ParamName, String>>, GritlintError> {
    config
        .packs
        .iter()
        .map(|(pack, params)| {
            let typed = params
                .iter()
                .map(|(name, value)| {
                    ParamName::new(name)
                        .map(|name| (name, value.clone()))
                        .map_err(|reason| GritlintError::InvalidParamName {
                            name: name.clone(),
                            config: config_path.to_owned(),
                            reason,
                        })
                })
                .collect::<Result<BTreeMap<_, _>, _>>()?;
            Ok((PackName::new(pack.clone()), typed))
        })
        .collect()
}

pub fn ignore_globs(patterns: &[String]) -> Result<IgnoreGlobs, GritlintError> {
    let mut builder = GlobSetBuilder::new();
    for glob in patterns {
        let compiled = Glob::new(glob).map_err(|error| GritlintError::InvalidIgnoreGlob {
            glob: glob.clone(),
            message: error.to_string(),
        })?;
        builder.add(compiled);
    }
    builder
        .build()
        .map(IgnoreGlobs::new)
        .map_err(|error| GritlintError::InvalidIgnoreGlob {
            glob: patterns.join(", "),
            message: error.to_string(),
        })
}

pub fn embedded_packs(files: &[EmbeddedFile]) -> Result<Vec<Pack>, GritlintError> {
    let grouped = files.iter().fold(
        BTreeMap::<String, Vec<&EmbeddedFile>>::new(),
        |mut grouped, file| {
            if let Some((name, _)) = file.path().split_once('/') {
                grouped.entry(name.to_owned()).or_default().push(file);
            }
            grouped
        },
    );

    grouped
        .into_iter()
        .map(|(name, files)| {
            let manifest_path = format!("{name}/{MANIFEST}");
            let manifest = files
                .iter()
                .find(|file| file.path() == manifest_path)
                .ok_or_else(|| GritlintError::PackManifestMissing {
                    path: PathBuf::from(&name),
                })?;
            let manifest = parse_manifest(manifest.contents(), Path::new(&manifest.path()))?;

            let prefix = format!("{name}/{RULES_DIR}/");
            let mut sources: Vec<RuleSource> = files
                .iter()
                .filter(|file| {
                    file.path().starts_with(&prefix) && is_rule_file(Path::new(file.path()))
                })
                .map(|file| {
                    RuleSource::new(
                        SourcePath::new(PathBuf::from(file.path())),
                        file.contents().to_owned(),
                    )
                })
                .collect();
            sources.sort_by(|left, right| left.path().as_path().cmp(right.path().as_path()));

            Ok(Pack::new(PackName::new(name), manifest, sources))
        })
        .collect()
}

pub fn parse_rule(
    scope: Option<&PackName>,
    source: &RuleSource,
) -> Result<ParsedRule, GritlintError> {
    let path = source.path().as_path();
    let stem = path
        .file_stem()
        .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
    let name = RuleName::new(stem.clone());
    let id = scope.map_or_else(
        || RuleId::local(name.clone()),
        |pack| RuleId::in_pack(pack.clone(), name.clone()),
    );

    let (guidance, locate, text) = read_and_blank_frontmatter(source.text(), path)?;
    let (message, body, path_rule) = if is_markdown(path) {
        let (description, body, path_rule) = parse_markdown(&text, path)?;
        let message = if description.is_empty() {
            stem.clone()
        } else {
            description
        };
        (message, body, path_rule)
    } else {
        (stem.clone(), text, false)
    };

    if path_rule {
        let refuse = |problem: String| GritlintError::RulePath {
            path: path.to_owned(),
            problem,
        };
        if locate.is_some() {
            return Err(refuse(
                "has no text to locate in; remove its `locate` key".to_owned(),
            ));
        }
        let policy = parse_path_policy(&body).map_err(refuse)?;
        let language = Language::unparsed().ok_or_else(|| GritlintError::RuleNoLanguage {
            path: path.to_owned(),
        })?;
        return Ok(ParsedRule::assemble(
            id,
            name,
            message,
            body,
            source.path().clone(),
            language,
            Vec::new(),
            guidance,
            None,
        )
        .with_paths(policy));
    }

    let language = Language::of_body(&body).ok_or_else(|| GritlintError::RuleNoLanguage {
        path: path.to_owned(),
    })?;
    let targets = file_targets(&body);

    Ok(ParsedRule::assemble(
        id,
        name,
        message,
        body,
        source.path().clone(),
        language,
        targets,
        guidance,
        locate,
    ))
}

const REASON_CODE: &str = "reasonCode";
const NEXT_ACTION: &str = "nextAction";
const LOCATE: &str = "locate";
pub(crate) const FRONTMATTER_KEYS: [&str; 3] = [REASON_CODE, NEXT_ACTION, LOCATE];

fn read_and_blank_frontmatter(
    text: &str,
    path: &Path,
) -> Result<(Guidance, Option<String>, String), GritlintError> {
    let refuse = |key: &str, problem| GritlintError::RuleFrontmatter {
        path: path.to_owned(),
        key: key.to_owned(),
        problem,
    };
    let lines: Vec<&str> = text.lines().collect();
    let block = match lines.iter().position(|line| !line.trim().is_empty()) {
        Some(open) if lines.get(open).is_some_and(|line| line.trim() == "---") => {
            let close = (open + 1..lines.len())
                .find(|index| lines.get(*index).is_some_and(|line| line.trim() == "---"))
                .ok_or_else(|| GritlintError::RuleFrontmatterUnclosed {
                    path: path.to_owned(),
                })?;
            Some(open..=close)
        }
        _ => None,
    };
    let entries = block
        .clone()
        .and_then(|block| lines.get(block.start() + 1..*block.end()))
        .unwrap_or_default();

    let mut values = BTreeMap::<&str, &str>::new();
    for line in entries
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
    {
        let (key, value) = line
            .split_once(':')
            .map_or((line, ""), |(key, value)| (key.trim(), value.trim()));
        let key = FRONTMATTER_KEYS
            .into_iter()
            .find(|known| *known == key)
            .ok_or_else(|| refuse(key, FrontmatterProblem::Unknown))?;
        if value.is_empty() {
            return Err(refuse(key, FrontmatterProblem::Empty));
        }
        if values.insert(key, value).is_some() {
            return Err(refuse(key, FrontmatterProblem::Repeated));
        }
    }

    let required = |key: &str| {
        values
            .get(key)
            .copied()
            .ok_or_else(|| refuse(key, FrontmatterProblem::Missing))
    };
    let reason_code = ReasonCode::new(required(REASON_CODE)?)
        .ok_or_else(|| refuse(REASON_CODE, FrontmatterProblem::NotKebabCase))?;
    let guidance = Guidance::new(reason_code, required(NEXT_ACTION)?.to_owned());
    let locate = values.get(LOCATE).map(|value| (*value).to_owned());

    let mut blanked = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            if block.as_ref().is_some_and(|block| block.contains(&index)) {
                ""
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    if text.ends_with('\n') {
        blanked.push('\n');
    }
    Ok((guidance, locate, blanked))
}

pub fn load_rules(
    packs: &[Pack],
    enabled: &BTreeMap<PackName, BTreeMap<ParamName, String>>,
    consumer: Vec<RuleSource>,
    config_path: &Path,
) -> Result<NonEmpty<crate::domain::CompiledRule>, GritlintError> {
    let known = packs
        .iter()
        .map(|pack| pack.name().as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let mut parsed: Vec<ParsedRule> = Vec::new();
    let mut owners: BTreeMap<RuleName, PathBuf> = BTreeMap::new();

    for (name, params) in enabled {
        let pack = packs
            .iter()
            .find(|pack| pack.name() == name)
            .ok_or_else(|| GritlintError::UnknownPack {
                name: name.as_str().to_owned(),
                config: config_path.to_owned(),
                known: known.clone(),
            })?;
        for param in pack.required_params() {
            if !params.contains_key(param) {
                return Err(GritlintError::MissingPackParam {
                    pack: name.as_str().to_owned(),
                    param: param.as_str().to_owned(),
                    config: config_path.to_owned(),
                });
            }
        }
        for source in pack.sources() {
            let mut rule = parse_rule(Some(name), source)?;
            rule.with_params(params.clone());
            push_unique(&mut parsed, &mut owners, rule)?;
        }
    }

    let mut consumer = consumer;
    consumer.sort_by(|left, right| left.path().as_path().cmp(right.path().as_path()));
    consumer.dedup_by(|left, right| left.path() == right.path());
    for source in &consumer {
        push_unique(&mut parsed, &mut owners, parse_rule(None, source)?)?;
    }

    if parsed.is_empty() {
        return Err(GritlintError::NoRulesEnabled {
            config: config_path.to_owned(),
        });
    }

    let compiled = compile_rules(&parsed)?;
    NonEmpty::new(compiled).ok_or_else(|| GritlintError::NoRulesEnabled {
        config: config_path.to_owned(),
    })
}

pub fn select_files(paths: Vec<PathBuf>, root: &Path) -> Result<SelectedFiles, GritlintError> {
    let files = paths
        .into_iter()
        .map(|path| -> Result<Option<SelectedFile>, GritlintError> {
            let relative =
                RelPath::from_root(root, &path).map_err(|reason| GritlintError::RelPath {
                    path: path.display().to_string(),
                    reason,
                })?;
            let parsed = if is_hidden(&relative) {
                None
            } else {
                language_of(&path)
            };
            Ok(parsed
                .or_else(Language::unparsed)
                .map(|language| SelectedFile::new(language, relative)))
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .collect();
    SelectedFiles::new(files, root)
}

pub fn pack_from_tree(tree: &RawTree, directory: &Path) -> Result<Pack, GritlintError> {
    let name = PackName::new(
        directory
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
    );
    let manifest_path = directory.join(MANIFEST);
    let manifest = tree
        .file(&manifest_path)
        .ok_or_else(|| GritlintError::PackManifestMissing {
            path: directory.to_owned(),
        })?;
    let required = parse_manifest(manifest.contents(), &manifest_path)?;
    let sources = rule_sources_in(tree, &directory.join(RULES_DIR))?;
    Ok(Pack::new(name, required, sources))
}

fn rule_sources_in(tree: &RawTree, directory: &Path) -> Result<Vec<RuleSource>, GritlintError> {
    let mut files = direct_children(tree, directory)
        .into_iter()
        .filter(|path| tree.has_file(path) && is_rule_file(path))
        .collect::<Vec<_>>();
    files.sort();
    files
        .iter()
        .map(|path| source_of(tree, path))
        .collect::<Result<Vec<_>, _>>()
}

pub fn fixture_layout(tree: &RawTree) -> Result<FixtureLayout, GritlintError> {
    let root = tree.root();
    let mut packs = direct_children(tree, root)
        .into_iter()
        .filter(|path| tree.directories().contains(path) && tree.has_file(&path.join(MANIFEST)))
        .collect::<Vec<_>>();
    packs.sort();

    if packs.is_empty() {
        consumer_layout(tree, root)
    } else {
        packs
            .iter()
            .map(|directory| pack_layout(tree, directory))
            .collect::<Result<Vec<_>, _>>()
            .map(FixtureLayout::new)
    }
}

#[must_use]
pub fn is_rule_file(path: &Path) -> bool {
    path.extension().is_some_and(|extension| {
        extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("grit")
    })
}

pub fn compile_rules(parsed: &[ParsedRule]) -> Result<Vec<CompiledRule>, GritlintError> {
    let all: Vec<&ParsedRule> = parsed.iter().collect();
    parsed
        .par_iter()
        .map(|rule| CompiledRule::compile(rule, &all))
        .collect::<Vec<_>>()
        .into_iter()
        .collect()
}

fn push_unique(
    rules: &mut Vec<ParsedRule>,
    owners: &mut BTreeMap<RuleName, PathBuf>,
    rule: ParsedRule,
) -> Result<(), GritlintError> {
    let Some(first) = owners.get(rule.name()) else {
        owners.insert(rule.name().clone(), rule.path().as_path().to_owned());
        rules.push(rule);
        return Ok(());
    };
    Err(GritlintError::RuleCollision {
        id: rule.id().as_string(),
        first: first.clone(),
        second: rule.path().as_path().to_owned(),
    })
}

fn parse_manifest(text: &str, path: &Path) -> Result<Vec<ParamName>, GritlintError> {
    let manifest: Manifest =
        serde_json::from_str(text).map_err(|source| GritlintError::PackManifestParse {
            path: path.to_owned(),
            source,
        })?;
    manifest
        .required_params
        .iter()
        .map(|name| {
            ParamName::new(name).map_err(|reason| GritlintError::InvalidParamName {
                name: name.clone(),
                config: path.to_owned(),
                reason,
            })
        })
        .collect()
}

fn consumer_layout(tree: &RawTree, root: &Path) -> Result<FixtureLayout, GritlintError> {
    let mut rule_files = direct_children(tree, root)
        .into_iter()
        .filter(|path| tree.has_file(path) && is_rule_file(path))
        .collect::<Vec<_>>();
    rule_files.sort();
    let rules = rule_files
        .iter()
        .map(|path| parse_rule(None, &source_of(tree, path)?))
        .collect::<Result<Vec<_>, _>>()?;
    if rules.is_empty() {
        return Err(GritlintError::NoRulesFound {
            path: root.to_owned(),
        });
    }
    let unit = FixtureUnit {
        base: root.to_owned(),
        rules: rules
            .iter()
            .map(|rule| {
                let fixture = root.join("fixtures").join(rule.name().as_str());
                fixture_rule(tree, rule, &fixture)
            })
            .collect::<Result<Vec<_>, _>>()?,
    };
    Ok(FixtureLayout::new(vec![unit]))
}

fn pack_layout(tree: &RawTree, directory: &Path) -> Result<FixtureUnit, GritlintError> {
    let pack = pack_from_tree(tree, directory)?;
    let rules = pack
        .sources()
        .iter()
        .map(|source| parse_rule(Some(pack.name()), source))
        .collect::<Result<Vec<_>, _>>()?;
    if rules.is_empty() {
        return Err(GritlintError::NoRulesFound {
            path: directory.to_owned(),
        });
    }

    Ok(FixtureUnit {
        base: directory.to_owned(),
        rules: rules
            .iter()
            .map(|rule| {
                let fixture = directory.join("fixtures").join(rule.name().as_str());
                fixture_rule(tree, rule, &fixture)
            })
            .collect::<Result<Vec<_>, _>>()?,
    })
}

fn fixture_rule(
    tree: &RawTree,
    rule: &ParsedRule,
    fixture_directory: &Path,
) -> Result<FixtureRule, GritlintError> {
    Ok(FixtureRule {
        rule: rule.clone(),
        fixture_directory: fixture_directory.to_owned(),
        bad: case_directories(tree, &fixture_directory.join("bad"))
            .into_iter()
            .map(|directory| fixture_case(tree, crate::domain::CaseKind::Bad, &directory))
            .collect::<Result<Vec<_>, _>>()?,
        good: case_directories(tree, &fixture_directory.join("good"))
            .into_iter()
            .map(|directory| fixture_case(tree, crate::domain::CaseKind::Good, &directory))
            .collect::<Result<Vec<_>, _>>()?,
    })
}

fn fixture_case(
    tree: &RawTree,
    kind: crate::domain::CaseKind,
    case_directory: &Path,
) -> Result<FixtureCase, GritlintError> {
    let config_path = case_directory.join("gritlint.json");
    let (params, ignore) = match tree.file(&config_path) {
        None => (BTreeMap::new(), ignore_globs(&[])?),
        Some(file) => {
            let config = GritlintConfig::parse(file.contents()).map_err(|source| {
                GritlintError::ConfigParse {
                    path: config_path.clone(),
                    source,
                }
            })?;
            let params = config
                .packs
                .values()
                .flat_map(|values| values.iter())
                .map(|(name, value)| {
                    ParamName::new(name)
                        .map(|name| (name, value.clone()))
                        .map_err(|reason| GritlintError::InvalidParamName {
                            name: name.clone(),
                            config: config_path.clone(),
                            reason,
                        })
                })
                .collect::<Result<BTreeMap<_, _>, _>>()?;
            (params, ignore_globs(&config.ignore)?)
        }
    };

    let (files, sources) = select_case_files(tree, case_directory, &ignore)?;
    let expected_locations = tree
        .file(&case_directory.join(EXPECTED_LOCATIONS))
        .map(|file| {
            file.contents()
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_owned)
                .collect()
        });
    Ok(FixtureCase {
        kind,
        directory: case_directory.to_owned(),
        files,
        sources,
        params,
        expected_locations,
    })
}

type CaseEntry = (SelectedFile, (RelPath, String));

fn select_case_files(
    tree: &RawTree,
    case_directory: &Path,
    ignore: &IgnoreGlobs,
) -> Result<(SelectedFiles, Sources), GritlintError> {
    let (files, sources): (Vec<SelectedFile>, Vec<(RelPath, String)>) = tree
        .files()
        .iter()
        .filter(|file| file.path().starts_with(case_directory))
        .filter(|file| !skipped(file.path(), case_directory))
        .map(|file| -> Result<Option<CaseEntry>, GritlintError> {
            RelPath::from_root(case_directory, file.path())
                .map(|relative| {
                    let parsed = if is_hidden(&relative) {
                        None
                    } else {
                        language_of(file.path())
                    };
                    parsed.or_else(Language::unparsed).and_then(|language| {
                        let keep = !ignore.matches(relative.as_str());
                        keep.then(|| {
                            (
                                SelectedFile::new(language, relative.clone()),
                                (relative, file.contents().to_owned()),
                            )
                        })
                    })
                })
                .map_err(|reason| GritlintError::RelPath {
                    path: file.path().display().to_string(),
                    reason,
                })
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .flatten()
        .unzip();
    Ok((
        SelectedFiles::new(files, case_directory)?,
        sources.into_iter().collect(),
    ))
}

fn skipped(path: &Path, case_directory: &Path) -> bool {
    path.strip_prefix(case_directory).is_ok_and(|relative| {
        relative.components().any(|component| {
            let text = component.as_os_str().to_string_lossy();
            text == ".git" || text == "node_modules"
        })
    })
}

fn source_of(tree: &RawTree, path: &Path) -> Result<RuleSource, GritlintError> {
    tree.file(path)
        .map(|file| RuleSource::new(SourcePath::new(path.to_owned()), file.contents().to_owned()))
        .ok_or_else(|| GritlintError::RulePathMissing {
            path: path.to_owned(),
        })
}

fn case_directories(tree: &RawTree, directory: &Path) -> Vec<PathBuf> {
    let mut directories = direct_children(tree, directory)
        .into_iter()
        .filter(|path| tree.directories().contains(path))
        .collect::<Vec<_>>();
    directories.sort();
    directories
}

fn direct_children(tree: &RawTree, directory: &Path) -> Vec<PathBuf> {
    tree.directories()
        .iter()
        .filter(|path| path.parent() == Some(directory))
        .cloned()
        .chain(
            tree.files()
                .iter()
                .map(|file| file.path().to_owned())
                .filter(|path| path.parent() == Some(directory)),
        )
        .collect()
}

/// A path with a dot-named segment below the scan root. The walk reaches it so a path rule can
/// judge it, but no rule language reads it: hidden files were never scanned before path rules.
fn is_hidden(relative: &RelPath) -> bool {
    relative
        .as_str()
        .split('/')
        .any(|segment| segment.starts_with('.'))
}

fn language_of(path: &Path) -> Option<Language> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Language::from_extension(&extension)
}

fn is_markdown(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("md"))
}

/// Reads a path rule's block: `scope <regex>` at most once, then any number of `allow <regex>`.
/// The rest of the line is the regex, unquoted; blank lines and `#` comments are skipped.
fn parse_path_policy(body: &str) -> Result<PathPolicy, String> {
    let anchored = |pattern: &str| {
        Regex::new(&format!(r"\A(?:{pattern})\z")).map_err(|error| {
            format!("holds the pattern `{pattern}`, which is not a regex: {error}")
        })
    };
    let mut scope: Option<Regex> = None;
    let mut allow = Vec::new();
    for line in body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        match line.split_once(char::is_whitespace) {
            Some(("scope", pattern)) if scope.is_none() => scope = Some(anchored(pattern.trim())?),
            Some(("scope", _)) => return Err("declares `scope` twice".to_owned()),
            Some(("allow", pattern)) => allow.push(anchored(pattern.trim())?),
            _ => {
                return Err(format!(
                    "holds the line `{line}`; a path block takes `scope <regex>` and `allow <regex>` lines"
                ));
            }
        }
    }
    Ok(PathPolicy::new(scope, allow))
}

fn parse_markdown(text: &str, path: &Path) -> Result<(String, String, bool), GritlintError> {
    let lines: Vec<&str> = text.lines().collect();

    let mut cursor = 0;
    let mut title_line: Option<usize> = None;
    let mut grit: Option<(usize, usize)> = None;
    let mut path_rule = false;
    while let Some(line) = lines.get(cursor) {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            let is_path = trimmed == "```path";
            let is_grit = trimmed.starts_with("```grit") || is_path;
            let open = cursor + 1;
            let close = (open..lines.len())
                .find(|index| lines.get(*index).is_some_and(|line| line.trim() == "```"))
                .unwrap_or(lines.len());
            if is_grit {
                if grit.is_some() {
                    return Err(GritlintError::RuleNoGritBlock {
                        path: path.to_owned(),
                    });
                }
                grit = Some((cursor, close));
                path_rule = is_path;
            }
            cursor = close + 1;
            continue;
        }
        if title_line.is_none() && trimmed.starts_with("# ") {
            title_line = Some(cursor);
        }
        cursor += 1;
    }

    let (fence, close) = grit.ok_or_else(|| GritlintError::RuleNoGritBlock {
        path: path.to_owned(),
    })?;
    let body = lines
        .iter()
        .skip(fence + 1)
        .take(close.saturating_sub(fence + 1))
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let description = lines
        .iter()
        .enumerate()
        .take(fence)
        .filter(|(line, _)| Some(*line) != title_line)
        .map(|(_, line)| *line)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned();
    Ok((description, body, path_rule))
}

fn file_targets(body: &str) -> Vec<Regex> {
    let variables = FILE_ARGUMENT
        .iter()
        .flat_map(|detector| detector.captures_iter(body))
        .filter_map(|captures| captures.get(1).map(|capture| capture.as_str().to_owned()))
        .fold(Vec::<String>::new(), |mut variables, variable| {
            if !variables.contains(&variable) {
                variables.push(variable);
            }
            variables
        });

    variables
        .iter()
        .flat_map(|variable| {
            let detector = Regex::new(&format!(
                r#"{}\s*<:\s*r"((?:[^"\\]|\\.)*)""#,
                regex::escape(variable)
            ));
            detector.into_iter().flat_map(move |detector| {
                detector
                    .captures_iter(body)
                    .filter_map(|captures| {
                        captures.get(1).map(|capture| capture.as_str().to_owned())
                    })
                    .filter_map(|pattern| Regex::new(&pattern).ok())
                    .collect::<Vec<_>>()
            })
        })
        .fold(Vec::<Regex>::new(), |mut targets, target| {
            if !targets
                .iter()
                .any(|known| known.as_str() == target.as_str())
            {
                targets.push(target);
            }
            targets
        })
}
