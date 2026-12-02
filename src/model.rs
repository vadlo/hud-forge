//! HUD project model: loads a TF2 `custom/` HUD folder, resolves `#base`
//! includes and merges overrides the same way the game does (later blocks win).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result};
use walkdir::WalkDir;

use crate::vdf::{Block, Document, Item};

pub type ControlPath = Vec<String>;

#[derive(Debug, Clone, Default)]
pub struct Scenario {
    pub minmode: bool,
    pub conditions: BTreeSet<String>,
}

impl Scenario {
    pub fn is_active(&self, condition: &str) -> bool {
        let name = condition.to_ascii_lowercase();
        if name == "if_minmode" || name == "minmode" {
            return self.minmode;
        }
        self.conditions.contains(&name)
    }
}

#[derive(Debug, Clone)]
pub struct SourceDoc {
    pub doc: Document,
    pub text: String,
    pub control_count: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FileEntry {
    pub path: PathBuf,
    pub rel: String,
    pub controls: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Prop {
    pub key: String,
    pub value: String,
    pub src: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Condition {
    pub name: String,
    pub props: BTreeMap<String, Prop>,
    pub conditions: Vec<Condition>,
}

#[derive(Debug, Clone)]
pub struct Control {
    pub path: ControlPath,
    pub name: String,
    pub control_name: String,
    pub props: BTreeMap<String, Prop>,
    pub conditions: Vec<Condition>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub depth: usize,
    pub order: usize,
}

impl Control {
    pub fn prop(&self, key: &str) -> Option<&str> {
        self.props
            .get(&key.to_ascii_lowercase())
            .map(|prop| prop.value.as_str())
    }

    pub fn source_of(&self, key: &str) -> Option<&Path> {
        self.props
            .get(&key.to_ascii_lowercase())
            .map(|prop| prop.src.as_path())
    }

    pub fn effective(&self, scenario: &Scenario) -> BTreeMap<String, String> {
        let mut values = BTreeMap::new();
        for (key, prop) in &self.props {
            values.insert(key.clone(), prop.value.clone());
            if scenario.minmode {
                if let Some(base) = key.strip_suffix("_minmode") {
                    values.insert(base.to_string(), prop.value.clone());
                }
            }
        }
        for condition in &self.conditions {
            if scenario.is_active(&condition.name) {
                apply_condition(condition, &mut values, scenario);
            }
        }
        values
    }

    pub fn effective_prop(&self, scenario: &Scenario, key: &str) -> Option<String> {
        self.effective(scenario)
            .get(&key.to_ascii_lowercase())
            .cloned()
    }
}

fn apply_condition(
    condition: &Condition,
    values: &mut BTreeMap<String, String>,
    scenario: &Scenario,
) {
    for (key, prop) in &condition.props {
        values.insert(key.clone(), prop.value.clone());
        if scenario.minmode {
            if let Some(base) = key.strip_suffix("_minmode") {
                values.insert(base.to_string(), prop.value.clone());
            }
        }
    }
    for nested in &condition.conditions {
        if scenario.is_active(&nested.name) {
            apply_condition(nested, values, scenario);
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedDoc {
    pub file: PathBuf,
    pub controls: Vec<Control>,
    pub index: HashMap<ControlPath, usize>,
    pub conditions: BTreeSet<String>,
    pub root_pairs: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

impl ResolvedDoc {
    pub fn control(&self, path: &[String]) -> Option<&Control> {
        self.index
            .get(path)
            .and_then(|index| self.controls.get(*index))
    }

    pub fn visible_controls(&self) -> impl Iterator<Item = &Control> {
        self.controls.iter()
    }
}

#[derive(Debug)]
pub struct Project {
    pub root: PathBuf,
    docs: HashMap<PathBuf, SourceDoc>,
    pub selected: Option<PathBuf>,
    pub resolved: Option<ResolvedDoc>,
    pub dirty: BTreeSet<PathBuf>,
    pub load_warnings: Vec<String>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

#[derive(Debug, Clone)]
struct Snapshot {
    path: PathBuf,
    doc: Document,
    control_count: usize,
}

impl Project {
    pub fn open(root: PathBuf) -> Result<Self> {
        let root = normalize_lexically(&root);
        anyhow::ensure!(root.is_dir(), "папка не найдена: {}", root.display());
        let mut project = Project {
            root: root.clone(),
            docs: HashMap::new(),
            selected: None,
            resolved: None,
            dirty: BTreeSet::new(),
            load_warnings: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
        };

        let mut paths = Vec::new();
        for entry in WalkDir::new(&root).follow_links(false) {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) => {
                    project.load_warnings.push(error.to_string());
                    continue;
                }
            };
            if !entry.file_type().is_file() {
                continue;
            }
            if entry
                .path()
                .extension()
                .map(|ext| ext.eq_ignore_ascii_case("res"))
                .unwrap_or(false)
            {
                paths.push(normalize_lexically(entry.path()));
            }
        }
        paths.sort();

        for path in paths {
            project.load_doc(&path);
        }

        let default = project.default_screen().or_else(|| {
            project
                .file_entries()
                .first()
                .map(|entry| entry.path.clone())
        });
        if let Some(path) = default {
            project.select(path)?;
        }
        Ok(project)
    }

    fn default_screen(&self) -> Option<PathBuf> {
        const SCREENS: &[&str] = &[
            "resource/ui/hudplayerhealth.res",
            "resource/ui/hudammoweapons.res",
            "resource/ui/hudmediccharge.res",
            "resource/ui/hudmatchstatus.res",
            "resource/ui/targetid.res",
            "resource/ui/scoreboard.res",
        ];
        for screen in SCREENS {
            let path = normalize_lexically(&self.root.join(screen));
            if self.docs.contains_key(&path) {
                return Some(path);
            }
        }
        None
    }

    pub fn file_entries(&self) -> Vec<FileEntry> {
        let mut entries: Vec<FileEntry> = self
            .docs
            .iter()
            .filter(|(path, _)| {
                path.extension()
                    .map(|ext| ext.eq_ignore_ascii_case("res"))
                    .unwrap_or(false)
            })
            .map(|(path, source)| FileEntry {
                path: path.clone(),
                rel: self.rel_path(path),
                controls: source.control_count,
                error: source.error.clone(),
            })
            .collect();
        entries.sort_by(|a, b| a.rel.to_lowercase().cmp(&b.rel.to_lowercase()));
        entries
    }

    pub fn rel_path(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    pub fn selected_source(&self) -> Option<&SourceDoc> {
        self.selected.as_ref().and_then(|path| self.docs.get(path))
    }

    pub fn select(&mut self, path: PathBuf) -> Result<()> {
        let path = normalize_lexically(&path);
        if !self.docs.contains_key(&path) && path.exists() {
            self.load_doc(&path);
        }
        anyhow::ensure!(
            self.docs.contains_key(&path),
            "файл не найден: {}",
            path.display()
        );
        self.selected = Some(path);
        self.reload_selected()
    }

    pub fn reload_selected(&mut self) -> Result<()> {
        let Some(path) = self.selected.clone() else {
            self.resolved = None;
            return Ok(());
        };
        let resolved = self.resolve_file(&path)?;
        self.resolved = Some(resolved);
        Ok(())
    }

    pub fn reload_all(&mut self) -> Result<()> {
        let selected = self.selected.clone();
        self.docs.clear();
        let mut paths = Vec::new();
        for entry in WalkDir::new(&self.root).follow_links(false) {
            let Ok(entry) = entry else { continue };
            if entry.file_type().is_file()
                && entry
                    .path()
                    .extension()
                    .map(|ext| ext.eq_ignore_ascii_case("res"))
                    .unwrap_or(false)
            {
                paths.push(normalize_lexically(entry.path()));
            }
        }
        paths.sort();
        for path in paths {
            self.load_doc(&path);
        }
        self.dirty.clear();
        self.undo.clear();
        self.redo.clear();
        if let Some(path) = selected {
            if self.docs.contains_key(&path) {
                self.select(path)?;
            } else if let Some(first) = self.file_entries().first() {
                let path = first.path.clone();
                self.select(path)?;
            }
        }
        Ok(())
    }

    fn load_doc(&mut self, path: &Path) {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                self.load_warnings
                    .push(format!("{}: {error}", path.display()));
                self.docs.insert(
                    path.to_path_buf(),
                    SourceDoc {
                        doc: Document::default(),
                        text: String::new(),
                        control_count: 0,
                        error: Some(error.to_string()),
                    },
                );
                return;
            }
        };
        match Document::parse(&text) {
            Ok(doc) => {
                let control_count = count_controls(&doc);
                self.docs.insert(
                    path.to_path_buf(),
                    SourceDoc {
                        doc,
                        text,
                        control_count,
                        error: None,
                    },
                );
            }
            Err(error) => {
                self.load_warnings
                    .push(format!("{}: {error}", path.display()));
                self.docs.insert(
                    path.to_path_buf(),
                    SourceDoc {
                        doc: Document::default(),
                        text,
                        control_count: 0,
                        error: Some(error.to_string()),
                    },
                );
            }
        }
    }

    fn ensure_included_doc(&mut self, path: &Path) -> bool {
        if self.docs.contains_key(path) {
            return true;
        }
        if !path.is_file() {
            return false;
        }
        self.load_doc(path);
        true
    }

    fn resolve_file(&mut self, path: &Path) -> Result<ResolvedDoc> {
        let mut merged = MergedMap::default();
        let mut stack = Vec::new();
        let mut warnings = Vec::new();
        let mut missing = 0usize;
        self.merge_file(path, &mut merged, &mut stack, &mut warnings, &mut missing)?;
        Ok(build_resolved(path, &merged, warnings, missing))
    }

    fn merge_file(
        &mut self,
        path: &Path,
        into: &mut MergedMap,
        stack: &mut Vec<PathBuf>,
        warnings: &mut Vec<String>,
        missing: &mut usize,
    ) -> Result<()> {
        let path = normalize_lexically(path);
        if stack.contains(&path) {
            warnings.push(format!("циклический #base: {}", self.rel_path(&path)));
            return Ok(());
        }
        if !self.ensure_included_doc(&path) {
            return Ok(());
        }
        let Some(source) = self.docs.get(&path) else {
            return Ok(());
        };
        let items = source.doc.items.clone();
        stack.push(path.clone());
        self.merge_top_items(&items, &path, into, stack, warnings, missing)?;
        stack.pop();
        Ok(())
    }

    fn merge_top_items(
        &mut self,
        items: &[Item],
        src: &Path,
        into: &mut MergedMap,
        stack: &mut Vec<PathBuf>,
        warnings: &mut Vec<String>,
        missing: &mut usize,
    ) -> Result<()> {
        for item in items {
            match item {
                Item::Pair(pair) => {
                    into.set_pair(pair.key.clone(), pair.value.clone(), src);
                }
                Item::Block(block) => {
                    let is_control = block.direct_control_name().is_some();
                    let exists = into.get(&block.name).is_some();
                    let has_pairs = block.items.iter().any(|item| matches!(item, Item::Pair(_)));
                    if is_control || exists || has_pairs {
                        let entry = into.block_entry(&block.name, src);
                        self.merge_nested_items(
                            &block.items,
                            src,
                            entry,
                            stack,
                            warnings,
                            missing,
                        )?;
                    } else {
                        // Resource wrapper: merge its contents straight into the parent.
                        self.merge_top_items(&block.items, src, into, stack, warnings, missing)?;
                    }
                }
                Item::Directive(directive) => {
                    self.merge_directive(directive, src, into, stack, warnings, missing)?;
                }
                Item::Comment(_) => {}
            }
        }
        Ok(())
    }

    fn merge_nested_items(
        &mut self,
        items: &[Item],
        src: &Path,
        into: &mut MergedMap,
        stack: &mut Vec<PathBuf>,
        warnings: &mut Vec<String>,
        missing: &mut usize,
    ) -> Result<()> {
        for item in items {
            match item {
                Item::Pair(pair) => {
                    into.set_pair(pair.key.clone(), pair.value.clone(), src);
                }
                Item::Block(block) => {
                    let entry = into.block_entry(&block.name, src);
                    self.merge_nested_items(&block.items, src, entry, stack, warnings, missing)?;
                }
                Item::Directive(directive) => {
                    self.merge_directive(directive, src, into, stack, warnings, missing)?;
                }
                Item::Comment(_) => {}
            }
        }
        Ok(())
    }

    fn merge_directive(
        &mut self,
        directive: &crate::vdf::Directive,
        src: &Path,
        into: &mut MergedMap,
        stack: &mut Vec<PathBuf>,
        warnings: &mut Vec<String>,
        missing: &mut usize,
    ) -> Result<()> {
        let name = directive.name.to_ascii_lowercase();
        if name != "base" && name != "include" && name != "insert" {
            return Ok(());
        }
        if directive.arg.is_empty() {
            return Ok(());
        }
        let include = resolve_include(&self.root, src, &directive.arg);
        if include.is_file() {
            self.merge_file(&include, into, stack, warnings, missing)?;
        } else if name == "base" {
            *missing += 1;
        }
        Ok(())
    }

    /// Returns `(block name, control name)` for every control from the root to
    /// `path`.  Used to materialise override blocks in the target file.
    fn control_meta(&self, path: &[String]) -> Result<Vec<(String, String)>> {
        let resolved = self.resolved.as_ref().context("нет открытого документа")?;
        let control = resolved
            .control(path)
            .context("элемент не найден в текущем документе")?;
        let mut chain = Vec::new();
        let mut current = Some(control);
        while let Some(control) = current {
            chain.push((control.name.clone(), control.control_name.clone()));
            current = control
                .parent
                .and_then(|parent| resolved.controls.get(parent));
        }
        chain.reverse();
        Ok(chain)
    }

    /// Writes a property into the currently open file.  If the control comes
    /// from an included `_base.res`, an override block is created in the open
    /// file, which is exactly how TF2 HUD customisation works.
    pub fn set_prop(
        &mut self,
        path: &[String],
        key: &str,
        value: &str,
        condition: Option<&str>,
    ) -> Result<()> {
        self.set_props(path, &[(key.to_string(), value.to_string())], condition)
    }

    pub fn set_props(
        &mut self,
        path: &[String],
        values: &[(String, String)],
        condition: Option<&str>,
    ) -> Result<()> {
        let selected = self.selected.clone().context("файл не выбран")?;
        let meta = self.control_meta(path)?;
        let doc = self
            .docs
            .get_mut(&selected)
            .context("выбранный файл не загружен")?;
        anyhow::ensure!(
            doc.error.is_none(),
            "файл содержит ошибку парсинга и не может быть изменён"
        );
        let container = resource_container(&mut doc.doc, &selected);
        let block = ensure_control_chain(container, &meta);
        for (key, value) in values {
            if let Some(condition) = condition {
                block.ensure_block(condition).set(key, value);
            } else {
                block.set(key, value);
            }
        }
        doc.control_count = count_controls(&doc.doc);
        self.dirty.insert(selected);
        self.reload_selected()?;
        Ok(())
    }

    pub fn add_control(
        &mut self,
        control_name: &str,
        template_name: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> Result<ControlPath> {
        let selected = self.selected.clone().context("файл не выбран")?;
        let resolved = self.resolved.as_ref().context("документ не открыт")?;
        let base = if template_name.trim().is_empty() {
            "NewElement"
        } else {
            template_name.trim()
        };
        let mut name = base.to_string();
        let mut counter = 2;
        while resolved
            .controls
            .iter()
            .any(|control| control.name.eq_ignore_ascii_case(&name))
        {
            name = format!("{base}{counter}");
            counter += 1;
        }
        let doc = self
            .docs
            .get_mut(&selected)
            .context("выбранный файл не загружен")?;
        anyhow::ensure!(doc.error.is_none(), "файл содержит ошибку парсинга");
        let container = resource_container(&mut doc.doc, &selected);
        let mut block = Block::new(&name);
        block.set("ControlName", control_name);
        block.set("FieldName", &name);
        block.set("XPos", &format!("{:.0}", x));
        block.set("YPos", &format!("{:.0}", y));
        block.set("Wide", &format!("{:.0}", w));
        block.set("Tall", &format!("{:.0}", h));
        block.set("Visible", "1");
        block.set("Enabled", "1");
        container.items.push(Item::Block(block));
        doc.control_count = count_controls(&doc.doc);
        self.dirty.insert(selected);
        self.reload_selected()?;
        Ok(vec![name])
    }

    pub fn duplicate_control(&mut self, path: &[String]) -> Result<ControlPath> {
        let selected = self.selected.clone().context("файл не выбран")?;
        let source = {
            let resolved = self.resolved.as_ref().context("документ не открыт")?;
            let control = resolved.control(path).context("элемент не найден")?;
            let mut props: Vec<(String, String)> = control
                .props
                .values()
                .map(|prop| (prop.key.clone(), prop.value.clone()))
                .collect();
            props.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
            (
                control.name.clone(),
                control.control_name.clone(),
                props,
                control
                    .parent
                    .map(|parent| resolved.controls[parent].path.clone()),
            )
        };
        let (name, control_name, props, parent_path) = source;
        let resolved = self.resolved.as_ref().context("документ не открыт")?;
        let mut new_name = format!("{name}_copy");
        let mut counter = 2;
        while resolved
            .controls
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(&new_name))
        {
            new_name = format!("{name}_copy{counter}");
            counter += 1;
        }
        let doc = self
            .docs
            .get_mut(&selected)
            .context("выбранный файл не загружен")?;
        anyhow::ensure!(doc.error.is_none(), "файл содержит ошибку парсинга");
        let container = resource_container(&mut doc.doc, &selected);
        let target = if let Some(parent_path) = parent_path.as_ref() {
            let meta = {
                let resolved = self.resolved.as_ref().context("документ не открыт")?;
                let mut chain = Vec::new();
                let mut current = resolved.control(parent_path.as_slice());
                while let Some(control) = current {
                    chain.push((control.name.clone(), control.control_name.clone()));
                    current = control
                        .parent
                        .and_then(|parent| resolved.controls.get(parent));
                }
                chain.reverse();
                chain
            };
            ensure_control_chain(container, &meta)
        } else {
            container
        };
        let mut block = Block::new(&new_name);
        for (key, value) in props {
            if key.eq_ignore_ascii_case("FieldName") {
                block.set(&key, &new_name);
            } else if key.eq_ignore_ascii_case("XPos") || key.eq_ignore_ascii_case("YPos") {
                let shifted = value
                    .parse::<f32>()
                    .map(|number| format!("{:.0}", number + 15.0))
                    .unwrap_or(value);
                block.set(&key, &shifted);
            } else {
                block.set(&key, &value);
            }
        }
        block.set("ControlName", &control_name);
        target.items.push(Item::Block(block));
        doc.control_count = count_controls(&doc.doc);
        self.dirty.insert(selected);
        self.reload_selected()?;
        Ok(parent_path
            .map(|mut parent| {
                parent.push(new_name.clone());
                parent
            })
            .unwrap_or_else(|| vec![new_name]))
    }

    pub fn remove_control(&mut self, path: &[String]) -> Result<bool> {
        let selected = self.selected.clone().context("файл не выбран")?;
        let (parent, name) = match path.split_last() {
            Some((name, parent)) => (parent, name.clone()),
            None => return Ok(false),
        };
        let meta = if parent.is_empty() {
            Vec::new()
        } else {
            self.control_meta(parent)?
        };
        let doc = self
            .docs
            .get_mut(&selected)
            .context("выбранный файл не загружен")?;
        if doc.error.is_some() {
            return Ok(false);
        }
        let container = resource_container(&mut doc.doc, &selected);
        let parent_block = ensure_existing_chain(container, &meta);
        let Some(parent_block) = parent_block else {
            return Ok(false);
        };
        let before = parent_block.items.len();
        parent_block.items.retain(
            |item| !matches!(item, Item::Block(block) if block.name.eq_ignore_ascii_case(&name)),
        );
        let removed = parent_block.items.len() != before;
        if removed {
            doc.control_count = count_controls(&doc.doc);
            self.dirty.insert(selected);
            self.reload_selected()?;
        }
        Ok(removed)
    }

    pub fn has_override(&self, path: &[String]) -> bool {
        let Some(selected) = &self.selected else {
            return false;
        };
        let Some(source) = self.docs.get(selected) else {
            return false;
        };
        let (parent, name) = match path.split_last() {
            Some((name, parent)) => (parent, name),
            None => return false,
        };
        let mut block: &Block = source
            .doc
            .items
            .iter()
            .find_map(|item| match item {
                Item::Block(block) if block.direct_control_name().is_none() => Some(block),
                _ => None,
            })
            .unwrap_or(
                &source
                    .doc
                    .items
                    .iter()
                    .find_map(|item| match item {
                        Item::Block(block) => Some(block),
                        _ => None,
                    })
                    .unwrap_or(&EMPTY_BLOCK),
            );
        for part in parent {
            let Some(next) = block.block(part) else {
                return false;
            };
            block = next;
        }
        block.block(name).is_some()
    }

    pub fn push_undo(&mut self) {
        let Some(path) = self.selected.clone() else {
            return;
        };
        let Some(source) = self.docs.get(&path) else {
            return;
        };
        if source.error.is_some() {
            return;
        }
        self.undo.push(Snapshot {
            path,
            doc: source.doc.clone(),
            control_count: source.control_count,
        });
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub fn undo(&mut self) -> Result<bool> {
        let Some(snapshot) = self.undo.pop() else {
            return Ok(false);
        };
        if let Some(source) = self.docs.get(&snapshot.path) {
            self.redo.push(Snapshot {
                path: snapshot.path.clone(),
                doc: source.doc.clone(),
                control_count: source.control_count,
            });
        }
        self.restore_snapshot(snapshot)?;
        Ok(true)
    }

    pub fn redo(&mut self) -> Result<bool> {
        let Some(snapshot) = self.redo.pop() else {
            return Ok(false);
        };
        if let Some(source) = self.docs.get(&snapshot.path) {
            self.undo.push(Snapshot {
                path: snapshot.path.clone(),
                doc: source.doc.clone(),
                control_count: source.control_count,
            });
        }
        self.restore_snapshot(snapshot)?;
        Ok(true)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    fn restore_snapshot(&mut self, snapshot: Snapshot) -> Result<()> {
        let path = snapshot.path.clone();
        if let Some(source) = self.docs.get_mut(&path) {
            source.doc = snapshot.doc;
            source.control_count = snapshot.control_count;
        }
        self.dirty.insert(path.clone());
        self.selected = Some(path);
        self.reload_selected()
    }

    pub fn save(&mut self) -> Result<usize> {
        let mut saved = 0;
        let dirty: Vec<PathBuf> = self.dirty.iter().cloned().collect();
        for path in dirty {
            let Some(source) = self.docs.get(&path) else {
                continue;
            };
            if source.error.is_some() {
                continue;
            }
            let text = source.doc.to_string();
            std::fs::write(&path, text.as_bytes())
                .with_context(|| format!("не удалось записать {}", path.display()))?;
            if let Some(source) = self.docs.get_mut(&path) {
                source.text = text;
                source.error = None;
            }
            saved += 1;
        }
        self.dirty.clear();
        Ok(saved)
    }

    pub fn export_to(&mut self, destination: &Path) -> Result<usize> {
        if crate::model::path_contains(destination, &self.root)
            || crate::model::path_contains(&self.root, destination)
        {
            anyhow::bail!("нельзя экспортировать папку внутрь самой себя");
        }
        std::fs::create_dir_all(destination)?;
        let mut copied = 0;
        for entry in WalkDir::new(&self.root).follow_links(false) {
            let entry = entry?;
            let relative = match entry.path().strip_prefix(&self.root) {
                Ok(relative) => relative,
                Err(_) => continue,
            };
            let target = destination.join(relative);
            if entry.file_type().is_dir() {
                std::fs::create_dir_all(&target)?;
                continue;
            }
            if let Some(name) = entry.file_name().to_str() {
                if name == ".git" || name == "target" {
                    continue;
                }
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(entry.path(), &target)?;
            copied += 1;
        }
        // Write pending edits on top of the copied tree.
        for path in self.dirty.clone() {
            let Some(source) = self.docs.get(&path) else {
                continue;
            };
            if source.error.is_some() {
                continue;
            }
            let Ok(relative) = path.strip_prefix(&self.root) else {
                continue;
            };
            let target = destination.join(relative);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(target, source.doc.to_string().as_bytes())?;
        }
        self.dirty.clear();
        Ok(copied)
    }
}

static EMPTY_BLOCK: Block = Block {
    name: String::new(),
    items: Vec::new(),
    line: 0,
};

fn resource_container<'a>(doc: &'a mut Document, path: &Path) -> &'a mut Block {
    let name = format!(
        "Resource/UI/{}",
        path.file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_else(|| "Custom.res".to_string())
    );
    let index = doc
        .items
        .iter()
        .position(|item| match item {
            Item::Block(block) => block.direct_control_name().is_none(),
            _ => false,
        })
        .or_else(|| {
            doc.items
                .iter()
                .position(|item| matches!(item, Item::Block(_)))
        });
    let index = match index {
        Some(index) => index,
        None => {
            doc.items.push(Item::Block(Block::new(name)));
            doc.items.len() - 1
        }
    };
    match &mut doc.items[index] {
        Item::Block(block) => block,
        _ => unreachable!("resource container index points at a block"),
    }
}

fn ensure_control_chain<'a>(container: &'a mut Block, chain: &[(String, String)]) -> &'a mut Block {
    let mut current = container;
    for (name, control_name) in chain {
        if current.block(name).is_none() {
            let mut block = Block::new(name);
            block.set("ControlName", control_name);
            block.set("FieldName", name);
            current.items.push(Item::Block(block));
        }
        current = current.block_mut(name).expect("control chain block");
    }
    current
}

fn ensure_existing_chain<'a>(
    container: &'a mut Block,
    chain: &[(String, String)],
) -> Option<&'a mut Block> {
    let mut current = container;
    for (name, _) in chain {
        current = current.block_mut(name)?;
    }
    Some(current)
}

fn count_controls(doc: &Document) -> usize {
    fn count_items(items: &[Item]) -> usize {
        items
            .iter()
            .map(|item| match item {
                Item::Block(block) => {
                    let own = usize::from(block.direct_control_name().is_some());
                    own + count_items(&block.items)
                }
                _ => 0,
            })
            .sum()
    }
    count_items(&doc.items)
}

fn resolve_include(root: &Path, src: &Path, arg: &str) -> PathBuf {
    let arg = arg.trim().trim_matches('"').trim();
    let normalized_arg = arg.replace('\\', "/");
    let candidate = Path::new(&normalized_arg);
    let base_dir = src.parent().unwrap_or(root);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        base_dir.join(candidate)
    };
    let joined = normalize_lexically(&joined);
    if joined.is_file() {
        return joined;
    }
    let from_root = normalize_lexically(&root.join(candidate));
    if from_root.is_file() {
        return from_root;
    }
    joined
}

pub fn normalize_lexically(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            Component::RootDir | Component::Prefix(_) | Component::Normal(_) => {
                out.push(component.as_os_str());
            }
        }
    }
    out
}

fn path_contains(parent: &Path, child: &Path) -> bool {
    normalize_lexically(child).starts_with(normalize_lexically(parent))
}

// ---------------------------------------------------------------------------
// Merged KeyValues tree
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum MergedNode {
    Pair {
        key: String,
        value: String,
        src: PathBuf,
    },
    Block {
        name: String,
        children: MergedMap,
        src: PathBuf,
    },
}

#[derive(Debug, Clone, Default)]
struct MergedMap {
    entries: Vec<(String, MergedNode)>,
}

impl MergedMap {
    fn find(&self, key: &str) -> Option<usize> {
        let lower = key.to_ascii_lowercase();
        self.entries
            .iter()
            .position(|(existing, _)| *existing == lower)
    }

    fn set_pair(&mut self, key: String, value: String, src: &Path) {
        if let Some(index) = self.find(&key) {
            self.entries[index].1 = MergedNode::Pair {
                key,
                value,
                src: src.to_path_buf(),
            };
        } else {
            let lower = key.to_ascii_lowercase();
            self.entries.push((
                lower,
                MergedNode::Pair {
                    key,
                    value,
                    src: src.to_path_buf(),
                },
            ));
        }
    }

    fn block_entry<'a>(&'a mut self, name: &str, src: &Path) -> &'a mut MergedMap {
        let index = if let Some(index) = self.find(name) {
            if !matches!(&self.entries[index].1, MergedNode::Block { .. }) {
                self.entries[index].1 = MergedNode::Block {
                    name: name.to_string(),
                    children: MergedMap::default(),
                    src: src.to_path_buf(),
                };
            }
            index
        } else {
            let lower = name.to_ascii_lowercase();
            self.entries.push((
                lower,
                MergedNode::Block {
                    name: name.to_string(),
                    children: MergedMap::default(),
                    src: src.to_path_buf(),
                },
            ));
            self.entries.len() - 1
        };
        match &mut self.entries[index].1 {
            MergedNode::Block { children, .. } => children,
            _ => unreachable!("entry was just ensured to be a block"),
        }
    }

    fn get(&self, key: &str) -> Option<&MergedNode> {
        self.find(key).map(|index| &self.entries[index].1)
    }
}

fn build_resolved(
    file: &Path,
    merged: &MergedMap,
    mut warnings: Vec<String>,
    missing: usize,
) -> ResolvedDoc {
    let mut controls = Vec::new();
    let mut index = HashMap::new();
    let mut conditions = BTreeSet::new();
    let mut root_pairs = Vec::new();

    fn walk(
        map: &MergedMap,
        parent: Option<usize>,
        path: &mut Vec<String>,
        controls: &mut Vec<Control>,
        index: &mut HashMap<ControlPath, usize>,
        conditions: &mut BTreeSet<String>,
        root_pairs: &mut Vec<(String, String)>,
    ) {
        for (_, node) in &map.entries {
            match node {
                MergedNode::Pair { key, value, .. } => {
                    if parent.is_none() {
                        root_pairs.push((key.clone(), value.clone()));
                    }
                }
                MergedNode::Block { name, children, .. } => {
                    let control_name = match children.get("ControlName") {
                        Some(MergedNode::Pair { value, .. }) => Some(value.clone()),
                        _ => None,
                    };
                    if let Some(control_name) = control_name {
                        let mut props = BTreeMap::new();
                        for (lower, child) in &children.entries {
                            if let MergedNode::Pair { key, value, src } = child {
                                props.insert(
                                    lower.clone(),
                                    Prop {
                                        key: key.clone(),
                                        value: value.clone(),
                                        src: src.clone(),
                                    },
                                );
                            }
                        }
                        let mut condition_list = Vec::new();
                        for (_, child) in &children.entries {
                            if let MergedNode::Block {
                                name: condition_name,
                                children: condition_children,
                                ..
                            } = child
                            {
                                if is_condition(condition_name) {
                                    conditions.insert(condition_name.to_ascii_lowercase());
                                    condition_list.push(build_condition(
                                        condition_name,
                                        condition_children,
                                        conditions,
                                    ));
                                }
                            }
                        }
                        path.push(name.clone());
                        let order = controls.len();
                        let control = Control {
                            path: path.clone(),
                            name: name.clone(),
                            control_name,
                            props,
                            conditions: condition_list,
                            parent,
                            children: Vec::new(),
                            depth: path.len().saturating_sub(1),
                            order,
                        };
                        let control_index = controls.len();
                        controls.push(control);
                        index.insert(path.clone(), control_index);
                        if let Some(parent) = parent {
                            controls[parent].children.push(control_index);
                        }
                        let child_parent = control_index;
                        for (_, child) in &children.entries {
                            if let MergedNode::Block {
                                name: child_name,
                                children: child_children,
                                ..
                            } = child
                            {
                                if child_children.get("ControlName").is_some()
                                    && !is_condition(child_name)
                                {
                                    walk(
                                        &MergedMap {
                                            entries: vec![(
                                                child_name.to_ascii_lowercase(),
                                                child.clone(),
                                            )],
                                        },
                                        Some(child_parent),
                                        path,
                                        controls,
                                        index,
                                        conditions,
                                        root_pairs,
                                    );
                                }
                            }
                        }
                        path.pop();
                    } else if is_condition(name) {
                        conditions.insert(name.to_ascii_lowercase());
                    } else {
                        // Transparent grouping block.
                        walk(
                            children, parent, path, controls, index, conditions, root_pairs,
                        );
                    }
                }
            }
        }
    }

    let mut path = Vec::new();
    walk(
        merged,
        None,
        &mut path,
        &mut controls,
        &mut index,
        &mut conditions,
        &mut root_pairs,
    );

    if missing > 0 {
        warnings.push(format!("не найдено включений #base: {missing}"));
    }

    ResolvedDoc {
        file: file.to_path_buf(),
        controls,
        index,
        conditions,
        root_pairs,
        warnings,
    }
}

fn build_condition(
    name: &str,
    children: &MergedMap,
    conditions: &mut BTreeSet<String>,
) -> Condition {
    let mut props = BTreeMap::new();
    let mut nested = Vec::new();
    for (lower, node) in &children.entries {
        match node {
            MergedNode::Pair { key, value, src } => {
                props.insert(
                    lower.clone(),
                    Prop {
                        key: key.clone(),
                        value: value.clone(),
                        src: src.clone(),
                    },
                );
            }
            MergedNode::Block {
                name: child_name,
                children: child_children,
                ..
            } => {
                if is_condition(child_name) {
                    conditions.insert(child_name.to_ascii_lowercase());
                    nested.push(build_condition(child_name, child_children, conditions));
                }
            }
        }
    }
    Condition {
        name: name.to_ascii_lowercase(),
        props,
        conditions: nested,
    }
}

fn is_condition(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("if_") || lower == "minmode"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_file(root: &Path, rel: &str, text: &str) {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn resolves_base_and_overrides() {
        let root = std::env::temp_dir().join(format!("hudforge-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        write_file(
            &root,
            "resource/ui/base.res",
            r#"
"Resource/UI/Base.res"
{
    "Health"
    {
        "ControlName" "CExLabel"
        "XPos" "10"
        "YPos" "20"
        "Wide" "100"
        "Tall" "40"
        "Visible" "1"
        "if_mvm"
        {
            "Visible" "0"
        }
    }
}
"#,
        );
        write_file(
            &root,
            "resource/ui/screen.res",
            r#"
#base "base.res"
"Resource/UI/Screen.res"
{
    "Health"
    {
        "XPos" "c-10"
    }
}
"#,
        );

        let mut project = Project::open(root.clone()).unwrap();
        project.select(root.join("resource/ui/screen.res")).unwrap();
        let resolved = project.resolved.as_ref().unwrap();
        let health = resolved.control(&vec!["Health".to_string()]).unwrap();
        assert_eq!(health.prop("XPos"), Some("c-10"));
        assert_eq!(health.prop("YPos"), Some("20"));
        assert_eq!(health.control_name, "CExLabel");
        assert_eq!(resolved.conditions.len(), 1);

        project
            .set_prop(&["Health".to_string()], "YPos", "q30", None)
            .unwrap();
        let text = project
            .docs
            .get(&root.join("resource/ui/screen.res"))
            .unwrap()
            .doc
            .to_string();
        assert!(text.contains("\"YPos\""));
        assert!(text.contains("q30"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn adds_typified_control() {
        let root = std::env::temp_dir().join(format!("hudforge-add-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        write_file(
            &root,
            "resource/ui/test.res",
            r#"
"Resource/UI/Test.res"
{
    "Panel"
    {
        "ControlName" "EditablePanel"
        "XPos" "0"
        "YPos" "0"
        "Wide" "100"
        "Tall" "100"
    }
}
"#,
        );

        let mut project = Project::open(root.clone()).unwrap();
        project.select(root.join("resource/ui/test.res")).unwrap();
        let before = project.resolved.as_ref().unwrap().controls.len();
        let path = project
            .add_control("CExLabel", "NewLabel", 10.0, 20.0, 140.0, 32.0)
            .unwrap();
        assert_eq!(path, vec!["NewLabel".to_string()]);
        let resolved = project.resolved.as_ref().unwrap();
        assert_eq!(resolved.controls.len(), before + 1);
        let control = resolved.control(&["NewLabel".to_string()]).unwrap();
        assert_eq!(control.control_name, "CExLabel");
        assert_eq!(control.prop("XPos"), Some("10"));
        assert_eq!(control.prop("YPos"), Some("20"));
        assert_eq!(control.prop("Wide"), Some("140"));
        assert_eq!(control.prop("Tall"), Some("32"));
        assert!(project.dirty.contains(&root.join("resource/ui/test.res")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
