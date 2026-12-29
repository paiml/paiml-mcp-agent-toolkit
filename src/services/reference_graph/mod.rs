//! What uses what, in languages that have no compiler to ask (#2778).
//!
//! A reader per language turns each file into definitions and references. This module joins them
//! by name and follows the references from the entry points. A definition gets one of three
//! answers: used, dead, or uncertain with the reason.
//!
//! The join prefers "used": a call `x.close()` counts for every method `close`, because the type
//! of `x` is not known. So the list of dead code can miss an item, but it rarely holds a wrong one.

#[cfg(feature = "c-ast")]
mod c;
#[cfg(feature = "c-ast")]
pub(crate) mod c_project;
#[cfg(feature = "go-ast")]
mod go;
#[cfg(feature = "go-ast")]
pub(crate) mod go_project;
pub(crate) mod lean_project;
#[cfg(feature = "lua-ast")]
mod lua;
#[cfg(feature = "lua-ast")]
pub(crate) mod lua_project;
pub(crate) mod mentions;
pub(crate) mod project;
#[cfg(feature = "python-ast")]
mod python;
#[cfg(feature = "python-ast")]
pub(crate) mod python_project;
pub(crate) mod result;
#[cfg(feature = "typescript-ast")]
mod script;
#[cfg(feature = "typescript-ast")]
pub(crate) mod script_project;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Function,
    Method,
    Class,
}

/// So many classes with the same unused method look like a protocol of another library.
const CLASSES_OF_A_PROTOCOL: usize = 3;

#[derive(Debug, Clone)]
pub(crate) struct Definition {
    pub kind: Kind,
    pub name: String,
    pub line: usize,
    pub end_line: usize,
    /// The definition around this one, as an index into the same file.
    pub parent: Option<usize>,
    pub bases: Vec<Base>,
    /// Its name says that code outside its file, or its class, may use it.
    pub public: bool,
    /// Why code outside the project may use it although no code names it.
    pub hook: Option<String>,
    /// The language runs it by itself, such as `__init__`, as soon as its parent is used.
    pub implicit: bool,
    /// The line where a class takes one of its own methods by a computed name.
    pub picks_methods: Option<usize>,
    /// Its body only says that a subclass has to write it.
    pub unwritten: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Base {
    /// The last part of its name.
    pub name: String,
    /// The module before the name, as in `module.Base`.
    pub module: Option<String>,
    /// A class of the language that does not call or collect its subclasses.
    pub plain: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Target {
    /// `name`: what the file defines or imports under this name.
    Name(String),
    /// `something.name`: any definition of this name.
    Member(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Reference {
    /// The definition that holds the reference. `None` is code that runs when the file is loaded.
    pub by: Option<usize>,
    pub to: Target,
}

/// `from module import name`: the last part of the module's path, and the original name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Import {
    pub module: Option<String>,
    pub name: String,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct SourceFile {
    pub path: PathBuf,
    /// The name under which other files import it.
    pub module: String,
    pub is_test: bool,
    /// Read for its references only: copied-in and generated code.
    pub reference_only: bool,
    pub definitions: Vec<Definition>,
    pub references: Vec<Reference>,
    /// The files with the same scope see each other's names without an import, as in Go.
    pub scope: Option<String>,
    /// Code outside the scope, or outside the file where there is no scope, can only name what is
    /// `public`.
    pub hides_names: bool,
    /// No text can lead to a hidden name either.
    pub sealed: bool,
    /// Exported name to the name inside the file, where they differ: `export { a as b }`.
    pub aliases: HashMap<String, Vec<String>>,
    /// Two functions of a file can import different things under the same name.
    pub imports: HashMap<String, Vec<Import>>,
    pub star_import: bool,
    /// Why other code may load this file although no code imports it.
    pub loaded_by_name: Option<String>,
    /// Names that the file defines, and then sets to the result of a call.
    pub replaced: HashSet<String>,
    /// The names that the file lists as its public API.
    pub exports: Vec<Target>,
    /// Every public name of these modules is public API here too.
    pub export_modules: Vec<String>,
    /// Others can import every public name of this file, and nothing lists the public API.
    pub all_public: bool,
    /// Other projects can get an object of a class in this file, and call its public methods.
    pub importable: bool,
    /// Others can import this file, although it belongs to a program.
    pub in_program: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answer {
    Used,
    /// The reason, as text for the report.
    Dead(String),
    Uncertain(String),
}

/// A definition: the index of its file, and its index in the file.
pub(crate) type Id = (usize, usize);

/// What the project says about its definitions outside the source code itself.
#[derive(Debug, Default)]
pub(crate) struct Outside {
    /// Entry points that a manifest names.
    pub entry_points: Vec<Import>,
    /// Name to the place that mentions it, such as a template or a string.
    pub mentions: HashMap<String, String>,
    /// Beginnings and ends of names that the code puts together while it runs.
    pub prefixes: Vec<(String, String)>,
    pub suffixes: Vec<(String, String)>,
    /// Definitions in test files that a string in a test names. It says nothing about the
    /// code under test.
    pub named_in_tests: HashSet<String>,
    /// Modules whose public names the documentation lists, with the place.
    pub listed_modules: HashMap<String, String>,
    /// Code that goes through the classes of a module, or through the methods of a class.
    pub walks_modules: Option<String>,
    pub walks_classes: Option<String>,
    /// A class can learn which classes extend it.
    pub bases_know_subclasses: bool,
}

pub(crate) struct Graph<'a> {
    files: &'a [SourceFile],
    outside: &'a Outside,
    /// Every definition by its name.
    by_name: HashMap<&'a str, Vec<Id>>,
    /// What each exported name stands for, where the file calls it by another name.
    by_alias: HashMap<&'a str, Vec<Id>>,
    /// Definitions that a file offers under its own name, and why others may use that file.
    passed_on: HashMap<Id, String>,
    /// The targets of a definition's references.
    uses: HashMap<Id, Vec<Id>>,
    children: HashMap<Id, Vec<Id>>,
    /// The names of the project's modules.
    modules: HashSet<&'a str>,
    /// For the bases of a class that also extends one from outside: that class and its base.
    mixed_in: HashMap<Id, (String, String)>,
    /// The classes that take their methods by a computed name, and the bases of these classes.
    picks_methods: HashMap<Id, String>,
    /// Some code asks a class for its subclasses.
    asks_for_subclasses: bool,
    answers: HashMap<Id, Answer>,
    /// Used by name, but the definition around it has no answer yet.
    waiting: HashSet<Id>,
}

/// The answers, and the number of definitions that the public API lists.
pub(crate) struct Answers {
    pub by_id: HashMap<Id, Answer>,
    pub exported: usize,
}

/// Follow the references from every entry point.
pub(crate) fn answers(files: &[SourceFile], outside: &Outside) -> Answers {
    let mut graph = Graph::new(files, outside);
    let api = graph.public_api();
    let exported = api.len();
    let mut roots = graph.loaded(false);
    roots.extend(graph.with_methods(api));
    roots.extend(graph.ids().into_iter().filter(|id| {
        let definition = graph.definition(*id);
        let file = &files[id.0];
        // Nobody edits generated or copied code, so what it calls has to stay.
        let is_root = definition.implicit || file.reference_only;
        is_root && definition.parent.is_none() && !file.is_test
    }));
    let entry_points = outside.entry_points.iter();
    roots.extend(entry_points.flat_map(|point| graph.imported(point)));
    graph.mark(roots, &|_| Answer::Used);
    graph.mark_uncertain();
    graph.mark_tested();
    graph.mark_dead();
    Answers {
        by_id: graph.answers,
        exported,
    }
}

impl<'a> Graph<'a> {
    fn new(files: &'a [SourceFile], outside: &'a Outside) -> Self {
        let mut graph = Self {
            files,
            outside,
            by_name: HashMap::new(),
            by_alias: HashMap::new(),
            passed_on: HashMap::new(),
            uses: HashMap::new(),
            children: HashMap::new(),
            modules: files.iter().map(|file| file.module.as_str()).collect(),
            mixed_in: HashMap::new(),
            picks_methods: HashMap::new(),
            asks_for_subclasses: false,
            answers: HashMap::new(),
            waiting: HashSet::new(),
        };
        for id in graph.ids() {
            let definition = graph.definition(id);
            graph
                .by_name
                .entry(definition.name.as_str())
                .or_default()
                .push(id);
            if let Some(parent) = definition.parent {
                graph.children.entry((id.0, parent)).or_default().push(id);
            }
        }
        graph.note_aliases();
        for (f, file) in files.iter().enumerate() {
            for reference in &file.references {
                graph.asks_for_subclasses |= reference.to.name() == "__subclasses__";
                if let Some(by) = reference.by {
                    let targets = graph.resolve(f, &reference.to);
                    graph.uses.entry((f, by)).or_default().extend(targets);
                }
            }
        }
        graph.note_families();
        graph
    }

    /// `export { a as b }`, and `export { a } from './module'`
    fn note_aliases(&mut self) {
        for (f, file) in self.files.iter().enumerate() {
            let by_others = self.reason_to_import(file);
            let aliases = file.aliases.iter();
            let pairs = aliases.flat_map(|(outer, names)| names.iter().map(move |n| (outer, n)));
            for (outer, name) in pairs {
                let passed_on = self.passed_on_by(file, name);
                for id in passed_on.iter().filter(|_| by_others.is_some()) {
                    let reason = by_others.clone().unwrap_or_default();
                    self.passed_on.entry(*id).or_insert(reason);
                }
                if outer != name {
                    let ids = self.own(f, name).into_iter().chain(passed_on);
                    self.by_alias.entry(outer).or_default().extend(ids);
                }
            }
        }
    }

    /// The definitions of a file with this name that stand in nothing else.
    fn own(&self, f: usize, name: &str) -> Vec<Id> {
        let own = self.named(name).iter().copied();
        own.filter(|id| id.0 == f && self.parent(*id).is_none())
            .collect()
    }

    /// What a file imports under this name.
    fn passed_on_by(&self, file: &SourceFile, name: &str) -> Vec<Id> {
        let imports = file.imports.get(name).into_iter().flatten();
        let ids = imports.flat_map(|import| self.imported(import));
        // What a test passes on is still used by tests only.
        ids.filter(|id| !file.is_test || self.files[id.0].is_test)
            .collect()
    }

    /// Why code that this analysis cannot see may import the file.
    fn reason_to_import(&self, file: &SourceFile) -> Option<String> {
        let import = || format!("other projects can import it from `{}`", file.module);
        let loaded = file.loaded_by_name.clone();
        loaded.or_else(|| (file.in_program || file.all_public).then(import))
    }

    /// What a class says about its bases.
    fn note_families(&mut self) {
        for id in self.ids() {
            if self.definition(id).kind != Kind::Class {
                continue;
            }
            if let Some(line) = self.definition(id).picks_methods {
                let place = format!("`{}` in line {line}", self.definition(id).name);
                for class in self.all_bases(id).into_iter().chain([id]) {
                    let found = self.picks_methods.entry(class);
                    found.or_insert_with(|| place.clone());
                }
            }
            if let Some(outside) = self.outside_base(id, &mut HashSet::new()) {
                let name = &self.definition(id).name;
                for base in self.all_bases(id) {
                    let found = self.mixed_in.entry(base);
                    found.or_insert_with(|| (name.clone(), outside.clone()));
                }
            }
        }
    }

    fn ids(&self) -> Vec<Id> {
        let files = self.files.iter().enumerate();
        files
            .flat_map(|(f, file)| (0..file.definitions.len()).map(move |d| (f, d)))
            .collect()
    }

    fn definition(&self, (f, d): Id) -> &'a Definition {
        &self.files[f].definitions[d]
    }

    fn parent(&self, id: Id) -> Option<Id> {
        self.definition(id).parent.map(|parent| (id.0, parent))
    }

    fn children_of(&self, id: Id) -> &[Id] {
        self.children.get(&id).map_or(&[], Vec::as_slice)
    }

    fn named(&self, name: &str) -> &[Id] {
        self.by_name.get(name).map_or(&[], Vec::as_slice)
    }

    fn aliased(&self, name: &str) -> &[Id] {
        self.by_alias.get(name).map_or(&[], Vec::as_slice)
    }

    /// What code in other files can find under this name.
    fn top_level(&self, name: &str) -> Vec<Id> {
        let ids = self.named(name).iter().copied();
        ids.filter(|id| self.parent(*id).is_none() && !self.is_hidden(*id))
            .collect()
    }

    /// The language lets nobody outside the file, or its scope, use this name.
    fn is_hidden(&self, id: Id) -> bool {
        self.parent(id).is_none() && self.files[id.0].hides_names && !self.definition(id).public
    }

    fn is_same_scope(&self, one: usize, other: usize) -> bool {
        let (scope, others) = (&self.files[one].scope, &self.files[other].scope);
        one == other || scope.is_some() && scope == others
    }

    fn resolve(&self, f: usize, to: &Target) -> Vec<Id> {
        match to {
            // A function inside a function has no name outside it.
            Target::Member(name) => {
                let ids = self.named(name).iter().chain(self.aliased(name)).copied();
                let hidden = |id: &Id| self.is_hidden(*id) && !self.is_same_scope(f, id.0);
                ids.filter(|id| !self.is_local(*id) && !hidden(id))
                    .collect()
            }
            Target::Name(name) => self.resolve_name(f, name),
        }
    }

    fn resolve_name(&self, f: usize, name: &str) -> Vec<Id> {
        let file = &self.files[f];
        let mut found: Vec<Id> = self.named(name).to_vec();
        found.retain(|(other, _)| self.is_same_scope(f, *other));
        if let Some(imports) = file.imports.get(name) {
            found.extend(imports.iter().flat_map(|import| self.imported(import)));
        } else if found.is_empty() && file.star_import {
            found = self.top_level(name);
        }
        found
    }

    /// The module can be a package that only passes the name on. Then every definition of the
    /// name counts.
    fn imported(&self, import: &Import) -> Vec<Id> {
        let mut found = Vec::new();
        self.add_imported(import, &mut HashSet::new(), &mut found);
        found
    }

    fn add_imported(&self, import: &Import, seen: &mut HashSet<Import>, found: &mut Vec<Id>) {
        if !seen.insert(import.clone()) {
            return;
        }
        let all = self.top_level(&import.name);
        let is_here = |f: usize| Some(&self.files[f].module) == import.module.as_ref();
        let before = found.len();
        found.extend(all.iter().copied().filter(|id| is_here(id.0)));
        for f in (0..self.files.len()).filter(|f| is_here(*f)) {
            self.add_aliased(f, &import.name, seen, found);
        }
        if found.len() == before {
            found.extend(all);
            // Every module can have a `default`, so that name alone says nothing.
            if import.name != "default" {
                found.extend(self.aliased(&import.name));
            }
        }
    }

    /// `export { a as b }` in this file, where `a` can come from a third one.
    fn add_aliased(&self, f: usize, name: &str, seen: &mut HashSet<Import>, found: &mut Vec<Id>) {
        let file = &self.files[f];
        for inner in file.aliases.get(name).into_iter().flatten() {
            found.extend(self.own(f, inner));
            for passed_on in file.imports.get(inner).into_iter().flatten() {
                self.add_imported(passed_on, seen, found);
            }
        }
    }

    fn is_local(&self, id: Id) -> bool {
        self.parent(id)
            .is_some_and(|parent| self.definition(parent).kind != Kind::Class)
    }

    /// What runs when the files are loaded: the tests, or everything else.
    fn loaded(&self, tests: bool) -> Vec<Id> {
        let files = self.files.iter().enumerate();
        files
            .filter(|(_, file)| file.is_test == tests)
            .flat_map(|(f, file)| {
                let references = file.references.iter().filter(|r| r.by.is_none());
                references.flat_map(move |r| self.resolve(f, &r.to))
            })
            .collect()
    }

    /// The definitions that the project offers to other projects.
    fn public_api(&self) -> HashSet<Id> {
        let mut api = HashSet::new();
        for (f, file) in self.files.iter().enumerate() {
            if file.is_test {
                continue;
            }
            api.extend(file.exports.iter().flat_map(|to| self.resolve(f, to)));
            let public_names = |module: usize| {
                let file = &self.files[module];
                let ids = (0..file.definitions.len()).map(move |d| (module, d));
                ids.filter(|id| self.parent(*id).is_none() && self.definition(*id).public)
            };
            if file.all_public {
                api.extend(public_names(f));
            }
            for (other, module) in self.files.iter().enumerate() {
                if file.export_modules.contains(&module.module) {
                    api.extend(public_names(other));
                }
            }
        }
        api
    }

    /// `api` and the public methods of its classes, inherited ones included.
    fn with_methods(&self, api: HashSet<Id>) -> Vec<Id> {
        let mut found = HashSet::new();
        let mut open: Vec<Id> = api.into_iter().collect();
        while let Some(id) = open.pop() {
            if !found.insert(id) || self.definition(id).kind != Kind::Class {
                continue;
            }
            let methods = self.children_of(id).iter().copied();
            open.extend(methods.filter(|child| self.definition(*child).public));
            open.extend(self.bases(id));
        }
        found.into_iter().collect()
    }

    /// The base classes that the project itself defines.
    fn bases(&self, id: Id) -> Vec<Id> {
        let bases = self.definition(id).bases.iter();
        bases.flat_map(|base| self.base(id, base)).collect()
    }

    /// `from pdb import Pdb`, in a project that has its own `Pdb` but no module `pdb`.
    fn is_imported_from_outside(&self, f: usize, name: &str) -> bool {
        let is_outside = |import: &Import| {
            let module = import.module.as_ref();
            module.is_some_and(|module| !self.modules.contains(module.as_str()))
        };
        let imports = self.files[f].imports.get(name);
        imports.is_some_and(|imports| imports.iter().all(is_outside))
    }

    fn base(&self, id: Id, base: &Base) -> Vec<Id> {
        // `migrations.Migration`, after `from django.db import migrations`
        let first = base.module.as_ref().unwrap_or(&base.name);
        if self.is_imported_from_outside(id.0, first) {
            return Vec::new();
        }
        let mut found = match &base.module {
            None => self.resolve(id.0, &Target::Name(base.name.clone())),
            Some(module) => self.offered_by(module, &base.name),
        };
        found.retain(|base| *base != id && self.definition(*base).kind == Kind::Class);
        found
    }

    /// `module.name`. A package passes on what its modules define.
    fn offered_by(&self, module: &str, name: &str) -> Vec<Id> {
        if !self.modules.contains(module) {
            return Vec::new();
        }
        let mut found = self.top_level(name);
        let here = |(f, _): &Id| self.files[*f].module == *module;
        if found.iter().any(here) {
            found.retain(here);
        }
        found
    }

    /// Give each of `ids`, and all that they use, an answer, unless it has one already. What is
    /// inside a definition gets one only after the definition itself.
    fn mark(&mut self, ids: Vec<Id>, answer: &dyn Fn(Id) -> Answer) {
        let mut open = ids;
        while let Some(id) = open.pop() {
            if self.answers.contains_key(&id) {
                continue;
            }
            let parent = self.parent(id);
            if parent.is_some_and(|parent| !self.answers.contains_key(&parent)) {
                self.waiting.insert(id);
                continue;
            }
            self.answers.insert(id, answer(id));
            open.extend(self.uses.get(&id).into_iter().flatten().copied());
            let children = self.children_of(id).iter().copied();
            open.extend(
                children.filter(|child| {
                    self.waiting.contains(child) || self.definition(*child).implicit
                }),
            );
        }
    }

    /// The items that something may use which this analysis cannot see, and all that they use.
    fn mark_uncertain(&mut self) {
        loop {
            let seeds: Vec<(Id, String)> = self
                .ids()
                .into_iter()
                .filter(|id| !self.files[id.0].is_test && self.is_next(*id))
                .filter_map(|id| Some((id, self.doubt(id)?)))
                .collect();
            if seeds.is_empty() {
                return;
            }
            for (seed, reason) in seeds {
                let name = &self.definition(seed).name;
                let used = format!("only `{name}` uses it, and that may be unused itself");
                self.mark(vec![seed], &|id| {
                    Answer::Uncertain(if id == seed { &reason } else { &used }.clone())
                });
            }
        }
    }

    /// No answer yet, although the definition around it has one.
    fn is_next(&self, id: Id) -> bool {
        let parent = self.parent(id);
        !self.answers.contains_key(&id)
            && parent.is_none_or(|parent| self.answers.contains_key(&parent))
    }

    /// Why this definition may be in use although no code names it.
    fn doubt(&self, id: Id) -> Option<String> {
        let definition = self.definition(id);
        if definition.hook.is_some() {
            return definition.hook.clone();
        }
        if self.is_local(id) {
            return None;
        }
        let is_sealed = self.is_hidden(id) && self.files[id.0].sealed;
        let by_name = (!is_sealed).then(|| self.doubt_of_name(&definition.name));
        by_name
            .flatten()
            .or_else(|| self.doubt_of_kind(id, definition.kind))
            .or_else(|| self.listed_with_its_module(id))
            .or_else(|| self.doubt_of_file(id))
    }

    fn doubt_of_kind(&self, id: Id, kind: Kind) -> Option<String> {
        match kind {
            // `class Meta` inside a class is for its base class to read.
            Kind::Class => self.doubt_of_class(id).or_else(|| self.doubt_of_method(id)),
            Kind::Method => self.doubt_of_method(id),
            Kind::Function => None,
        }
    }

    /// A string or a file that is no code has the name, or a part of it.
    fn doubt_of_name(&self, name: &str) -> Option<String> {
        if let Some(place) = self.outside.mentions.get(name) {
            return Some(format!("{place} names it"));
        }
        let mut prefixes = self.outside.prefixes.iter();
        let mut suffixes = self.outside.suffixes.iter();
        let (part, place) = prefixes
            .find(|(part, _)| name.starts_with(part))
            .or_else(|| suffixes.find(|(part, _)| name.ends_with(part)))?;
        Some(format!("{place} builds names with `{part}`"))
    }

    /// Something outside may load the file, and use what is public in it.
    fn doubt_of_file(&self, id: Id) -> Option<String> {
        let (file, definition) = (&self.files[id.0], self.definition(id));
        if definition.parent.is_some() || !definition.public {
            return None;
        }
        let loaded = self.reason_to_import(file);
        loaded.or_else(|| self.passed_on.get(&id).cloned())
    }

    fn listed_with_its_module(&self, id: Id) -> Option<String> {
        let place = self.outside.listed_modules.get(&self.files[id.0].module)?;
        self.definition(id)
            .public
            .then(|| format!("{place} asks for the contents of its module"))
    }

    fn doubt_of_class(&self, id: Id) -> Option<String> {
        // The decorator of a method runs when the class is defined.
        let children = self
            .children_of(id)
            .iter()
            .map(|child| self.definition(*child));
        if let Some((name, hook)) = children
            .filter_map(|child| Some((&child.name, child.hook.as_ref()?)))
            .next()
        {
            return Some(format!("its method `{name}`: {hook}"));
        }
        if !self.outside.bases_know_subclasses {
            return None;
        }
        if let Some(base) = self.outside_base(id, &mut HashSet::new()) {
            return Some(format!(
                "it extends `{base}`, which may know its subclasses"
            ));
        }
        let bases = self.all_bases(id);
        if let Some(walk) = self
            .outside
            .walks_modules
            .as_ref()
            .filter(|_| !bases.is_empty())
        {
            return Some(format!("{walk} goes through the classes of a module"));
        }
        let registers = |base: &Id| {
            let children = self.children_of(*base).iter();
            self.definition(*base).hook.is_some()
                || children
                    .copied()
                    .any(|child| self.definition(child).name == "__init_subclass__")
        };
        (bases.iter().any(registers) || self.asks_for_subclasses && !bases.is_empty())
            .then(|| "its base class may know its subclasses".to_string())
    }

    /// The base classes at any distance.
    fn all_bases(&self, id: Id) -> HashSet<Id> {
        let mut found = HashSet::new();
        let mut open = self.bases(id);
        while let Some(base) = open.pop() {
            if found.insert(base) {
                open.extend(self.bases(base));
            }
        }
        found
    }

    fn doubt_of_method(&self, id: Id) -> Option<String> {
        let class = self.parent(id)?;
        self.doubt_of_all_methods(class)
            .or_else(|| self.doubt_of_protocol(id))
            .or_else(|| self.doubt_of_public_method(id, class))
    }

    /// Why something may call any method of this class.
    fn doubt_of_all_methods(&self, class: Id) -> Option<String> {
        let name = &self.definition(class).name;
        if let Some(hook) = &self.definition(class).hook {
            return Some(format!("a method of `{name}`: {hook}"));
        }
        if let Some(base) = self.outside_base(class, &mut HashSet::new()) {
            return Some(format!("`{name}` extends `{base}`, which may call it"));
        }
        let mut family = self.all_bases(class);
        family.insert(class);
        // The first one, so that every run gives the same reason.
        let picks = family
            .iter()
            .filter(|id| self.picks_methods.contains_key(*id));
        if let Some(place) = picks.min().and_then(|id| self.picks_methods.get(id)) {
            return Some(format!("{place} takes a method by a computed name"));
        }
        if let Some((mixed, base)) = self.mixed_in.get(&class) {
            return Some(format!(
                "`{mixed}` also extends `{base}`, which may call it"
            ));
        }
        let is_unwritten = |child: &Id| self.definition(*child).unwritten;
        let is_open = is_unwritten(&class) || self.children_of(class).iter().any(is_unwritten);
        (is_open && self.files[class.0].importable)
            .then(|| format!("other projects can write the rest of `{name}`"))
    }

    /// Many classes with a method that nothing calls: something outside may ask for it.
    fn doubt_of_protocol(&self, id: Id) -> Option<String> {
        let same = self.named(&self.definition(id).name).iter();
        let classes = same
            .filter(|id| self.definition(**id).kind == Kind::Method && !self.files[id.0].is_test);
        let classes = classes.count();
        (classes >= CLASSES_OF_A_PROTOCOL)
            .then(|| format!("{classes} classes have it, so another library may call it"))
    }

    /// A public class can inherit the method from a private one.
    fn doubt_of_public_method(&self, id: Id, class: Id) -> Option<String> {
        if !self.definition(id).public {
            return None;
        }
        if let Some(walk) = &self.outside.walks_classes {
            return Some(format!("{walk} goes through the methods of a class"));
        }
        let name = &self.definition(class).name;
        self.files[id.0]
            .importable
            .then(|| format!("a public method of `{name}`, which other projects can import"))
    }

    /// A base class, at any distance, that the project does not define.
    fn outside_base(&self, id: Id, seen: &mut HashSet<Id>) -> Option<String> {
        if !seen.insert(id) {
            return None;
        }
        self.definition(id).bases.iter().find_map(|base| {
            if self.files[id.0].replaced.contains(&base.name) {
                return Some(base.name.clone());
            }
            let bases = self.base(id, base);
            if bases.is_empty() {
                return (!base.plain).then(|| base.name.clone());
            }
            bases.iter().find_map(|base| self.outside_base(*base, seen))
        })
    }

    /// What only tests reach. Code of the tests themselves is in use then.
    fn mark_tested(&mut self) {
        let mut roots = self.loaded(true);
        roots.extend(self.ids().into_iter().filter(|id| {
            let (file, definition) = (&self.files[id.0], self.definition(*id));
            // A runner loads the file and takes what it exports.
            let is_offered = self.passed_on.contains_key(id)
                || file.loaded_by_name.is_some()
                    && definition.public
                    && definition.parent.is_none();
            let is_named = self.outside.named_in_tests.contains(&definition.name);
            let is_open = definition.implicit || definition.hook.is_some();
            file.is_test && (is_open || is_named || is_offered)
        }));
        let files = self.files;
        self.mark(roots, &|(f, _)| {
            if files[f].is_test {
                Answer::Used
            } else {
                Answer::Dead("Only tests use it".to_string())
            }
        });
    }

    fn mark_dead(&mut self) {
        let mut user: HashMap<Id, Id> = HashMap::new();
        for id in self.ids() {
            if !self.answers.contains_key(&id) {
                for used in self.uses.get(&id).into_iter().flatten() {
                    if *used != id && self.parent(*used) != Some(id) {
                        user.entry(*used).or_insert(id);
                    }
                }
            }
        }
        for id in self.ids() {
            if !self.answers.contains_key(&id) {
                let reason = user.get(&id).map_or_else(
                    || "No code uses it".to_string(),
                    |by| {
                        format!(
                            "Only `{}` uses it, which is unused",
                            self.definition(*by).name
                        )
                    },
                );
                self.answers.insert(id, Answer::Dead(reason));
            }
        }
    }
}

impl Target {
    fn name(&self) -> &str {
        match self {
            Self::Name(name) | Self::Member(name) => name,
        }
    }
}

#[cfg(all(test, feature = "cpp-ast"))]
mod c_tests;
#[cfg(all(test, feature = "go-ast"))]
mod go_tests;
#[cfg(all(test, feature = "lua-ast"))]
mod lua_tests;
#[cfg(all(test, feature = "python-ast"))]
mod python_tests;
#[cfg(all(test, feature = "typescript-ast"))]
mod script_tests;
