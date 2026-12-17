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

pub(crate) const MANIFEST: &str = "pack.json";
pub(crate) const RULES_DIR: &str = "rules";
pub(crate) const FIXTURES_DIR: &str = "fixtures";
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
            Vec::new(),
            Vec::new(),
            Vec::new(),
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
    let path_branches = filename_path_branches(&body);
    let multifile_parts = multifile_required_parts(&body);
    let text_literals = text_literals(&body);
    let text_any = text_any_literals(&body);

    Ok(ParsedRule::assemble(
        id,
        name,
        message,
        body,
        source.path().clone(),
        language,
        targets,
        path_branches,
        multifile_parts,
        text_literals,
        text_any,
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
                let fixture = root.join(FIXTURES_DIR).join(rule.name().as_str());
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
                let fixture = directory.join(FIXTURES_DIR).join(rule.name().as_str());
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

fn filename_path_branches(body: &str) -> Vec<Vec<Regex>> {
    let chars: Vec<char> = body.chars().collect();
    let Some((definitions, main)) = pattern_definitions(&chars) else {
        return Vec::new();
    };
    let mut visiting: Vec<String> = Vec::new();
    let Some(branches) = required_branches(&main, &definitions, &mut visiting) else {
        return Vec::new();
    };
    compile_path_branches(&branches)
}

fn compile_path_branches(branches: &[Vec<String>]) -> Vec<Vec<Regex>> {
    if branches.iter().any(Vec::is_empty) {
        return Vec::new();
    }
    let mut compiled: Vec<Vec<Regex>> = Vec::new();
    for branch in branches {
        let mut regexes: Vec<Regex> = Vec::new();
        for pattern in branch {
            let Ok(regex) = Regex::new(pattern) else {
                return Vec::new();
            };
            if !regexes.iter().any(|known| known.as_str() == regex.as_str()) {
                regexes.push(regex);
            }
        }
        compiled.push(regexes);
    }
    compiled
}

fn pattern_definitions(chars: &[char]) -> Option<(Vec<(String, String)>, String)> {
    let mut definitions: Vec<(String, String)> = Vec::new();
    let mut removed: Vec<bool> = vec![false; chars.len()];
    let mut index = 0_usize;
    while index < chars.len() {
        if let Some((quote, start)) = string_start(chars, index) {
            index = quoted_end(chars, start, quote)?;
        } else if word_at(chars, index, "pattern") {
            let (name, body_start, span) = read_definition(chars, index)?;
            if definitions.iter().any(|(known, _)| known == &name) {
                return None;
            }
            for slot in removed.iter_mut().take(span.1).skip(span.0) {
                *slot = true;
            }
            definitions.push((name, body_start));
            index = span.1;
        } else {
            index += 1;
        }
    }
    let main: String = chars
        .iter()
        .zip(removed.iter())
        .filter(|(_, skip)| !**skip)
        .map(|(character, _)| *character)
        .collect();
    Some((definitions, main))
}

fn read_definition(chars: &[char], start: usize) -> Option<(String, String, (usize, usize))> {
    let mut index = skip_whitespace(chars, start + "pattern".len());
    let (name, next) = read_identifier(chars, index)?;
    index = skip_whitespace(chars, next);
    if chars.get(index) != Some(&'(') {
        return None;
    }
    let close = matching_delimiter(chars, index, '(', ')')?;
    if chars
        .get(index + 1..close)
        .is_some_and(|parameters| parameters.iter().any(|c| !c.is_whitespace()))
    {
        return None;
    }
    index = skip_whitespace(chars, close + 1);
    if chars.get(index) != Some(&'{') {
        return None;
    }
    let end = matching_delimiter(chars, index, '{', '}')?;
    let body: String = chars.get(index + 1..end)?.iter().collect();
    Some((name, body, (start, end + 1)))
}

fn required_branches(
    fragment: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<Vec<String>>> {
    let text = strip_language_line(fragment).trim();
    if word_at_start(text, "multifile") {
        return None;
    }
    if word_at_start(text, "or") {
        let parts = or_and_parts(text, "or")?;
        return parts
            .iter()
            .map(|part| required_set(part, definitions, visiting))
            .collect();
    }
    Some(vec![required_set(text, definitions, visiting)?])
}

fn required_set(
    fragment: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    let text = fragment.trim();
    if word_at_start(text, "or") {
        let parts = or_and_parts(text, "or")?;
        let mut sets = parts
            .iter()
            .map(|part| required_set(part, definitions, visiting))
            .collect::<Option<Vec<Vec<String>>>>()?;
        let first = sets.pop()?;
        return Some(
            first
                .into_iter()
                .filter(|pattern| sets.iter().all(|set| set.contains(pattern)))
                .collect(),
        );
    }
    if word_at_start(text, "and") {
        let parts = or_and_parts(text, "and")?;
        let mut required: Vec<String> = Vec::new();
        for part in &parts {
            for pattern in required_set(part, definitions, visiting)? {
                if !required.contains(&pattern) {
                    required.push(pattern);
                }
            }
        }
        return Some(required);
    }
    where_conjunct_regexes(text, &["$filename"], definitions, visiting)
}

// A negation may hide behind comments and parentheses: `// c\n(not foo())`.
fn starts_with_negation(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0_usize;
    loop {
        index = skip_trivia(&chars, index);
        if chars.get(index) == Some(&'(') {
            index += 1;
            continue;
        }
        break;
    }
    word_at(&chars, index, "not")
}

fn skip_trivia(chars: &[char], from: usize) -> usize {
    let mut index = from;
    loop {
        let before = index;
        while chars.get(index).is_some_and(|c| c.is_whitespace()) {
            index += 1;
        }
        if chars.get(index) == Some(&'/') && chars.get(index + 1) == Some(&'/') {
            index = line_end(chars, index);
        } else if let Some(end) = block_comment_end(chars, index) {
            index = end;
        }
        if index == before {
            return index;
        }
    }
}

fn where_conjunct_regexes(
    text: &str,
    variables: &[&str],
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    if starts_with_negation(text) {
        return Some(Vec::new());
    }
    let chars: Vec<char> = text.chars().collect();
    let where_index = match outer_where(&chars) {
        OuterWhere::Found(index) => index,
        OuterWhere::Absent => return Some(Vec::new()),
        OuterWhere::Malformed => return None,
    };
    let index = skip_whitespace(&chars, where_index + "where".len());
    if chars.get(index) != Some(&'{') {
        return None;
    }
    let close = matching_delimiter(&chars, index, '{', '}')?;
    let inner: String = chars.get(index + 1..close)?.iter().collect();
    let conjuncts = split_top_commas(&inner)?;
    let mut required: Vec<String> = Vec::new();
    for conjunct in &conjuncts {
        for variable in variables {
            for pattern in conjunct_regexes_for(variable, conjunct, definitions, visiting)? {
                if !required.contains(&pattern) {
                    required.push(pattern);
                }
            }
        }
    }
    Some(required)
}

fn conjunct_regexes_for(
    variable: &str,
    conjunct: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    let Some(rest) = conjunct.trim().strip_prefix(variable) else {
        return Some(Vec::new());
    };
    if rest.chars().next().is_some_and(is_identifier_continue) {
        return Some(Vec::new());
    }
    let Some(rest) = rest.trim_start().strip_prefix("<:") else {
        return Some(Vec::new());
    };
    let rest = rest.trim_start();
    if word_at_start(rest, "not") {
        return Some(Vec::new());
    }
    match raw_regex_literal(rest) {
        RawRegex::Literal(pattern) => return Some(vec![pattern]),
        RawRegex::Malformed => return None,
        RawRegex::NotLiteral => {}
    }
    let chars: Vec<char> = rest.chars().collect();
    let Some((name, next)) = read_identifier(&chars, 0) else {
        return Some(Vec::new());
    };
    if chars.get(skip_whitespace(&chars, next)) != Some(&'(') {
        return Some(Vec::new());
    }
    definition_required(&name, definitions, visiting)
}

fn definition_required(
    name: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    let Some(body) = definitions
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, body)| body.clone())
    else {
        return Some(Vec::new());
    };
    if visiting.iter().any(|known| known == name) {
        return None;
    }
    visiting.push(name.to_owned());
    let required = required_set(&body, definitions, visiting);
    visiting.pop();
    required
}

fn multifile_required_parts(body: &str) -> Vec<Vec<Regex>> {
    let chars: Vec<char> = body.chars().collect();
    let Some((definitions, main)) = pattern_definitions(&chars) else {
        return Vec::new();
    };
    let Some(parts) = multifile_parts(&main) else {
        return Vec::new();
    };
    let mut compiled: Vec<Vec<Regex>> = Vec::new();
    for part in &parts {
        let mut visiting: Vec<String> = Vec::new();
        let Some(regexes) = part_required_regexes(part, &definitions, &mut visiting) else {
            return Vec::new();
        };
        let mut compiled_part: Vec<Regex> = Vec::new();
        for pattern in &regexes {
            let Ok(regex) = Regex::new(pattern) else {
                return Vec::new();
            };
            compiled_part.push(regex);
        }
        compiled.push(compiled_part);
    }
    compiled
}

fn multifile_parts(main: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = main.chars().collect();
    let mut index = 0_usize;
    while index < chars.len() {
        if let Some((quote, start)) = string_start(&chars, index) {
            index = quoted_end(&chars, start, quote)?;
        } else if word_at(&chars, index, "multifile") {
            if !only_trivia(chars.get(..index).unwrap_or(&[])) {
                return None;
            }
            let open = skip_whitespace(&chars, index + "multifile".len());
            if chars.get(open) != Some(&'{') {
                return None;
            }
            let close = matching_delimiter(&chars, open, '{', '}')?;
            if !only_trivia(chars.get(close + 1..).unwrap_or(&[])) {
                return None;
            }
            let inner: String = chars.get(open + 1..close)?.iter().collect();
            return split_top_commas(&inner);
        } else {
            index += 1;
        }
    }
    None
}

// Whitespace, comments and a `language <name>` line carry no pattern, so a
// `multifile` block after only those is still the whole rule.
fn only_trivia(chars: &[char]) -> bool {
    let mut index = 0_usize;
    while index < chars.len() {
        if chars.get(index).is_some_and(|c| c.is_whitespace()) {
            index += 1;
            continue;
        }
        if word_at(chars, index, "language") {
            index = line_end(chars, index);
            continue;
        }
        if chars.get(index) == Some(&'/') && chars.get(index + 1) == Some(&'/') {
            index = line_end(chars, index);
            continue;
        }
        match block_comment_end(chars, index) {
            Some(end) => index = end,
            None if chars.get(index) == Some(&'/') && chars.get(index + 1) == Some(&'*') => {
                return false;
            }
            None => return false,
        }
    }
    true
}

fn line_end(chars: &[char], from: usize) -> usize {
    let mut index = from;
    while chars.get(index).is_some_and(|c| *c != '\n') {
        index += 1;
    }
    index
}

fn block_comment_end(chars: &[char], from: usize) -> Option<usize> {
    if chars.get(from) != Some(&'/') || chars.get(from + 1) != Some(&'*') {
        return None;
    }
    let mut scan = from + 2;
    while scan + 1 < chars.len() {
        if chars.get(scan) == Some(&'*') && chars.get(scan + 1) == Some(&'/') {
            return Some(scan + 2);
        }
        scan += 1;
    }
    None
}

fn part_required_regexes(
    part: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    let text = part.trim();
    if starts_with_negation(text) {
        return Some(Vec::new());
    }
    let chars: Vec<char> = text.chars().collect();
    let mut index = 0_usize;
    while word_at(&chars, index, "bubble") {
        let open = skip_whitespace(&chars, index + "bubble".len());
        if chars.get(open) != Some(&'(') {
            return Some(Vec::new());
        }
        let close = matching_delimiter(&chars, open, '(', ')')?;
        index = skip_whitespace(&chars, close + 1);
    }
    if !word_at(&chars, index, "file") {
        return Some(Vec::new());
    }
    let mut variables: Vec<String> = vec!["$filename".to_owned()];
    let open = skip_whitespace(&chars, index + "file".len());
    if chars.get(open) == Some(&'(') {
        let close = matching_delimiter(&chars, open, '(', ')')?;
        let params: String = chars.get(open + 1..close)?.iter().collect();
        if let Some(first) = params.split(',').next().map(str::trim)
            && first.starts_with('$')
            && params.contains(',')
        {
            variables.push(first.to_owned());
        }
    }
    let refs: Vec<&str> = variables.iter().map(String::as_str).collect();
    where_conjunct_regexes(text, &refs, definitions, visiting)
}

fn strip_language_line(fragment: &str) -> &str {
    let trimmed = fragment.trim_start();
    if word_at_start(trimmed, "language") {
        return match trimmed.find('\n') {
            Some(newline) => trimmed.get(newline + 1..).unwrap_or(""),
            None => "",
        };
    }
    trimmed
}

fn text_literals(body: &str) -> Vec<String> {
    let chars: Vec<char> = body.chars().collect();
    let Some((definitions, main)) = pattern_definitions(&chars) else {
        return Vec::new();
    };
    let mut visiting: Vec<String> = Vec::new();
    fragment_literals(&main, &definitions, &mut visiting)
}

fn fragment_literals(
    fragment: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Vec<String> {
    let text = strip_language_line(fragment).trim();
    if word_at_start(text, "multifile") {
        return Vec::new();
    }
    if word_at_start(text, "or") {
        let Some(parts) = or_and_parts(text, "or") else {
            return Vec::new();
        };
        return intersect(
            parts
                .iter()
                .map(|part| fragment_literals(part, definitions, visiting)),
        );
    }
    if word_at_start(text, "and") {
        let Some(parts) = or_and_parts(text, "and") else {
            return Vec::new();
        };
        return union(
            parts
                .iter()
                .map(|part| fragment_literals(part, definitions, visiting)),
        );
    }
    where_literals(text, definitions, visiting)
}

fn where_literals(
    text: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Vec<String> {
    if starts_with_negation(text) {
        return Vec::new();
    }
    let chars: Vec<char> = text.chars().collect();
    let where_index = match outer_where(&chars) {
        OuterWhere::Found(index) => index,
        OuterWhere::Absent | OuterWhere::Malformed => return Vec::new(),
    };
    let index = skip_whitespace(&chars, where_index + "where".len());
    if chars.get(index) != Some(&'{') {
        return Vec::new();
    }
    let Some(close) = matching_delimiter(&chars, index, '{', '}') else {
        return Vec::new();
    };
    let Some(inner): Option<String> = chars
        .get(index + 1..close)
        .map(|slice| slice.iter().collect())
    else {
        return Vec::new();
    };
    let Some(conjuncts) = split_top_commas(&inner) else {
        return Vec::new();
    };
    let bound = bound_node_variables(text);
    let mut required: Vec<String> = Vec::new();
    for conjunct in &conjuncts {
        for literal in conjunct_literals(conjunct, &bound, definitions, visiting) {
            if !required.contains(&literal) {
                required.push(literal);
            }
        }
    }
    required
}

fn conjunct_literals(
    conjunct: &str,
    bound: &[String],
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Vec<String> {
    let text = conjunct.trim();
    if starts_with_negation(text) {
        return Vec::new();
    }
    let Some(rest) = text.strip_prefix("$program").and_then(|rest| {
        if rest.chars().next().is_some_and(is_identifier_continue) {
            None
        } else {
            rest.trim_start().strip_prefix("<:")
        }
    }) else {
        return node_regex_literals(text, bound);
    };
    let rest = rest.trim_start();
    let rest = if word_at_start(rest, "contains") {
        rest.get("contains".len()..).unwrap_or("").trim_start()
    } else {
        return Vec::new();
    };
    let chars: Vec<char> = rest.chars().collect();
    let Some((name, next)) = read_identifier(&chars, 0) else {
        return Vec::new();
    };
    if chars.get(skip_whitespace(&chars, next)) != Some(&'(') {
        return Vec::new();
    }
    let Some(body) = definitions
        .iter()
        .find(|(known, _)| known == &name)
        .map(|(_, body)| body.clone())
    else {
        return Vec::new();
    };
    if visiting.contains(&name) {
        return Vec::new();
    }
    visiting.push(name);
    let literals = fragment_literals(&body, definitions, visiting);
    visiting.pop();
    literals
}

fn node_regex_literals(text: &str, bound: &[String]) -> Vec<String> {
    let Some(rest) = text.trim().strip_prefix('$') else {
        return Vec::new();
    };
    let chars: Vec<char> = rest.chars().collect();
    let Some((name, next)) = read_identifier(&chars, 0) else {
        return Vec::new();
    };
    let variable = format!("${name}");
    if !bound.iter().any(|known| known == &variable) {
        return Vec::new();
    }
    let rest: String = chars.get(next..).unwrap_or(&[]).iter().collect();
    let Some(rest) = rest.trim_start().strip_prefix("<:") else {
        return Vec::new();
    };
    let rest = rest.trim_start();
    if word_at_start(rest, "not") {
        return Vec::new();
    }
    match raw_regex_literal(rest) {
        RawRegex::Literal(pattern) => regex_literals(&pattern),
        RawRegex::Malformed | RawRegex::NotLiteral => Vec::new(),
    }
}

fn bound_node_variables(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let negated = negated_spans(&chars);
    let path_variables = file_first_parameters(&chars);
    let alternatives = alternative_spans(&chars);
    let mut bound: Vec<String> = Vec::new();
    let mut assigned: Vec<String> = Vec::new();
    let mut index = 0_usize;
    while index < chars.len() {
        let exclusions = BindingExclusions {
            negated: &negated,
            path_variables: &path_variables,
            alternatives: &alternatives,
        };
        let Some(next) = step_binding(&chars, index, &mut bound, &mut assigned, &exclusions) else {
            break;
        };
        index = next;
    }
    bound.retain(|variable| !assigned.contains(variable));
    bound
}

// `not` guarantees only that its operand is absent, so a metavariable it
// captures says nothing about the file's text.
fn negated_spans(chars: &[char]) -> Vec<(usize, usize)> {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut index = 0_usize;
    while index < chars.len() {
        if let Some((quote, start)) = string_start(chars, index) {
            let Some(end) = quoted_end(chars, start, quote) else {
                break;
            };
            index = end;
            continue;
        }
        if word_at(chars, index, "not") {
            let end = operand_end(chars, index + "not".len());
            spans.push((index, end));
            index = end;
            continue;
        }
        index += 1;
    }
    spans
}

fn operand_end(chars: &[char], from: usize) -> usize {
    let mut depth = 0_i32;
    let mut index = from;
    while index < chars.len() {
        if chars.get(index) == Some(&'/') && chars.get(index + 1) == Some(&'/') {
            index = line_end(chars, index);
            continue;
        }
        if let Some(end) = block_comment_end(chars, index) {
            index = end;
            continue;
        }
        match chars.get(index) {
            Some('`' | '"') => {
                let Some((quote, start)) = string_start(chars, index) else {
                    return index;
                };
                let Some(end) = quoted_end(chars, start, quote) else {
                    return index;
                };
                index = end;
                continue;
            }
            Some('\'') => {
                // A single-quoted literal inside the operand is not a boundary.
                let mut scan = index + 1;
                let mut closed = None;
                while scan < chars.len() {
                    match chars.get(scan) {
                        Some('\\') => scan += 2,
                        Some('\'') => {
                            closed = Some(scan + 1);
                            break;
                        }
                        Some(_) => scan += 1,
                        None => break,
                    }
                }
                match closed {
                    Some(end) => {
                        index = end;
                        continue;
                    }
                    None => return index,
                }
            }
            Some('(' | '[' | '{') => depth += 1,
            Some(')' | ']' | '}') => {
                if depth == 0 {
                    return index;
                }
                depth -= 1;
            }
            Some(',') if depth == 0 => return index,
            Some(_) => {}
            None => return index,
        }
        index += 1;
    }
    index
}

fn file_path_argument(argument: &[char], position: usize) -> Option<String> {
    let at = skip_trivia(argument, 0);
    let start = if word_at(argument, at, "name") {
        let equals = skip_trivia(argument, at + "name".len());
        (argument.get(equals) == Some(&'=')).then(|| skip_trivia(argument, equals + 1))?
    } else if position == 0 {
        at
    } else {
        return None;
    };
    metavariable_at(argument, start).map(|(name, _)| name)
}

fn file_first_parameters(chars: &[char]) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut index = 0_usize;
    while index < chars.len() {
        if word_at(chars, index, "file") {
            let open = skip_trivia(chars, index + "file".len());
            if chars.get(open) == Some(&'(')
                && let Some(close) = matching_delimiter(chars, open, '(', ')')
            {
                let arguments: String = chars.get(open + 1..close).unwrap_or(&[]).iter().collect();
                for (position, argument) in split_top_commas(&arguments)
                    .unwrap_or_default()
                    .into_iter()
                    .enumerate()
                {
                    let argument: Vec<char> = argument.chars().collect();
                    if let Some(name) = file_path_argument(&argument, position)
                        && !found.contains(&name)
                    {
                        found.push(name);
                    }
                }
            }
        }
        index += 1;
    }
    found
}

// A metavariable bound in only one `or` branch is not bound at all: siblings
// of the branch may match without it.
fn alternative_spans(chars: &[char]) -> Vec<(usize, usize)> {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut index = 0_usize;
    while index < chars.len() {
        if let Some((quote, start)) = string_start(chars, index) {
            let Some(end) = quoted_end(chars, start, quote) else {
                break;
            };
            index = end;
            continue;
        }
        let keyword = if word_at(chars, index, "or") {
            Some("or")
        } else if word_at(chars, index, "any") {
            Some("any")
        } else {
            None
        };
        if let Some(keyword) = keyword {
            let open = skip_trivia(chars, index + keyword.len());
            if chars.get(open) == Some(&'{')
                && let Some(close) = matching_delimiter(chars, open, '{', '}')
            {
                spans.push((index, close + 1));
                index = close + 1;
                continue;
            }
        }
        index += 1;
    }
    spans
}

fn string_spans(chars: &[char]) -> Vec<(usize, usize)> {
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut index = 0_usize;
    while index < chars.len() {
        if let Some((quote, start)) = string_start(chars, index) {
            let Some(end) = quoted_end(chars, start, quote) else {
                break;
            };
            spans.push((start, end));
            index = end;
            continue;
        }
        index += 1;
    }
    spans
}

// A conjunct whose subject is a path binds path text, so nothing it captures is
// body text.
fn path_subject(chars: &[char], index: usize, path_variables: &[String]) -> bool {
    let mut start = index;
    let mut depth = 0_i32;
    let strings = string_spans(chars);
    while start > 0 {
        if let Some((open, _)) = strings
            .iter()
            .find(|(open, close)| start > *open && start - 1 < *close)
        {
            start = *open;
            continue;
        }
        match chars.get(start - 1) {
            Some(')' | ']' | '}') => depth += 1,
            Some('(' | '[' | '{') if depth > 0 => depth -= 1,
            Some('{' | ',') if depth == 0 => break,
            Some(_) => {}
            None => break,
        }
        start -= 1;
    }
    let mut at = skip_trivia(chars, start);
    // A conjunct may be wrapped in parentheses; they are not its subject.
    while chars.get(at) == Some(&'(') {
        at = skip_trivia(chars, at + 1);
    }
    let rest: String = chars.get(at..).unwrap_or(&[]).iter().collect();
    ["$filename", "$name"]
        .iter()
        .copied()
        .chain(path_variables.iter().map(String::as_str))
        .any(|subject| {
            rest.starts_with(subject)
                && !rest
                    .chars()
                    .nth(subject.chars().count())
                    .is_some_and(is_identifier_continue)
        })
}

fn in_spans(spans: &[(usize, usize)], index: usize) -> bool {
    spans
        .iter()
        .any(|(start, end)| index >= *start && index < *end)
}

struct BindingExclusions<'a> {
    negated: &'a [(usize, usize)],
    path_variables: &'a [String],
    alternatives: &'a [(usize, usize)],
}

fn step_binding(
    chars: &[char],
    index: usize,
    bound: &mut Vec<String>,
    assigned: &mut Vec<String>,
    exclusions: &BindingExclusions<'_>,
) -> Option<usize> {
    if let Some((quote, start)) = string_start(chars, index) {
        let end = quoted_end(chars, start, quote)?;
        if quote == '`'
            && !in_spans(exclusions.negated, index)
            && !in_spans(exclusions.alternatives, index)
            && !path_subject(chars, index, exclusions.path_variables)
        {
            let inner: String = chars
                .get(start + 1..end.saturating_sub(1))?
                .iter()
                .collect();
            for variable in snippet_metavariables(&inner) {
                remember(bound, variable);
            }
        }
        return Some(end);
    }
    if let Some((variable, next)) = field_binding_at(chars, index) {
        if !in_spans(exclusions.negated, index)
            && !in_spans(exclusions.alternatives, index)
            && !path_subject(chars, index, exclusions.path_variables)
        {
            remember(bound, variable);
        }
        return Some(next);
    }
    if let Some((name, next)) = metavariable_at(chars, index)
        && next_is_assignment(chars, next)
    {
        remember(assigned, name);
        return Some(next);
    }
    Some(index + 1)
}

fn remember(items: &mut Vec<String>, item: String) {
    if !items.contains(&item) {
        items.push(item);
    }
}

fn snippet_metavariables(snippet: &str) -> Vec<String> {
    let chars: Vec<char> = snippet.chars().collect();
    let mut found: Vec<String> = Vec::new();
    let mut index = 0_usize;
    while index < chars.len() {
        if let Some((name, next)) = metavariable_at(&chars, index) {
            if !next_is_assignment(&chars, next)
                && !preceded_by_as(&chars, index)
                && !is_regex_capture(&chars, index)
                && !found.contains(&name)
            {
                found.push(name);
            }
            index = next;
            continue;
        }
        index += 1;
    }
    found
}

fn metavariable_at(chars: &[char], index: usize) -> Option<(String, usize)> {
    if chars.get(index) != Some(&'$') {
        return None;
    }
    let (name, next) = read_identifier(chars, index + 1)?;
    Some((format!("${name}"), next))
}

fn preceded_by_as(chars: &[char], index: usize) -> bool {
    let end = skip_whitespace_back(chars, index);
    if end < 2 || chars.get(end - 2) != Some(&'a') || chars.get(end - 1) != Some(&'s') {
        return false;
    }
    !chars
        .get(end.wrapping_sub(3))
        .is_some_and(|c| is_identifier_continue(*c))
}

fn is_regex_capture(chars: &[char], index: usize) -> bool {
    let paren = skip_whitespace_back(chars, index);
    if chars.get(paren.wrapping_sub(1)) != Some(&'(') {
        return false;
    }
    let quote = skip_whitespace_back(chars, paren - 1);
    chars.get(quote.wrapping_sub(1)) == Some(&'"')
}

fn next_is_assignment(chars: &[char], next: usize) -> bool {
    let after = skip_trivia(chars, next);
    chars.get(after) == Some(&'=')
        || (chars.get(after) == Some(&'+') && chars.get(after + 1) == Some(&'='))
}

fn field_binding_at(chars: &[char], index: usize) -> Option<(String, usize)> {
    if chars.get(index) != Some(&'$') {
        return None;
    }
    let equals = skip_whitespace_back(chars, index);
    if chars.get(equals.wrapping_sub(1)) != Some(&'=') {
        return None;
    }
    let field_end = skip_whitespace_back(chars, equals - 1);
    let field_start = identifier_start_before(chars, field_end);
    let field: String = chars.get(field_start..field_end)?.iter().collect();
    if field == "name" {
        return None;
    }
    let before = skip_whitespace_back(chars, field_start);
    if !matches!(chars.get(before.wrapping_sub(1)), Some('(' | ',')) {
        return None;
    }
    let (name, next) = read_identifier(chars, index + 1)?;
    Some((format!("${name}"), next))
}

fn skip_whitespace_back(chars: &[char], mut index: usize) -> usize {
    while index > 0 && chars.get(index - 1).is_some_and(|c| c.is_whitespace()) {
        index -= 1;
    }
    index
}

fn identifier_start_before(chars: &[char], end: usize) -> usize {
    let mut index = end;
    while index > 0
        && chars
            .get(index - 1)
            .is_some_and(|c| is_identifier_continue(*c))
    {
        index -= 1;
    }
    index
}

fn regex_literals(pattern: &str) -> Vec<String> {
    if pattern.contains(['|', '(', ')', '?', '*', '{', '}']) {
        return Vec::new();
    }
    let chars: Vec<char> = pattern.chars().collect();
    let mut runs: Vec<String> = Vec::new();
    let mut run = String::new();
    let mut index = 0_usize;
    while index < chars.len() {
        match chars.get(index) {
            Some('[') => {
                push_run(&mut run, &mut runs);
                let Some(after) = skip_character_class(&chars, index) else {
                    return Vec::new();
                };
                index = after;
            }
            Some('\\') => {
                let escaped = chars.get(index + 1).copied();
                match escaped {
                    Some(character) if is_regex_punctuation(character) => {
                        run.push(character);
                        index += 2;
                    }
                    // `\d`, `\w`, `\s`, `\b` and every other letter escape stand for
                    // something other than themselves (`\x41` is "A"), so the pattern
                    // guarantees no text at this position: no literal is derivable.
                    Some(_) | None => return Vec::new(),
                }
            }
            Some('+' | '.' | '^' | '$') => {
                push_run(&mut run, &mut runs);
                index += 1;
            }
            Some(character) => {
                run.push(*character);
                index += 1;
            }
            None => break,
        }
    }
    push_run(&mut run, &mut runs);
    runs.retain(|literal| literal.chars().count() >= MIN_LITERAL);
    runs
}

const MIN_LITERAL: usize = 6;

fn skip_character_class(chars: &[char], open: usize) -> Option<usize> {
    let mut index = open + 1;
    // `[]abc]` and `[^]abc]`: the first `]` is a member, not the close.
    if chars.get(index) == Some(&'^') {
        index += 1;
    }
    if chars.get(index) == Some(&']') {
        index += 1;
    }
    while index < chars.len() {
        match chars.get(index) {
            Some('\\') => index += 2,
            // A nested class (`[:alpha:]`, `[a-z&&[^c]]`) is not a plain class:
            // bail so no tail of it is read as required text.
            Some('[') | None => return None,
            Some(']') => return Some(index + 1),
            Some(_) => index += 1,
        }
    }
    None
}

fn push_run(run: &mut String, runs: &mut Vec<String>) {
    if !run.is_empty() {
        runs.push(std::mem::take(run));
    }
}

fn is_regex_punctuation(character: char) -> bool {
    matches!(
        character,
        '.' | '*'
            | '+'
            | '?'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | '|'
            | '^'
            | '$'
            | '\\'
            | '"'
            | '\''
    )
}

fn intersect(sets: impl Iterator<Item = Vec<String>>) -> Vec<String> {
    let mut sets = sets;
    let Some(first) = sets.next() else {
        return Vec::new();
    };
    sets.fold(first, |kept, next| {
        kept.into_iter()
            .filter(|literal| next.contains(literal))
            .collect()
    })
}

fn union(sets: impl Iterator<Item = Vec<String>>) -> Vec<String> {
    let mut required: Vec<String> = Vec::new();
    for set in sets {
        for literal in set {
            if !required.contains(&literal) {
                required.push(literal);
            }
        }
    }
    required
}

fn text_any_literals(body: &str) -> Vec<String> {
    let chars: Vec<char> = body.chars().collect();
    let Some((definitions, main)) = pattern_definitions(&chars) else {
        return Vec::new();
    };
    let mut visiting: Vec<String> = Vec::new();
    fragment_any(&main, &definitions, &mut visiting).unwrap_or_default()
}

fn fragment_any(
    fragment: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    let text = strip_language_line(fragment).trim();
    if word_at_start(text, "multifile") {
        return None;
    }
    if word_at_start(text, "or")
        && let Some(parts) = or_and_parts(text, "or")
    {
        let mut any: Vec<String> = Vec::new();
        for part in &parts {
            for literal in fragment_any(part, definitions, visiting)? {
                remember(&mut any, literal);
            }
        }
        return (!any.is_empty()).then_some(any);
    }
    if word_at_start(text, "and")
        && let Some(parts) = or_and_parts(text, "and")
    {
        let mut any: Vec<String> = Vec::new();
        for part in &parts {
            if let Some(part_any) = fragment_any(part, definitions, visiting) {
                for literal in part_any {
                    remember(&mut any, literal);
                }
            }
        }
        return (!any.is_empty()).then_some(any);
    }
    where_any(text, definitions, visiting)
}

fn where_any(
    text: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    if starts_with_negation(text) {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let OuterWhere::Found(where_index) = outer_where(&chars) else {
        return bare_any(text, definitions, visiting);
    };
    let mut any: Vec<String> = Vec::new();
    let pattern = as_prefix(text).map_or_else(
        || text.get(..where_index).unwrap_or(""),
        |(prefix, _)| prefix,
    );
    if !pattern.trim().is_empty()
        && let Some(pattern_any) = fragment_any(pattern, definitions, visiting)
    {
        for literal in pattern_any {
            remember(&mut any, literal);
        }
    }
    let index = skip_whitespace(&chars, where_index + "where".len());
    if chars.get(index) == Some(&'{')
        && let Some(close) = matching_delimiter(&chars, index, '{', '}')
        && let Some(inner) = chars
            .get(index + 1..close)
            .map(|slice| slice.iter().collect::<String>())
        && let Some(conjuncts) = split_top_commas(&inner)
    {
        let bound = bound_node_variables(text);
        for conjunct in &conjuncts {
            if let Some(conjunct_any) = conjunct_any(conjunct, &bound, definitions, visiting) {
                for literal in conjunct_any {
                    remember(&mut any, literal);
                }
            }
        }
    }
    (!any.is_empty()).then_some(any)
}

fn bare_any(
    text: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    if text.starts_with('`') {
        return snippet_any(text);
    }
    if let Some(rest) = text.strip_prefix("contains") {
        return contained_any(rest, definitions, visiting);
    }
    let chars: Vec<char> = text.chars().collect();
    if let Some((name, next)) = read_identifier(&chars, 0)
        && chars.get(skip_whitespace(&chars, next)) == Some(&'(')
    {
        return definition_any(&name, definitions, visiting);
    }
    node_regex_any(text, &[])
}

fn contained_any(
    rest: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    let rest = rest.trim_start();
    if rest.starts_with('`') {
        return snippet_any(rest);
    }
    let chars: Vec<char> = rest.chars().collect();
    let (name, next) = read_identifier(&chars, 0)?;
    if chars.get(skip_whitespace(&chars, next)) != Some(&'(') {
        return None;
    }
    definition_any(&name, definitions, visiting)
}

fn definition_any(
    name: &str,
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    let body = definitions
        .iter()
        .find(|(known, _)| known == name)
        .map(|(_, body)| body.clone())?;
    if visiting.iter().any(|known| known == name) {
        return None;
    }
    visiting.push(name.to_owned());
    let any = fragment_any(&body, definitions, visiting);
    visiting.pop();
    any
}

fn conjunct_any(
    conjunct: &str,
    bound: &[String],
    definitions: &[(String, String)],
    visiting: &mut Vec<String>,
) -> Option<Vec<String>> {
    let text = conjunct.trim();
    if starts_with_negation(text) {
        return None;
    }
    let Some(rest) = text.strip_prefix("$program").and_then(|rest| {
        if rest.chars().next().is_some_and(is_identifier_continue) {
            None
        } else {
            rest.trim_start().strip_prefix("<:")
        }
    }) else {
        return node_regex_any(text, bound);
    };
    let rest = rest.trim_start();
    if !word_at_start(rest, "contains") {
        return None;
    }
    contained_any(
        rest.get("contains".len()..).unwrap_or(""),
        definitions,
        visiting,
    )
}

fn node_regex_any(text: &str, bound: &[String]) -> Option<Vec<String>> {
    let rest = text.trim().strip_prefix('$')?;
    let chars: Vec<char> = rest.chars().collect();
    let (name, next) = read_identifier(&chars, 0)?;
    let variable = format!("${name}");
    if !bound.iter().any(|known| known == &variable) {
        return None;
    }
    let rest: String = chars.get(next..).unwrap_or(&[]).iter().collect();
    let rest = rest.trim_start().strip_prefix("<:")?.trim_start();
    if word_at_start(rest, "not") {
        return None;
    }
    let RawRegex::Literal(pattern) = raw_regex_literal(rest) else {
        return None;
    };
    let runs = regex_literals(&pattern);
    (!runs.is_empty()).then_some(runs)
}

fn snippet_any(text: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = text.chars().collect();
    let Some(('`', start)) = string_start(&chars, 0) else {
        return None;
    };
    let end = quoted_end(&chars, start, '`')?;
    let inner: String = chars
        .get(start + 1..end.saturating_sub(1))?
        .iter()
        .collect();
    let runs = snippet_runs(&inner);
    (!runs.is_empty()).then_some(runs)
}

fn snippet_runs(snippet: &str) -> Vec<String> {
    // An AST snippet matches a node, not the node's layout: whitespace, quotes
    // and punctuation may differ in any file it matches, and a metavariable
    // stands for text the rule never states, including its own name. Only a
    // whole identifier token outside a metavariable is required text.
    let chars: Vec<char> = snippet.chars().collect();
    let mut runs: Vec<String> = Vec::new();
    let mut run = String::new();
    let mut index = 0_usize;
    while index < chars.len() {
        if let Some((_, next)) = metavariable_at(&chars, index) {
            push_run(&mut run, &mut runs);
            index = next;
            continue;
        }
        match chars.get(index) {
            // `$...rest` binds a spread, so the name after the dots is the
            // metavariable's, not text any file must contain.
            Some('$') if chars.get(index + 1..index + 4) == Some(&['.', '.', '.'][..]) => {
                push_run(&mut run, &mut runs);
                match read_identifier(&chars, index + 4) {
                    Some((_, next)) => index = next,
                    None => index += 1,
                }
                continue;
            }
            // An escape stands for text the snippet does not spell out, and how
            // it decodes belongs to the target language: nothing here is text a
            // matching file must contain.
            Some('\\') => return Vec::new(),
            Some(character) if *character == '_' || character.is_ascii_alphanumeric() => {
                run.push(*character);
            }
            Some(_) => push_run(&mut run, &mut runs),
            None => break,
        }
        index += 1;
    }
    push_run(&mut run, &mut runs);
    runs.retain(|run| run.chars().count() >= MIN_LITERAL);
    runs
}

fn as_prefix(text: &str) -> Option<(&str, &str)> {
    let mut depth = 0_usize;
    let mut byte = 0_usize;
    for ch in text.chars() {
        if ch.is_whitespace() && depth == 0 {
            let rest = text.get(byte..)?;
            let mut tokens = rest.split_whitespace();
            if tokens.next() == Some("as")
                && tokens.next().is_some_and(|name| name.starts_with('$'))
            {
                return Some((text.get(..byte)?.trim_end(), rest));
            }
        }
        match ch {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        byte += ch.len_utf8();
    }
    None
}

fn or_and_parts(text: &str, keyword: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = text.chars().collect();
    let index = skip_whitespace(&chars, keyword.chars().count());
    if chars.get(index) != Some(&'{') {
        return None;
    }
    let close = matching_delimiter(&chars, index, '{', '}')?;
    let trailing: String = chars.get(close + 1..)?.iter().collect();
    if !trailing.trim().is_empty() {
        return None;
    }
    let inner: String = chars.get(index + 1..close)?.iter().collect();
    split_top_commas(&inner)
}

enum OuterWhere {
    Found(usize),
    Absent,
    Malformed,
}

fn outer_where(chars: &[char]) -> OuterWhere {
    let mut depth = 0_i32;
    let mut index = 0_usize;
    while index < chars.len() {
        if let Some((quote, start)) = string_start(chars, index) {
            let Some(end) = quoted_end(chars, start, quote) else {
                return OuterWhere::Malformed;
            };
            index = end;
            continue;
        }
        match chars.get(index) {
            Some('{' | '(' | '[') => depth += 1,
            Some('}' | ')' | ']') => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return OuterWhere::Malformed;
        }
        if depth == 0 && word_at(chars, index, "where") {
            return OuterWhere::Found(index);
        }
        index += 1;
    }
    OuterWhere::Absent
}

fn split_top_commas(text: &str) -> Option<Vec<String>> {
    let chars: Vec<char> = text.chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut depths = (0_i32, 0_i32, 0_i32);
    let mut start = 0_usize;
    let mut index = 0_usize;
    while index < chars.len() {
        if let Some((quote, string)) = string_start(&chars, index) {
            index = quoted_end(&chars, string, quote)?;
            continue;
        }
        match chars.get(index) {
            Some('{') => depths.0 += 1,
            Some('(') => depths.1 += 1,
            Some('[') => depths.2 += 1,
            Some('}') => depths.0 -= 1,
            Some(')') => depths.1 -= 1,
            Some(']') => depths.2 -= 1,
            Some(',') if depths == (0, 0, 0) => {
                parts.push(chars.get(start..index)?.iter().collect());
                start = index + 1;
            }
            _ => {}
        }
        if depths.0 < 0 || depths.1 < 0 || depths.2 < 0 {
            return None;
        }
        index += 1;
    }
    if depths != (0, 0, 0) {
        return None;
    }
    parts.push(chars.get(start..)?.iter().collect());
    Some(parts)
}

enum RawRegex {
    Literal(String),
    Malformed,
    NotLiteral,
}

fn raw_regex_literal(rest: &str) -> RawRegex {
    let mut chars = rest.chars();
    if chars.next() != Some('r') || chars.next() != Some('"') {
        return RawRegex::NotLiteral;
    }
    let mut pattern = String::new();
    loop {
        match chars.next() {
            None => return RawRegex::Malformed,
            Some('"') => return RawRegex::Literal(pattern),
            Some('\\') => match chars.next() {
                None => return RawRegex::Malformed,
                Some('"') => pattern.push('"'),
                Some(escaped) => {
                    pattern.push('\\');
                    pattern.push(escaped);
                }
            },
            Some(other) => pattern.push(other),
        }
    }
}

fn matching_delimiter(chars: &[char], open: usize, opening: char, closing: char) -> Option<usize> {
    let mut depth = 0_i32;
    let mut index = open;
    while index < chars.len() {
        if let Some((quote, start)) = string_start(chars, index) {
            index = quoted_end(chars, start, quote)?;
            continue;
        }
        match chars.get(index) {
            Some(character) if *character == opening => depth += 1,
            Some(character) if *character == closing => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

fn string_start(chars: &[char], index: usize) -> Option<(char, usize)> {
    match chars.get(index) {
        Some(character @ ('"' | '`')) => Some((*character, index)),
        Some('r')
            if chars.get(index + 1) == Some(&'"')
                && !is_identifier_at(chars, index.wrapping_sub(1)) =>
        {
            Some(('"', index + 1))
        }
        _ => None,
    }
}

fn quoted_end(chars: &[char], start: usize, quote: char) -> Option<usize> {
    let mut index = start + 1;
    while index < chars.len() {
        match chars.get(index) {
            Some('\\') => index += 2,
            Some(character) if *character == quote => return Some(index + 1),
            _ => index += 1,
        }
    }
    None
}

fn word_at(chars: &[char], index: usize, word: &str) -> bool {
    let word_chars: Vec<char> = word.chars().collect();
    if index > 0 && is_identifier_at(chars, index - 1) {
        return false;
    }
    for (offset, expected) in word_chars.iter().enumerate() {
        if chars.get(index + offset) != Some(expected) {
            return false;
        }
    }
    let after = index + word_chars.len();
    !is_identifier_at(chars, after)
}

fn word_at_start(text: &str, word: &str) -> bool {
    let chars: Vec<char> = text.trim_start().chars().collect();
    word_at(&chars, 0, word)
}

fn read_identifier(chars: &[char], start: usize) -> Option<(String, usize)> {
    if !chars.get(start).is_some_and(|c| is_identifier_start(*c)) {
        return None;
    }
    let mut index = start;
    while chars.get(index).is_some_and(|c| is_identifier_continue(*c)) {
        index += 1;
    }
    Some((chars.get(start..index)?.iter().collect(), index))
}

fn skip_whitespace(chars: &[char], mut index: usize) -> usize {
    while chars.get(index).is_some_and(|c| c.is_whitespace()) {
        index += 1;
    }
    index
}

fn is_identifier_at(chars: &[char], index: usize) -> bool {
    chars.get(index).is_some_and(|c| is_identifier_continue(*c))
}

fn is_identifier_start(character: char) -> bool {
    character.is_ascii_alphabetic() || character == '_'
}

fn is_identifier_continue(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

#[cfg(test)]
mod filename_path_tests {
    use super::filename_path_branches;
    use super::regex_literals;
    use super::text_any_literals;

    fn branches(body: &str) -> Vec<Vec<String>> {
        filename_path_branches(body)
            .iter()
            .map(|branch| {
                branch
                    .iter()
                    .map(|regex| regex.as_str().to_owned())
                    .collect()
            })
            .collect()
    }

    #[test]
    fn definition_call_supplies_the_required_regex() {
        let body = "language js\n\
            pattern target_file() { $filename where { $filename <: r\"apps/workers/[^/]+/src/.*\\.tsx?\", $filename <: not r\"skip\" } }\n\
            or { a() as $a where { $filename <: target_file() }, b() as $b where { $filename <: target_file() } }";
        assert_eq!(
            branches(body),
            vec![
                vec!["apps/workers/[^/]+/src/.*\\.tsx?".to_owned()],
                vec!["apps/workers/[^/]+/src/.*\\.tsx?".to_owned()]
            ]
        );
    }

    #[test]
    fn direct_filename_regex_is_required() {
        let body = "x() where { $filename <: r\"foo/.*\", $other <: not r\"bar\" }";
        assert_eq!(branches(body), vec![vec!["foo/.*".to_owned()]]);
    }

    #[test]
    fn or_branches_keep_separate_requirements() {
        let body = "or { a() where { $filename <: r\"a/\" }, b() where { $filename <: r\"b/\" } }";
        assert_eq!(
            branches(body),
            vec![vec!["a/".to_owned()], vec!["b/".to_owned()]]
        );
    }

    #[test]
    fn multifile_and_unconstrained_bodies_have_no_requirement() {
        assert_eq!(
            branches("multifile { file($name, $body) where { $name <: r\"x\" } }"),
            Vec::<Vec<String>>::new()
        );
        assert_eq!(
            branches("a() where { $other <: r\"x\" }"),
            Vec::<Vec<String>>::new()
        );
        assert_eq!(
            branches("a() where { $filename <: r\"unterminated }"),
            Vec::<Vec<String>>::new()
        );
    }

    #[test]
    fn definition_or_intersects_to_common_regexes() {
        let body = "pattern both() { or { $filename where { $filename <: r\"common\", $filename <: r\"one\" }, $filename where { $filename <: r\"common\", $filename <: r\"two\" } } }\n\
            x() where { $filename <: both() }";
        assert_eq!(branches(body), vec![vec!["common".to_owned()]]);
    }

    #[test]
    fn multifile_parts_carry_per_part_name_regexes() {
        use super::multifile_required_parts;
        let body = "language json\nmultifile {\n  bubble($dir) file($name, $body) where { $name <: r\"(.*/)tsconfig\\.json\"($dir), $body <: contains `\"x\"` },\n  bubble($dir) file($name, $body) where { $name <: r\"(.*/)package\\.json\"($d), $body <: contains `\"y\"` }\n}";
        let parts: Vec<Vec<String>> = multifile_required_parts(body)
            .iter()
            .map(|part| part.iter().map(|regex| regex.as_str().to_owned()).collect())
            .collect();
        assert_eq!(
            parts,
            vec![
                vec!["(.*/)tsconfig\\.json".to_owned()],
                vec!["(.*/)package\\.json".to_owned()]
            ]
        );
    }

    #[test]
    fn multifile_negated_part_has_no_requirement() {
        use super::multifile_required_parts;
        let body = "language json\nmultifile { file($name, $body) where { $name <: r\"a\\.json\" }, not file($name, $body) where { $name <: r\"b\\.json\" } }";
        let parts: Vec<Vec<String>> = multifile_required_parts(body)
            .iter()
            .map(|part| part.iter().map(|regex| regex.as_str().to_owned()).collect())
            .collect();
        assert_eq!(parts, vec![vec!["a\\.json".to_owned()], Vec::new()]);
    }

    #[test]
    fn or_branches_contribute_any_one_literal() {
        let body = "language json\n\nor {\n  `allowImportingTsExtensions`,\n  `rewriteRelativeImportExtensions`\n} as $option where {\n  $option <: within `compilerOptions`\n}\n";
        assert_eq!(
            text_any_literals(body),
            vec![
                "allowImportingTsExtensions".to_owned(),
                "rewriteRelativeImportExtensions".to_owned()
            ]
        );
    }

    #[test]
    fn a_snippet_requires_only_whole_identifier_tokens() {
        let body = "language json\n\nor {\n  `\"allowImportingTsExtensions\": true`,\n  `\"rewriteRelativeImportExtensions\": true`\n} as $option where {\n  $option <: within `\"compilerOptions\": $_`\n}\n";
        assert_eq!(
            text_any_literals(body),
            vec![
                "allowImportingTsExtensions".to_owned(),
                "rewriteRelativeImportExtensions".to_owned()
            ]
        );
    }

    #[test]
    fn a_negated_snippet_binds_no_metavariable() {
        let body =
            "x() where { $program <: not contains `debug($level)`, $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
        let positive =
            "x() where { $program <: contains `debug($level)`, $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(positive), vec!["verbose_mode".to_owned()]);
    }

    #[test]
    fn a_file_name_binding_is_never_body_text() {
        use super::text_literals;
        assert_eq!(
            text_literals("file(name=$n, body=$b) where { $n <: r\"apps/workers/.*\" }"),
            Vec::<String>::new()
        );
        assert_eq!(
            text_literals("file(name=$n, body=$b) where { $b <: r\"apps/workers/\" }"),
            vec!["apps/workers/".to_owned()]
        );
    }

    #[test]
    fn a_parameterised_definition_derives_nothing() {
        use super::text_literals;
        let body = "pattern check($filename) { $filename where { $filename <: r\"apps/workers/.*\" } }\n$other <: check($other)";
        assert_eq!(text_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_metavariable_name_is_never_required_text() {
        let body = "x() where { $program <: contains `import * as $namespace from $source` }";
        let any = text_any_literals(body);
        assert!(
            !any.iter()
                .any(|literal| literal == "namespace" || literal == "source"),
            "{any:?}"
        );
        assert!(any.contains(&"import".to_owned()), "{any:?}");
    }

    #[test]
    fn a_filename_snippet_binds_no_metavariable() {
        let body = "x() where { $filename <: contains `dirName($captured)`, $captured <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_single_quoted_operand_does_not_end_a_negation() {
        let body = "a() where { not contains import_statement(source='foo') where { $x <: `debug($level)` }, $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_leading_bracket_inside_a_class_derives_nothing() {
        use super::regex_literals;
        assert_eq!(regex_literals("[]abcdefg]"), Vec::<String>::new());
        assert_eq!(regex_literals("[^]abcdefg]"), Vec::<String>::new());
    }

    #[test]
    fn a_negated_pattern_with_a_where_clause_derives_nothing() {
        use super::text_literals;
        assert_eq!(
            branches("not foo() where { $filename <: r\"apps/workers/.*\" }"),
            Vec::<Vec<String>>::new()
        );
        assert_eq!(
            text_literals("not foo() where { $program <: r\"secret_token\" }"),
            Vec::<String>::new()
        );
        assert_eq!(
            text_any_literals("not foo() where { $program <: r\"secret_token\" }"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_wrapped_multifile_block_yields_no_parts() {
        use super::multifile_required_parts;
        let wrapped = "or { multifile { file($name, $body) where { $name <: r\"tsconfig\\.json\" } }, multifile { file($name, $body) where { $name <: r\"package\\.json\" } } }";
        assert!(multifile_required_parts(wrapped).is_empty());
        let negated =
            "not multifile { file($name, $body) where { $name <: r\"tsconfig\\.json\" } }";
        assert!(multifile_required_parts(negated).is_empty());
    }

    #[test]
    fn a_field_binding_under_a_path_subject_is_not_body_text() {
        let body = "x() where { $filename <: some_pattern(path=$p), $p <: r\"apps/workers/\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_nested_character_class_derives_nothing() {
        use super::regex_literals;
        assert_eq!(regex_literals("[[:alpha:]]abcdef"), Vec::<String>::new());
    }

    #[test]
    fn an_escaped_quote_does_not_end_a_negation() {
        let body = "a() where { not contains call('it\\'s', `debug($level)`), $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn comments_and_parentheses_do_not_hide_a_negation() {
        use super::text_literals;
        assert_eq!(
            text_any_literals("// guard\nnot foo() where { $program <: r\"secret_token\" }"),
            Vec::<String>::new()
        );
        assert_eq!(
            text_literals("/* guard */ not foo() where { $program <: r\"secret_token\" }"),
            Vec::<String>::new()
        );
        assert_eq!(
            text_any_literals("(not foo()) where { $program <: r\"secret_token\" }"),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_differently_named_file_parameter_is_still_a_path() {
        let body = "file($path, $body) where { $path <: contains `dirName($captured)`, $captured <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn an_alternative_branch_binds_no_metavariable() {
        let body = "x() where { $program <: contains or { `debug($level)`, `trace($other)` }, $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn an_as_binding_inside_a_snippet_is_not_body_text() {
        let body =
            "x() where { $program <: contains `debug($x) as $level`, $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_comment_inside_a_negation_does_not_end_it() {
        let line = "x() where { $program <: not // skip debug, for now\n contains `debug($level)`, $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(line), Vec::<String>::new());
        let block = "x() where { $program <: not /* don't, skip */ contains `debug($level)`, $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(block), Vec::<String>::new());
    }

    #[test]
    fn a_comment_before_a_path_subject_still_marks_it() {
        let body = "x() where { // the path\n $filename <: contains `dirName($captured)`, $captured <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_named_file_parameter_is_still_a_path() {
        let body = "file(name = $path, body = $body) where { $path <: contains `dirName($captured)`, $captured <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn an_any_branch_binds_no_metavariable() {
        let body = "x() where { $program <: contains any { `debug($level)`, `trace($other)` }, $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_concatenated_metavariable_is_not_body_text() {
        let body = "x() where { $program <: contains `debug($level)`, $level += \"_mode\", $level <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_spread_metavariable_and_an_escape_are_not_required_text() {
        let spread = "x() where { $program <: contains `$firstArg, $...restArgs` }";
        assert_eq!(text_any_literals(spread), Vec::<String>::new());
        let escaped = "x() where { $program <: contains `foo\\nbarbazqux` }";
        assert_eq!(text_any_literals(escaped), Vec::<String>::new());
    }

    #[test]
    fn a_parenthesised_path_subject_still_marks_its_captures() {
        let body = "x() where { ($filename <: contains `dirName($captured)`, $captured <: r\"verbose_mode\") }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_named_path_parameter_after_the_body_is_still_a_path() {
        let body = "multifile { file(body = $body, name = $path) where { $path <: contains `dirName($captured)`, $captured <: r\"verbose_mode\" } }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_comma_inside_a_string_does_not_end_the_subject_scan() {
        let body = "x() where { $filename <: r\"a,b\" + `dirName($captured)`, $captured <: r\"verbose_mode\" }";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn a_mid_pattern_anchor_does_not_fuse_a_literal() {
        use super::regex_literals;
        assert_eq!(
            regex_literals("abcdef$ghijkl"),
            vec!["abcdef".to_owned(), "ghijkl".to_owned()]
        );
        assert_eq!(
            regex_literals("abcdef^ghijkl"),
            vec!["abcdef".to_owned(), "ghijkl".to_owned()]
        );
    }

    #[test]
    fn conjunctions_union_what_each_side_guarantees() {
        let body = "language js\n\nor {\n  `alphaToken`,\n  `betaToken`\n} where {\n  $program <: contains `gammaToken`\n}\n";
        let any = text_any_literals(body);
        assert!(any.contains(&"alphaToken".to_owned()));
        assert!(any.contains(&"betaToken".to_owned()));
        assert!(any.contains(&"gammaToken".to_owned()));
    }

    #[test]
    fn an_unconstrained_or_branch_removes_the_guarantee() {
        let body = "language js\n\nor {\n  `const a = 1;`,\n  $x <: r\"export default\"\n}\n";
        assert_eq!(text_any_literals(body), Vec::<String>::new());
    }

    #[test]
    fn definition_calls_carry_their_literals_into_the_any_set() {
        let body = "language js\n\npattern entry() {\n  or {\n    `import { WorkerEntrypoint }`,\n    `import * as cf`\n  }\n}\n\ncontains entry()\n";
        let any = text_any_literals(body);
        assert!(
            any.iter()
                .any(|literal| literal.contains("WorkerEntrypoint"))
        );
    }

    #[test]
    fn a_parameterised_rule_derives_no_literal_but_its_plain_shape_does() {
        let parameterised = "language js\n\npattern entry_base($base) {\n  import_statement(source=$source) where {\n    $source <: r\"[\'\\\"]cloudflare:workers[\'\\\"]\"\n  }\n}\n\ncontains entry_base($x)\n";
        assert_eq!(text_any_literals(parameterised), Vec::<String>::new());
        let plain = "language js\n\npattern entry() {\n  import_statement(source=$source) where {\n    $source <: r\"[\'\\\"]cloudflare:workers[\'\\\"]\"\n  }\n}\n\ncontains entry()\n";
        assert_eq!(
            text_any_literals(plain),
            vec!["cloudflare:workers".to_owned()]
        );
    }

    #[test]
    fn a_literal_missing_from_one_or_branch_is_not_required() {
        use super::text_literals;
        let body = "or { a() where { $program <: contains both() }, b() where { $other <: r\"zzzzzzzz\" } }\npattern both() { import_statement(source=$source) where { $source <: r\"myliteral\" } }";
        assert_eq!(text_literals(body), Vec::<String>::new());
    }

    #[test]
    fn negated_and_alternation_regexes_require_nothing() {
        use super::text_literals;
        let body = "a() where { $program <: not contains r\"cloudflare:workers\" }";
        assert_eq!(text_literals(body), Vec::<String>::new());
        let body = "a() where { $program <: contains r\"alpha|beta\" }";
        assert_eq!(text_literals(body), Vec::<String>::new());
    }

    #[test]
    fn letter_escapes_derive_no_literal() {
        for pattern in ["\\x41bcdefgh", "\\u0041bcdefgh", "\\pLbcdefg", "\\nbcdefgh"] {
            assert_eq!(regex_literals(pattern), Vec::<String>::new(), "{pattern}");
        }
    }

    #[test]
    fn regex_literals_skip_classes_and_drop_optional_tails() {
        use super::regex_literals;
        assert_eq!(
            regex_literals("['\\\"]cloudflare:workers['\\\"]"),
            vec!["cloudflare:workers".to_owned()]
        );
        assert_eq!(
            regex_literals("prefix[a-z]suffix"),
            vec!["prefix".to_owned(), "suffix".to_owned()]
        );
        assert_eq!(regex_literals("ab?cdefg"), Vec::<String>::new());
        assert_eq!(
            regex_literals("[a\\]]required"),
            vec!["required".to_owned()]
        );
    }
}
