use crate::engine::{InputFile, TargetLanguage};
use crate::error::GritlintError;
use globset::GlobSet;
use grit_util::Language as _;
use regex::Regex;
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportReason {
    UnknownRule,
    PathOnly,
    Multifile,
    Language,
    Construct,
    Rewrite,
    Library,
}

impl ExportReason {
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::UnknownRule => "export-unknown-rule",
            Self::PathOnly => "export-path-only",
            Self::Multifile => "export-multifile",
            Self::Language => "export-language",
            Self::Construct => "export-construct",
            Self::Rewrite => "export-rewrite",
            Self::Library => "export-library",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportRefusal {
    rule: String,
    reason: ExportReason,
    detail: String,
    next_action: &'static str,
}

impl ExportRefusal {
    #[must_use]
    pub fn new(
        rule: String,
        reason: ExportReason,
        detail: String,
        next_action: &'static str,
    ) -> Self {
        Self {
            rule,
            reason,
            detail,
            next_action,
        }
    }

    #[must_use]
    pub fn reason(&self) -> ExportReason {
        self.reason
    }

    #[must_use]
    pub fn next_action(&self) -> &'static str {
        self.next_action
    }
}

impl fmt::Display for ExportRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}: {}: {} Next action: {}",
            self.rule,
            self.reason.code(),
            self.detail,
            self.next_action
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NonEmpty<T> {
    head: T,
    tail: Vec<T>,
}

impl<T> NonEmpty<T> {
    #[must_use]
    pub fn new(items: Vec<T>) -> Option<Self> {
        let mut items = items.into_iter();
        let head = items.next()?;
        Some(Self {
            head,
            tail: items.collect(),
        })
    }

    #[must_use]
    pub fn from_head(head: T, tail: Vec<T>) -> Self {
        Self { head, tail }
    }

    #[must_use]
    pub fn first(&self) -> &T {
        &self.head
    }

    pub fn iter(&self) -> impl Iterator<Item = &T> {
        std::iter::once(&self.head).chain(self.tail.iter())
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.tail.len() + 1
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackName(String);

impl PackName {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PackName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ParamName(String);

impl ParamName {
    pub fn new(name: &str) -> Result<Self, ParamNameRefusal> {
        let mut characters = name.chars();
        let first = characters.next().ok_or(ParamNameRefusal::Empty)?;
        let rest_ok = characters.all(|character| character.is_alphanumeric() || character == '_');
        if (first.is_alphabetic() || first == '_') && rest_ok {
            Ok(Self(name.to_owned()))
        } else {
            Err(ParamNameRefusal::NotAnIdentifier)
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamNameRefusal {
    Empty,
    NotAnIdentifier,
}

impl fmt::Display for ParamNameRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Empty => "the name is empty",
            Self::NotAnIdentifier => "the name is not a GritQL identifier",
        };
        formatter.write_str(message)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuleName(String);

impl RuleName {
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self(name.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RuleName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RuleNamespace {
    Pack(PackName),
    Local,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleKind {
    SingleFile,
    MultiFile,
    /// Judges every selected path by its name alone; never reads or parses a file.
    Paths,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RuleId {
    namespace: RuleNamespace,
    name: RuleName,
}

impl RuleId {
    #[must_use]
    pub fn in_pack(pack: PackName, name: RuleName) -> Self {
        Self {
            namespace: RuleNamespace::Pack(pack),
            name,
        }
    }

    #[must_use]
    pub fn local(name: RuleName) -> Self {
        Self {
            namespace: RuleNamespace::Local,
            name,
        }
    }

    #[must_use]
    pub fn name(&self) -> &RuleName {
        &self.name
    }

    #[must_use]
    pub fn namespace(&self) -> &RuleNamespace {
        &self.namespace
    }

    #[must_use]
    pub fn scope(&self) -> &str {
        match &self.namespace {
            RuleNamespace::Pack(pack) => pack.as_str(),
            RuleNamespace::Local => "local",
        }
    }

    #[must_use]
    pub fn as_string(&self) -> String {
        match &self.namespace {
            RuleNamespace::Pack(pack) => format!("{pack}/{}", self.name),
            RuleNamespace::Local => format!("local/{}", self.name),
        }
    }
}

impl fmt::Display for RuleId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.as_string())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RelPath(String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelPathRefusal {
    Empty,
    Absolute,
    ParentSegment,
}

impl fmt::Display for RelPathRefusal {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Empty => "the path is empty",
            Self::Absolute => "the path is absolute",
            Self::ParentSegment => "the path contains a `..` segment",
        };
        formatter.write_str(message)
    }
}

impl RelPath {
    pub fn new(raw: &str) -> Result<Self, RelPathRefusal> {
        let normalized = raw.replace('\\', "/");
        let trimmed = normalized.strip_prefix("./").unwrap_or(&normalized);
        if trimmed.is_empty() {
            return Err(RelPathRefusal::Empty);
        }
        if trimmed.starts_with('/') {
            return Err(RelPathRefusal::Absolute);
        }
        if trimmed.split('/').any(|segment| segment == "..") {
            return Err(RelPathRefusal::ParentSegment);
        }
        Ok(Self(trimmed.to_owned()))
    }

    pub fn from_root(root: &Path, path: &Path) -> Result<Self, RelPathRefusal> {
        let relative = path
            .strip_prefix(root)
            .map_err(|_| RelPathRefusal::Absolute)?;
        Self::new(&relative.to_string_lossy().replace('\\', "/"))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn parent(&self) -> Option<Self> {
        self.0
            .rsplit_once('/')
            .and_then(|(directory, _)| Self::new(directory).ok())
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ReasonCode(String);

impl ReasonCode {
    #[must_use]
    pub fn new(raw: &str) -> Option<Self> {
        let mut segments = raw.split('-');
        let first = segments.next()?;
        let first_ok = first.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            && first
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
        let rest_ok = segments.all(|segment| {
            !segment.is_empty()
                && segment
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        });
        (first_ok && rest_ok).then(|| Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ReasonCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Guidance {
    reason_code: ReasonCode,
    next_action: String,
}

impl Guidance {
    #[must_use]
    pub fn new(reason_code: ReasonCode, next_action: String) -> Self {
        Self {
            reason_code,
            next_action,
        }
    }

    #[must_use]
    pub fn reason_code(&self) -> &ReasonCode {
        &self.reason_code
    }

    #[must_use]
    pub fn next_action(&self) -> &str {
        &self.next_action
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub line: u32,
    pub column: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

impl From<&crate::engine::MatchRange> for Range {
    fn from(range: &crate::engine::MatchRange) -> Self {
        Self {
            start: Position {
                line: range.start_line,
                column: range.start_column,
            },
            end: Position {
                line: range.end_line,
                column: range.end_column,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Location {
    path: RelPath,
    range: Option<Range>,
}

impl Location {
    #[must_use]
    pub fn new(path: RelPath, range: Option<Range>) -> Self {
        Self { path, range }
    }

    #[must_use]
    pub fn path(&self) -> &RelPath {
        &self.path
    }

    #[must_use]
    pub fn range(&self) -> Option<&Range> {
        self.range.as_ref()
    }
}

impl fmt::Display for Location {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.range {
            None => write!(formatter, "{}", self.path),
            Some(range) => write!(
                formatter,
                "{}:{}:{}",
                self.path, range.start.line, range.start.column
            ),
        }
    }
}

const UNPARSED_KEY: &str = "unparsed";

#[derive(Debug, Clone)]
pub struct Language {
    engine: TargetLanguage,
    key: &'static str,
}

impl Language {
    #[must_use]
    pub fn from_extension(extension: &str) -> Option<Self> {
        TargetLanguage::from_extension(extension).map(Self::of)
    }

    #[must_use]
    pub fn of_body(body: &str) -> Option<Self> {
        TargetLanguage::get_language(body).map(Self::of)
    }

    /// The language of a file no rule language parses (`.txt`, no extension, a binary).
    /// No rule declares this key, so such a file is never read; it reaches a multifile
    /// rule only as a path, with empty contents, when a `$name <: r"..."` target matches it.
    #[must_use]
    pub fn unparsed() -> Option<Self> {
        TargetLanguage::from_extension("json").map(|engine| Self {
            engine,
            key: UNPARSED_KEY,
        })
    }

    fn of(engine: TargetLanguage) -> Self {
        Self {
            engine,
            key: engine.language_name(),
        }
    }

    #[must_use]
    pub fn key(&self) -> &'static str {
        self.key
    }

    #[must_use]
    pub fn engine(&self) -> TargetLanguage {
        self.engine
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePath(PathBuf);

impl SourcePath {
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self(path)
    }

    #[must_use]
    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleSource {
    path: SourcePath,
    text: String,
}

impl RuleSource {
    #[must_use]
    pub fn new(path: SourcePath, text: String) -> Self {
        Self { path, text }
    }

    #[must_use]
    pub fn path(&self) -> &SourcePath {
        &self.path
    }

    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
}

#[derive(Debug, Clone)]
pub struct ParsedRule {
    id: RuleId,
    name: RuleName,
    message: String,
    body: String,
    path: SourcePath,
    targets: Vec<Regex>,
    path_branches: Vec<Vec<Regex>>,
    multifile_parts: Vec<Vec<Regex>>,
    text_literals: Vec<String>,
    text_any: Vec<String>,
    language: Language,
    params: BTreeMap<ParamName, String>,
    guidance: Arc<Guidance>,
    locate: Option<String>,
    paths: Option<PathPolicy>,
}

impl ParsedRule {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn assemble(
        id: RuleId,
        name: RuleName,
        message: String,
        body: String,
        path: SourcePath,
        language: Language,
        targets: Vec<Regex>,
        path_branches: Vec<Vec<Regex>>,
        multifile_parts: Vec<Vec<Regex>>,
        text_literals: Vec<String>,
        text_any: Vec<String>,
        guidance: Guidance,
        locate: Option<String>,
    ) -> Self {
        Self {
            id,
            name,
            message,
            body,
            path,
            language,
            targets,
            path_branches,
            multifile_parts,
            text_literals,
            text_any,
            params: BTreeMap::new(),
            guidance: Arc::new(guidance),
            locate,
            paths: None,
        }
    }

    #[must_use]
    pub fn id(&self) -> &RuleId {
        &self.id
    }

    #[must_use]
    pub fn name(&self) -> &RuleName {
        &self.name
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    #[must_use]
    pub fn body(&self) -> &str {
        &self.body
    }

    #[must_use]
    pub fn path(&self) -> &SourcePath {
        &self.path
    }

    #[must_use]
    pub fn language(&self) -> &Language {
        &self.language
    }

    #[must_use]
    pub fn targets(&self) -> &[Regex] {
        &self.targets
    }

    #[must_use]
    pub fn path_branches(&self) -> &[Vec<Regex>] {
        &self.path_branches
    }

    #[must_use]
    pub fn multifile_parts(&self) -> &[Vec<Regex>] {
        &self.multifile_parts
    }

    #[must_use]
    pub fn text_literals(&self) -> &[String] {
        &self.text_literals
    }

    #[must_use]
    pub fn text_any(&self) -> &[String] {
        &self.text_any
    }

    #[must_use]
    pub fn guidance(&self) -> &Arc<Guidance> {
        &self.guidance
    }

    #[must_use]
    pub fn locate(&self) -> Option<&str> {
        self.locate.as_deref()
    }

    #[must_use]
    pub fn paths(&self) -> Option<&PathPolicy> {
        self.paths.as_ref()
    }

    #[must_use]
    pub(crate) fn with_paths(mut self, policy: PathPolicy) -> Self {
        self.paths = Some(policy);
        self
    }

    pub(crate) fn with_params(&mut self, params: BTreeMap<ParamName, String>) {
        self.params = params;
    }

    #[must_use]
    pub fn engine_parameters(&self) -> BTreeMap<String, String> {
        self.params
            .iter()
            .map(|(name, value)| (name.as_str().to_owned(), value.clone()))
            .collect()
    }

    #[must_use]
    pub fn library_against(&self, all: &[&Self]) -> Vec<crate::engine::NamedPattern> {
        let scope = self.id.scope();
        all.iter()
            .filter(|other| {
                other.id != self.id && other.id.scope() == scope && other.paths().is_none()
            })
            .map(|other| crate::engine::NamedPattern {
                name: other.name.as_str().to_owned(),
                body: other.body.clone(),
            })
            .collect()
    }
}

/// A path rule's judgement: a path inside `scope` that matches no `allow` pattern is a finding.
/// Every pattern is anchored to the whole relative path, with `/` separators.
#[derive(Debug, Clone)]
pub struct PathPolicy {
    scope: Option<Regex>,
    allow: Vec<Regex>,
}

impl PathPolicy {
    #[must_use]
    pub fn new(scope: Option<Regex>, allow: Vec<Regex>) -> Self {
        Self { scope, allow }
    }

    #[must_use]
    pub fn in_scope(&self, path: &str) -> bool {
        self.scope.as_ref().is_none_or(|scope| scope.is_match(path))
    }

    #[must_use]
    pub fn flags(&self, path: &str) -> bool {
        self.in_scope(path) && !self.allow.iter().any(|allow| allow.is_match(path))
    }
}

#[derive(Debug, Clone)]
pub struct CompiledRule {
    rule: ParsedRule,
    compiled: Option<Arc<crate::engine::Compiled>>,
    locator: Option<Arc<crate::engine::Compiled>>,
}

impl CompiledRule {
    pub(crate) fn compile(rule: &ParsedRule, all: &[&ParsedRule]) -> Result<Self, GritlintError> {
        if rule.paths().is_some() {
            return Ok(Self {
                rule: rule.clone(),
                compiled: None,
                locator: None,
            });
        }
        let mut request = crate::engine::CompileRequest {
            body: rule.body().to_owned(),
            library: rule.library_against(all),
            language: rule.language().engine(),
            parameters: rule.engine_parameters(),
        };
        let compile = |request: &crate::engine::CompileRequest, what: &str| {
            crate::engine::compile(request)
                .map(Arc::new)
                .map_err(|error| GritlintError::RuleCompile {
                    id: rule.id().as_string(),
                    path: rule.path().as_path().to_owned(),
                    message: format!("{what}{error}"),
                })
        };
        let compiled = compile(&request, "")?;
        let locator = match rule.locate() {
            Some(locate) => {
                locate.clone_into(&mut request.body);
                Some(compile(&request, "its `locate` pattern: ")?)
            }
            None => None,
        };
        Ok(Self {
            rule: rule.clone(),
            compiled: Some(compiled),
            locator,
        })
    }

    #[must_use]
    pub fn rule(&self) -> &ParsedRule {
        &self.rule
    }

    #[must_use]
    pub fn compiled(&self) -> Option<&crate::engine::Compiled> {
        self.compiled.as_deref()
    }

    #[must_use]
    pub fn kind(&self) -> RuleKind {
        match &self.compiled {
            None => RuleKind::Paths,
            Some(compiled) if compiled.is_multifile() => RuleKind::MultiFile,
            Some(_) => RuleKind::SingleFile,
        }
    }

    #[must_use]
    pub fn locator(&self) -> Option<&crate::engine::Compiled> {
        self.locator.as_deref()
    }
}

#[derive(Debug, Clone)]
pub struct SelectedFile {
    language: Language,
    path: RelPath,
}

impl SelectedFile {
    #[must_use]
    pub fn new(language: Language, path: RelPath) -> Self {
        Self { language, path }
    }

    #[must_use]
    pub fn language(&self) -> &Language {
        &self.language
    }

    #[must_use]
    pub fn path(&self) -> &RelPath {
        &self.path
    }
}

#[derive(Debug, Clone)]
pub struct Sources(BTreeMap<RelPath, String>);

impl Sources {
    #[must_use]
    pub fn text(&self, path: &RelPath) -> Option<&str> {
        self.0.get(path).map(String::as_str)
    }

    #[must_use]
    pub fn overlaid(mut self, texts: impl IntoIterator<Item = (RelPath, String)>) -> Self {
        self.0.extend(texts);
        self
    }
}

impl FromIterator<(RelPath, String)> for Sources {
    fn from_iter<I: IntoIterator<Item = (RelPath, String)>>(entries: I) -> Self {
        Self(entries.into_iter().collect())
    }
}

#[derive(Debug, Clone)]
pub struct SelectedFiles {
    by_language: BTreeMap<&'static str, NonEmpty<SelectedFile>>,
}

impl SelectedFiles {
    pub fn new(files: Vec<SelectedFile>, root: &Path) -> Result<Self, GritlintError> {
        let grouped = files.into_iter().fold(
            BTreeMap::<&'static str, Vec<SelectedFile>>::new(),
            |mut map, file| {
                map.entry(file.language.key()).or_default().push(file);
                map
            },
        );
        let by_language = grouped
            .into_iter()
            .filter_map(|(key, files)| NonEmpty::new(files).map(|files| (key, files)))
            .collect::<BTreeMap<_, _>>();
        if by_language.is_empty() {
            return Err(GritlintError::NoFilesSelected {
                root: root.to_owned(),
            });
        }
        Ok(Self { by_language })
    }

    pub fn batch(&self, language_key: &str) -> impl Iterator<Item = &SelectedFile> {
        self.by_language
            .get(language_key)
            .into_iter()
            .flat_map(NonEmpty::iter)
    }

    #[must_use]
    pub fn total(&self) -> usize {
        self.by_language.values().map(NonEmpty::len).sum()
    }

    pub fn all(&self) -> impl Iterator<Item = &SelectedFile> {
        self.by_language.values().flat_map(NonEmpty::iter)
    }

    pub fn language_keys(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.by_language.keys().copied()
    }
}

#[derive(Debug, Clone)]
pub struct IgnoreGlobs(GlobSet);

impl IgnoreGlobs {
    #[must_use]
    pub fn new(globs: GlobSet) -> Self {
        Self(globs)
    }

    #[must_use]
    pub fn matches(&self, relative: &str) -> bool {
        self.0.is_match(relative)
    }
}

#[derive(Debug, Clone)]
pub struct DirectoryBatch {
    pub(crate) directory: Option<RelPath>,
    pub(crate) files: Vec<SelectedFile>,
}

impl DirectoryBatch {
    #[must_use]
    pub fn directory(&self) -> Option<&RelPath> {
        self.directory.as_ref()
    }

    #[must_use]
    pub fn files(&self) -> &[SelectedFile] {
        &self.files
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Evaluation {
    SingleFile { batch: Vec<SelectedFile> },
    Paths { files: Vec<SelectedFile> },
    MultiFile { directories: Vec<DirectoryBatch> },
}

#[derive(Debug, Clone)]
pub(crate) struct RuleStep {
    pub(crate) rule: CompiledRule,
    pub(crate) evaluation: Evaluation,
}

#[derive(Debug, Clone)]
pub struct ScanPlan {
    pub(crate) steps: Vec<RuleStep>,
    pub(crate) files_selected: usize,
}

impl ScanPlan {
    #[must_use]
    pub(crate) fn new(steps: Vec<RuleStep>, files_selected: usize) -> Self {
        Self {
            steps,
            files_selected,
        }
    }

    #[must_use]
    pub fn files_selected(&self) -> usize {
        self.files_selected
    }

    #[must_use]
    pub fn rule_count(&self) -> usize {
        self.steps.len()
    }
}

#[derive(Debug, Clone)]
pub struct Execution {
    language: TargetLanguage,
    files: Vec<(InputFile, bool)>,
}

impl Execution {
    #[must_use]
    pub(crate) fn new(language: TargetLanguage, files: Vec<(InputFile, bool)>) -> Self {
        Self { language, files }
    }

    #[must_use]
    pub fn language(&self) -> TargetLanguage {
        self.language
    }

    pub fn files(&self) -> impl Iterator<Item = &InputFile> {
        self.files.iter().map(|(file, _)| file)
    }

    pub fn read(&self) -> impl Iterator<Item = &InputFile> {
        self.files
            .iter()
            .filter(|(_, read)| *read)
            .map(|(file, _)| file)
    }

    pub(crate) fn into_files(self) -> Vec<InputFile> {
        self.files.into_iter().map(|(file, _)| file).collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    rule_id: RuleId,
    location: Location,
    message: String,
    guidance: Arc<Guidance>,
}

impl Finding {
    #[must_use]
    pub fn new(
        rule_id: RuleId,
        location: Location,
        message: String,
        guidance: Arc<Guidance>,
    ) -> Self {
        Self {
            rule_id,
            location,
            message,
            guidance,
        }
    }

    #[must_use]
    pub fn rule_id(&self) -> &RuleId {
        &self.rule_id
    }

    #[must_use]
    pub fn location(&self) -> &Location {
        &self.location
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    #[must_use]
    pub fn guidance(&self) -> &Guidance {
        &self.guidance
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuleCount {
    rule_id: RuleId,
    files: usize,
}

impl RuleCount {
    #[must_use]
    pub fn new(rule_id: RuleId, files: usize) -> Self {
        Self { rule_id, files }
    }

    #[must_use]
    pub fn rule_id(&self) -> &RuleId {
        &self.rule_id
    }

    #[must_use]
    pub fn files(&self) -> usize {
        self.files
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Refused,
    Findings,
    Clean,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    findings: Vec<Finding>,
    counts: Vec<RuleCount>,
    files_selected: usize,
}

impl Outcome {
    #[must_use]
    pub fn new(findings: Vec<Finding>, counts: Vec<RuleCount>, files_selected: usize) -> Self {
        Self {
            findings,
            counts,
            files_selected,
        }
    }

    #[must_use]
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }

    #[must_use]
    pub fn counts(&self) -> &[RuleCount] {
        &self.counts
    }

    #[must_use]
    pub fn files_selected(&self) -> usize {
        self.files_selected
    }

    #[must_use]
    pub fn verdict(&self) -> Verdict {
        if self.findings.is_empty() {
            Verdict::Clean
        } else {
            Verdict::Findings
        }
    }

    #[must_use]
    pub fn zero_file_rules(&self) -> Vec<String> {
        self.counts
            .iter()
            .filter(|count| count.files == 0)
            .map(|count| count.rule_id.as_string())
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CaseKind {
    Bad,
    Good,
}

impl CaseKind {
    #[must_use]
    pub fn directory(self) -> &'static str {
        match self {
            Self::Bad => "bad",
            Self::Good => "good",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CaseResult {
    rule_id: RuleId,
    case: RelPath,
    kind: CaseKind,
    passed: bool,
    detail: String,
}

impl CaseResult {
    #[must_use]
    pub fn new(
        rule_id: RuleId,
        case: RelPath,
        kind: CaseKind,
        passed: bool,
        detail: String,
    ) -> Self {
        Self {
            rule_id,
            case,
            kind,
            passed,
            detail,
        }
    }

    #[must_use]
    pub fn rule_id(&self) -> &RuleId {
        &self.rule_id
    }

    #[must_use]
    pub fn case(&self) -> &RelPath {
        &self.case
    }

    #[must_use]
    pub fn kind(&self) -> CaseKind {
        self.kind
    }

    #[must_use]
    pub fn passed(&self) -> bool {
        self.passed
    }

    #[must_use]
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

#[derive(Debug, Clone)]
pub struct FixtureOutcome {
    results: Vec<CaseResult>,
}

impl FixtureOutcome {
    #[must_use]
    pub fn new(results: Vec<CaseResult>) -> Self {
        Self { results }
    }

    #[must_use]
    pub fn results(&self) -> &[CaseResult] {
        &self.results
    }

    #[must_use]
    pub fn passed(&self) -> bool {
        self.results.iter().all(CaseResult::passed)
    }

    #[must_use]
    pub fn failures(&self) -> Vec<&CaseResult> {
        self.results
            .iter()
            .filter(|result| !result.passed)
            .collect()
    }

    #[must_use]
    pub fn verdict(&self) -> Verdict {
        if self.passed() {
            Verdict::Clean
        } else {
            Verdict::Findings
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pack {
    name: PackName,
    required_params: Vec<ParamName>,
    sources: Vec<RuleSource>,
}

impl Pack {
    #[must_use]
    pub fn new(name: PackName, required_params: Vec<ParamName>, sources: Vec<RuleSource>) -> Self {
        Self {
            name,
            required_params,
            sources,
        }
    }

    #[must_use]
    pub fn name(&self) -> &PackName {
        &self.name
    }

    #[must_use]
    pub fn required_params(&self) -> &[ParamName] {
        &self.required_params
    }

    #[must_use]
    pub fn sources(&self) -> &[RuleSource] {
        &self.sources
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedFile {
    path: String,
    contents: String,
}

impl EmbeddedFile {
    #[must_use]
    pub fn new(path: String, contents: String) -> Self {
        Self { path, contents }
    }

    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    #[must_use]
    pub fn contents(&self) -> &str {
        &self.contents
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawFile {
    path: PathBuf,
    contents: String,
}

impl RawFile {
    #[must_use]
    pub fn new(path: PathBuf, contents: String) -> Self {
        Self { path, contents }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn contents(&self) -> &str {
        &self.contents
    }
}

#[derive(Debug, Clone)]
pub struct RawTree {
    root: PathBuf,
    files: Vec<RawFile>,
    directories: Vec<PathBuf>,
}

impl RawTree {
    #[must_use]
    pub fn new(root: PathBuf, files: Vec<RawFile>, directories: Vec<PathBuf>) -> Self {
        Self {
            root,
            files,
            directories,
        }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn files(&self) -> &[RawFile] {
        &self.files
    }

    #[must_use]
    pub fn directories(&self) -> &[PathBuf] {
        &self.directories
    }

    #[must_use]
    pub fn file(&self, path: &Path) -> Option<&RawFile> {
        self.files.iter().find(|file| file.path == path)
    }

    #[must_use]
    pub fn has_file(&self, path: &Path) -> bool {
        self.file(path).is_some()
    }
}

#[derive(Debug, Clone)]
pub struct FixtureCase {
    pub(crate) kind: CaseKind,
    pub(crate) directory: PathBuf,
    pub(crate) files: SelectedFiles,
    pub(crate) sources: Sources,
    pub(crate) params: BTreeMap<ParamName, String>,
    pub(crate) expected_locations: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct FixtureRule {
    pub(crate) rule: ParsedRule,
    pub(crate) fixture_directory: PathBuf,
    pub(crate) bad: Vec<FixtureCase>,
    pub(crate) good: Vec<FixtureCase>,
}

#[derive(Debug, Clone)]
pub struct FixtureUnit {
    pub(crate) base: PathBuf,
    pub(crate) rules: Vec<FixtureRule>,
}

#[derive(Debug, Clone)]
pub struct FixtureLayout {
    pub(crate) units: Vec<FixtureUnit>,
}

impl FixtureLayout {
    #[must_use]
    pub(crate) fn new(units: Vec<FixtureUnit>) -> Self {
        Self { units }
    }
}
