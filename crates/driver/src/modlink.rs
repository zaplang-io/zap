//! Zap-to-Zap module & package imports — the driver's module linker
//! (I#283, D-0081).
//!
//! Today the compiler reads a single entry file. This module turns the entry
//! into a *program*: it discovers the import graph, parses each module once,
//! enforces the module rules (declaration-only non-entry modules, `_`-privacy,
//! no import cycles), and **merges** the whole graph into one AST [`Module`]
//! with module-qualified symbols — so the existing single-module
//! lower → codegen → link path (and the AOT single-LLVM-module invariant, which
//! keeps the D-0080 REPL/JIT internal-linkage behaviour out of scope) is reused
//! unchanged.
//!
//! Resolution (D-0081), by the import path's leading segment, in precedence
//! order:
//!   1. a compiler-known **stdlib** module (`math`, `os`, …) — left to the
//!      existing built-in handling, never resolved to a file; `import python`
//!      is untouched.
//!   2. a **dependency** logical name — resolved through `zenv`: the package
//!      lives at `<pkg_root>/<name>` and the module is `<pkg_root>/<name>/src/…`
//!      (Stage B); the remaining path segments map inside the package's `src/`,
//!      and a bare `import <name>` selects `src/<name>.zap`.
//!      *Self-reference exception (I#1697):* when the importing file lives inside
//!      this very package's own `src/` (its first segment names the package's own
//!      directory), the full dotted path is kept — `<name>.<sub>` →
//!      `src/<name>/<sub>.zap` — so the package reaches a nested submodule it
//!      ships exactly as it does standalone (tier 3), rather than having the
//!      leading `<name>` stripped to `src/<sub>.zap`.
//!   3. a **local** module — resolved relative to the *importing* file's own
//!      package source root: `a` → `<root>/a.zap`, `a.b` → `<root>/a/b.zap`
//!      (Stage A). For the entry file `<root>` is its own directory.
//!
//! Module identity is per loaded file (not per dotted path), so two packages may
//! each contain a module of the same path without colliding; mangle prefixes are
//! keyed by the loaded-module index.

use std::collections::HashMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use zapc_diag::ErrorCode;
use zapc_syntax::ast::{CfgArch, Expr, Import, Item, Module, Stmt};
use zapc_syntax::cfg::Target;
use zapc_syntax::span::Span;

mod rewrite;

/// A diagnostic raised by the module linker, carrying the source file it refers
/// to so multi-file programs report precise locations.
#[derive(Debug)]
pub struct ModDiag {
    pub code: ErrorCode,
    pub message: String,
    pub span: Span,
    pub file: String,
}

/// A module after parsing + cfg resolution, before merging.
struct SrcModule {
    /// Dotted module path as written at the import that first loaded it
    /// (`a`, `a.b`, a dependency's `<name>…`); `<entry>` for the entry module.
    path: String,
    /// Mangle prefix for this module's top-level symbols (empty for the entry).
    prefix: String,
    file: String,
    source: std::sync::Arc<str>,
    /// The package source root this module lives in — the directory its own
    /// sibling (`local`) imports resolve against. The entry's is its directory;
    /// a dependency module's is `<pkg_root>/<name>/src`.
    src_root: PathBuf,
    ast: Module,
    is_entry: bool,
}

/// One resolved `import` edge: the name it binds and the loaded-module index it
/// points at.
struct Edge {
    bound: String,
    target: usize,
    span: Span,
}

/// A raw (unresolved) import scanned from a parsed module.
struct RawImport {
    bound: String,
    path: String,
    span: Span,
}

/// The public view of a target module needed to resolve a qualified access.
struct ModuleFacts {
    prefix: String,
    /// All top-level symbol names this module declares (public and private).
    symbols: HashSet<String>,
}

/// A linked program: the single merged, import-qualified [`Module`] plus the
/// **entry** module's import alias → target mangle-prefix map. The map lets the
/// decorator desugar (which runs after the import statements are consumed)
/// resolve an imported-package dotted-decorator receiver — `@factory.command`,
/// where `factory` is an imported module, not a local value (#1519). An ordinary
/// expression `factory.command(x)` is rewritten to the mangled symbol during the
/// merge, but a decorator name is a plain string that the merge does not touch,
/// so the desugar needs the alias→prefix map to resolve it the same way.
pub struct Linked {
    pub module: Module,
    pub import_prefixes: HashMap<String, String>,
    pub sources: Vec<zapc_sema::ModuleSource>,
}

/// Load the program rooted at `entry_path`, resolving dependency imports through
/// the active `zenv` search paths (D-0052). Returns the single merged, qualified
/// [`Module`], or the linker diagnostics.
///
/// The production front-end uses [`load_program_linked`] (it also needs the
/// import alias→prefix map, #1519); this Module-only convenience is retained for
/// the module-linker's own unit tests, which assert on the merged AST alone.
#[cfg(test)]
pub fn load_program(entry_path: &str, target: &Target) -> Result<Module, Vec<ModDiag>> {
    let pkg_roots = zapc_pkg::zenv::module_search_paths_from_env();
    load_program_with(entry_path, target, pkg_roots)
}

/// Like [`load_program`], but with explicit dependency package-search roots (each
/// a directory containing `<name>/src/…`). Used by tests to avoid touching the
/// process environment.
#[cfg(test)]
pub fn load_program_with(
    entry_path: &str,
    target: &Target,
    pkg_roots: Vec<PathBuf>,
) -> Result<Module, Vec<ModDiag>> {
    load_program_linked(entry_path, target, pkg_roots).map(|l| l.module)
}

/// Like [`load_program_with`], but also returns the entry module's import
/// alias → target mangle-prefix map (see [`Linked`]). The driver front-end uses
/// this so the decorator desugar can resolve an imported-package dotted-decorator
/// receiver (#1519).
pub fn load_program_linked(
    entry_path: &str,
    target: &Target,
    pkg_roots: Vec<PathBuf>,
) -> Result<Linked, Vec<ModDiag>> {
    let mut loader = Loader::new(target, pkg_roots);
    let merged = loader.run(entry_path);
    if loader.diags.is_empty() {
        match merged {
            Some(module) => Ok(Linked {
                module,
                import_prefixes: std::mem::take(&mut loader.entry_import_prefixes),
                sources: loader
                    .modules
                    .iter()
                    .map(|m| zapc_sema::ModuleSource {
                        prefix: m.prefix.clone(),
                        file: m.file.clone(),
                        source: m.source.clone(),
                    })
                    .collect(),
            }),
            None => Err(Vec::new()),
        }
    } else {
        Err(loader.diags)
    }
}

struct Loader<'t> {
    target: &'t Target,
    /// Dependency package-search roots (`$ZAP_ZENV/pkg`, …): a dependency
    /// `<name>` is the directory `<root>/<name>`.
    pkg_roots: Vec<PathBuf>,
    /// Canonical file path -> loaded module index, so each file loads once.
    loaded: HashMap<PathBuf, usize>,
    modules: Vec<SrcModule>,
    /// Raw imports scanned from each module, parallel to `modules`.
    raw: Vec<Vec<RawImport>>,
    /// Resolved import edges per module, parallel to `modules`.
    edges: Vec<Vec<Edge>>,
    /// The entry module's import alias → target mangle-prefix map, captured
    /// during [`Loader::merge`] (where the alias→module resolution lives, before
    /// the import statements are consumed). Used by the decorator desugar to
    /// resolve an imported-package dotted-decorator receiver (#1519).
    entry_import_prefixes: HashMap<String, String>,
    diags: Vec<ModDiag>,
}

impl<'t> Loader<'t> {
    fn new(target: &'t Target, pkg_roots: Vec<PathBuf>) -> Self {
        Loader {
            target,
            pkg_roots,
            loaded: HashMap::new(),
            modules: Vec::new(),
            raw: Vec::new(),
            edges: Vec::new(),
            entry_import_prefixes: HashMap::new(),
            diags: Vec::new(),
        }
    }

    fn run(&mut self, entry_path: &str) -> Option<Module> {
        let entry = PathBuf::from(entry_path);
        let root = entry.parent().map(Path::to_path_buf).unwrap_or_default();
        let entry_idx = self.load_file(&entry, "<entry>", root, true)?;
        // BFS the import graph, resolving each edge to a loaded-module index.
        let mut queue = vec![entry_idx];
        while let Some(idx) = queue.pop() {
            let importer_root = self.modules[idx].src_root.clone();
            let raw: Vec<(String, String, Span)> = self.raw[idx]
                .iter()
                .map(|r| (r.bound.clone(), r.path.clone(), r.span))
                .collect();
            let file = self.modules[idx].file.clone();
            for (bound, path, span) in raw {
                let Some((target_file, dep_src_root)) =
                    self.resolve_import(&importer_root, &path, span, &file)
                else {
                    continue; // diagnostic already pushed (or stdlib: skipped)
                };
                let canon = canonical(&target_file);
                let tidx = match self.loaded.get(&canon) {
                    Some(&i) => i,
                    None => {
                        let root = dep_src_root.unwrap_or_else(|| importer_root.clone());
                        match self.load_file(&target_file, &path, root, false) {
                            Some(i) => {
                                queue.push(i);
                                i
                            }
                            None => continue,
                        }
                    }
                };
                self.edges[idx].push(Edge {
                    bound,
                    target: tidx,
                    span,
                });
            }
        }
        if self.diags.is_empty() {
            self.detect_cycles();
        }
        if self.diags.is_empty() {
            self.check_toplevel_statements();
        }
        if !self.diags.is_empty() {
            return None;
        }
        Some(self.merge())
    }

    /// Resolve one import path from a module whose own package source root is
    /// `importer_root`. Returns the target file and, when it is a dependency
    /// module, that dependency's own source root. `None` means either a stdlib
    /// import (skipped, no diagnostic) or an unresolved one (diagnostic pushed).
    fn resolve_import(
        &mut self,
        importer_root: &Path,
        path: &str,
        span: Span,
        file: &str,
    ) -> Option<(PathBuf, Option<PathBuf>)> {
        let first = path.split('.').next().unwrap_or(path);
        // (0) architecture-gated `arch.*` intrinsics module (I#139 Tier 2,
        // D-0199): a built-in that compiles ONLY into a build whose target is
        // that architecture — D-0079's "no silent fallback" rule. Importing it
        // off-target is a hard error (ZAP3019). It is still a built-in (returns
        // `None`, no file), so after the diagnostic the import links no module;
        // the right way to carry both arches in one source is a `when target.*`
        // cfg guard, which resolves (and removes) the dead arm before this runs.
        if let Some(want) = zapc_syntax::arch::arch_submodule(path) {
            if self.target.arch != Some(want) {
                let arch_disp = |a: Option<CfgArch>| match a {
                    Some(CfgArch::X86_64) => "x86-64",
                    Some(CfgArch::Aarch64) => "aarch64",
                    None => "another architecture",
                };
                self.diag(
                    ErrorCode::ZAP3019,
                    format!(
                        "cannot `import {path}`: it compiles only when the build targets \
                         {}, but this build targets {}. Guard it with `when target.arch == \
                         .{}:` (there is no silent fallback).",
                        arch_disp(Some(want)),
                        arch_disp(self.target.arch),
                        match want {
                            CfgArch::X86_64 => "x86_64",
                            CfgArch::Aarch64 => "aarch64",
                        },
                    ),
                    span,
                    file,
                );
            }
            return None;
        }
        // (1) stdlib. A bare `import <name>` whose leading segment is a built-in
        // module is left to the built-in handling (member access resolves by the
        // literal module name; the import line is optional — I#70/I#121). A
        // *dotted* path under a stdlib name, however, is only valid for the
        // architecture intrinsics submodules (`arch.x86_64`/`arch.aarch64`,
        // already handled at (0) above). Every other dotted path does not name a
        // real stdlib submodule, so it is a located error here (#2078) rather
        // than being silently accepted and then providing nothing. The stdlib
        // name takes precedence over a same-named local file (D-0081), so when
        // such a file exists the message says so explicitly.
        if zapc_sema::is_builtin_module(first) {
            // `import concurrent.futures` (#2072): the Python spelling of the
            // `concurrent` futures surface. It is the built-in `concurrent`
            // module; `concurrent.futures.X` is rewritten to `concurrent.X` when
            // the module is linked (see `rewrite::Rewriter`).
            if path == first || path == "concurrent.futures" {
                return None;
            }
            let local: PathBuf = {
                let rel: PathBuf = path.split('.').collect();
                importer_root.join(rel).with_extension("zap")
            };
            let msg = if local.exists() {
                format!(
                    "cannot `import {path}`: `{first}` is a built-in stdlib module and takes \
                     precedence over the local file `{}` (D-0081). A stdlib module has no \
                     importable submodule, so `{path}` resolves to nothing; rename the local \
                     module tree so its leading segment is not the stdlib name `{first}`.",
                    local.display()
                )
            } else {
                format!(
                    "cannot `import {path}`: `{first}` is a built-in stdlib module and has no \
                     submodule `{path}`. Write `import {first}` and access members as \
                     `{first}.<name>`."
                )
            };
            self.diag(ErrorCode::ZAP3010, msg, span, file);
            return None;
        }
        // (1b) bundled pure-Zap stdlib module (Option B, a D-0081 extension): a
        // blessed in-language module whose Zap source ships embedded in the
        // compiler, resolved by name with no file / `zenv` lookup. Checked before
        // dependencies so a bundled name is never shadowed by a same-named
        // package. Bare `import <name>` only — a bundled module is a single file,
        // so a dotted `import <name>.sub` falls through to the dependency / local
        // tiers (and their "cannot find module" diagnostic).
        if path == first && crate::bundled_stdlib::is_bundled(first) {
            return Some((
                PathBuf::from(crate::bundled_stdlib::synthetic_path(first)),
                None,
            ));
        }
        // (2) dependency package (D-0052): `<pkg_root>/<first>` is a directory.
        for pkg_root in &self.pkg_roots {
            let pkg_dir = pkg_root.join(first);
            if !pkg_dir.is_dir() {
                continue;
            }
            let dep_src = pkg_dir.join("src");
            // Self-reference (#1697): the importing file lives inside *this*
            // package's own `src/`, so the leading segment names the package's
            // own directory. Resolve the full dotted path under `src/` exactly as
            // the package does standalone (tier 3) — `<name>.<sub>` ->
            // `src/<name>/<sub>.zap` — so a nested submodule the package ships
            // (and imports from its own code) is reachable when the package is
            // pulled in as a dependency. Stripping the `<name>` prefix here would
            // look for `src/<sub>.zap` and miss the nested module.
            if canonical(&dep_src) == canonical(importer_root) {
                let rel: PathBuf = path.split('.').collect();
                let f = dep_src.join(rel).with_extension("zap");
                if f.exists() {
                    return Some((f, Some(dep_src)));
                }
                self.diag(
                    ErrorCode::ZAP3010,
                    format!(
                        "cannot find module `{path}` in package `{first}` (looked for `{}`)",
                        f.display()
                    ),
                    span,
                    file,
                );
                return None;
            }
            // The remaining segments map inside the package's `src/`; a bare
            // `import <name>` selects `src/<name>.zap`.
            let rest = path.strip_prefix(first).unwrap_or("");
            let rest = rest.strip_prefix('.').unwrap_or(rest);
            let within = if rest.is_empty() { first } else { rest };
            let rel: PathBuf = within.split('.').collect();
            let f = dep_src.join(rel).with_extension("zap");
            if f.exists() {
                return Some((f, Some(dep_src)));
            }
            self.diag(
                ErrorCode::ZAP3010,
                format!(
                    "cannot find module `{path}` in dependency `{first}` (looked for `{}`)",
                    f.display()
                ),
                span,
                file,
            );
            return None;
        }
        // (3) local module relative to the importing file's package root.
        let rel: PathBuf = path.split('.').collect();
        let f = importer_root.join(&rel).with_extension("zap");
        if f.exists() {
            return Some((f, None));
        }
        self.diag(
            ErrorCode::ZAP3010,
            format!("cannot find module `{path}` (looked for `{}`)", f.display()),
            span,
            file,
        );
        None
    }

    /// Parse + cfg-resolve a file, record it (with its package source root), and
    /// return its module index. Lex/parse errors are collected and reported.
    fn load_file(
        &mut self,
        file: &Path,
        path: &str,
        src_root: PathBuf,
        is_entry: bool,
    ) -> Option<usize> {
        let canon = canonical(file);
        if let Some(&idx) = self.loaded.get(&canon) {
            return Some(idx);
        }
        let file_label = file.display().to_string();
        // A bundled pure-Zap stdlib module (Option B) sources its text from the
        // compiler-embedded registry, not the filesystem; its `file` is a
        // synthetic label, never a real path.
        let src = if let Some(embedded) = crate::bundled_stdlib::source_for_label(&file_label) {
            embedded.to_string()
        } else {
            match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => {
                    self.diag(
                        ErrorCode::ZAP3010,
                        format!("cannot read module `{path}`: {e}"),
                        Span::new(0, 0),
                        &file_label,
                    );
                    return None;
                }
            }
        };
        let (mut ast, perrs, lerrs) = zapc_syntax::parser::parse_str(&src);
        zapc_syntax::cfg::resolve_cfg(&mut ast, self.target);
        let mut had_err = false;
        for e in &lerrs {
            self.diag(e.code, e.message.clone(), e.span, &file_label);
            had_err = true;
        }
        for e in &perrs {
            self.diag(e.code, e.message.clone(), e.span, &file_label);
            had_err = true;
        }
        if had_err {
            return None;
        }
        let idx = self.modules.len();
        // Unique, collision-free prefix per loaded module (entry keeps names).
        let prefix = if is_entry {
            String::new()
        } else {
            format!("__zm{idx}_{}__", sanitize(path))
        };
        let raw = collect_imports(&ast);
        self.modules.push(SrcModule {
            path: path.to_string(),
            prefix,
            file: file_label,
            source: src.into(),
            src_root,
            ast,
            is_entry,
        });
        self.raw.push(raw);
        self.edges.push(Vec::new());
        self.loaded.insert(canon, idx);
        Some(idx)
    }

    /// Reject import cycles (D-0081): a DFS back-edge over the resolved graph.
    fn detect_cycles(&mut self) {
        let n = self.modules.len();
        let adj: Vec<Vec<usize>> = self
            .edges
            .iter()
            .map(|es| es.iter().map(|e| e.target).collect())
            .collect();
        let mut color = vec![0u8; n]; // 0 white, 1 gray, 2 black
        let mut path: Vec<usize> = Vec::new();
        for start in 0..n {
            if color[start] == 0 {
                if let Some(cycle) = dfs_cycle(start, &adj, &mut color, &mut path) {
                    let names: Vec<String> = cycle
                        .iter()
                        .map(|&i| self.modules[i].display_name())
                        .collect();
                    let last = *cycle.last().unwrap();
                    let first = cycle[0];
                    let (span, file) = self.edges[last]
                        .iter()
                        .find(|e| e.target == first)
                        .map(|e| (e.span, self.modules[last].file.clone()))
                        .unwrap_or((Span::new(0, 0), self.modules[last].file.clone()));
                    self.diag(
                        ErrorCode::ZAP3011,
                        format!(
                            "circular import: {} -> {}",
                            names.join(" -> "),
                            self.modules[first].display_name()
                        ),
                        span,
                        &file,
                    );
                    return;
                }
            }
        }
    }

    /// Top-level executable statements are rejected in every module (D-0081,
    /// ticket #459). A compiled Zap program runs from `def main()`; a bare
    /// statement at module scope never lowers to code (the IR carries no
    /// top-level landing spot for one — it is silently dropped), so it is an
    /// error rather than a no-op, in the entry module (ZAP3016) and imported
    /// modules alike (ZAP3014, which also keeps them declaration-only).
    ///
    /// These constructs are admitted at module scope and skipped here:
    ///   * a **module docstring** (D-0041): a bare, non-f-string string literal
    ///     carries no behaviour;
    ///   * a **module-level single-name declaration** — `const T NAME = expr`
    ///     (immutable, D-0112 / #658 Phase 1) or `T NAME = expr` (mutable,
    ///     D-0112 / #662 Phase 2): persistent module state, initialized once
    ///     before `main`. Lowering turns it into a module global (see
    ///     `zapc_ir`), so — unlike a bare statement — it does lower to code.
    ///     Constness only governs reassignment (sema, ZAP3017), not admission.
    ///
    /// A module-level **tuple-destructuring** declaration (`T a, b = expr`, const
    /// or not) is not supported: each binding must be declared on its own line.
    /// It gets its own diagnostic (ZAP3018) rather than the blanket
    /// executable-statement code.
    fn check_toplevel_statements(&mut self) {
        let mut found = Vec::new();
        for m in &self.modules {
            for item in &m.ast.items {
                if let Item::Stmt(st) = item {
                    if is_doc_stmt(st) {
                        continue;
                    }
                    // A single-name module-level declaration-with-initializer is
                    // persistent module state (D-0112): `const T NAME = expr`
                    // (immutable, #658 Phase 1) or `T NAME = expr` (mutable, #662
                    // Phase 2). Both are admitted; constness only governs whether
                    // the binding may later be reassigned (sema, ZAP3017).
                    if matches!(st, Stmt::Let { .. }) {
                        continue;
                    }
                    // A module-level tuple-destructuring declaration (`T a, b =
                    // expr`, const or not) is not supported — each binding must be
                    // declared on its own line (ZAP3018).
                    let code = if matches!(st, Stmt::LetTuple { .. }) {
                        ErrorCode::ZAP3018
                    } else if m.is_entry {
                        ErrorCode::ZAP3016
                    } else {
                        ErrorCode::ZAP3014
                    };
                    found.push((code, stmt_span(st), m.file.clone()));
                }
            }
        }
        for (code, span, file) in found {
            let message = if code == ErrorCode::ZAP3018 {
                "module-level tuple-destructuring declaration is not supported: \
                 declare each binding on its own line (`T a = ...`) — only \
                 single-name module-level declarations (`const T NAME = expr` or \
                 `T NAME = expr`) are admitted at module scope"
                    .to_string()
            } else if code == ErrorCode::ZAP3016 {
                "top-level executable statement: a compiled program runs from \
                 `def main()`, so this would never run — move it (and any \
                 `@receiver.method(...)` decorator on a `def`) into `def main()` \
                 (a module-level `const` or mutable declaration is allowed)"
                    .to_string()
            } else {
                "top-level statements are not allowed in an imported module \
                 (only declarations, module-level `const`/mutable bindings, and a \
                 leading docstring); move executable code into a function the \
                 importer calls"
                    .to_string()
            };
            self.diag(code, message, span, &file);
        }
    }

    /// Import-topological module order for merging / eager global init (D-0112):
    /// a post-order DFS from the entry over the resolved import edges, so a
    /// module appears after every module it imports (its dependencies). The
    /// graph is acyclic here (cycles are rejected before merge, ZAP3011). Any
    /// module not reachable from the entry — there should be none, every loaded
    /// module was discovered by following imports from the entry — is appended in
    /// load order so nothing is dropped.
    fn init_order(&self) -> Vec<usize> {
        let n = self.modules.len();
        let mut visited = vec![false; n];
        let mut order = Vec::with_capacity(n);
        // Iterative post-order DFS: push a node, then its unvisited targets;
        // record the node once all its targets have been emitted.
        let mut stack: Vec<(usize, bool)> = vec![(0, false)];
        while let Some((node, expanded)) = stack.pop() {
            if expanded {
                order.push(node);
                continue;
            }
            if visited[node] {
                continue;
            }
            visited[node] = true;
            stack.push((node, true));
            for e in &self.edges[node] {
                if !visited[e.target] {
                    stack.push((e.target, false));
                }
            }
        }
        for (idx, done) in visited.iter().enumerate() {
            if !done {
                order.push(idx);
            }
        }
        order
    }

    /// Qualify every module's symbols and references, then concatenate into one
    /// AST module.
    fn merge(&mut self) -> Module {
        let facts: Vec<ModuleFacts> = self
            .modules
            .iter()
            .map(|m| ModuleFacts {
                prefix: m.prefix.clone(),
                symbols: top_level_symbols(&m.ast),
            })
            .collect();

        // Emit modules in import-topological order — a module after every module
        // it imports (D-0081 graph is acyclic; cycles are already rejected). This
        // makes the merged item list carry module-level declarations (const and
        // mutable, D-0112, #658/#662) in their eager init order: a dependency's
        // globals come
        // before a dependent's, and source order is preserved within a module.
        // Reordering is otherwise behaviour-neutral — every other top-level item
        // is a definition, not executed in order.
        let order = self.init_order();
        let mut items: Vec<Item> = Vec::new();
        let mut rw_diags: Vec<ModDiag> = Vec::new();
        // The entry module's `alias → target prefix` map, captured here (the one
        // place the alias→module resolution exists) for the decorator desugar's
        // imported-receiver resolution (#1519); stored on `self` after the loop.
        let mut entry_prefixes: HashMap<String, String> = HashMap::new();
        for idx in order {
            let m = &self.modules[idx];
            let aliases: HashMap<String, &ModuleFacts> = self.edges[idx]
                .iter()
                .map(|e| (e.bound.clone(), &facts[e.target]))
                .collect();
            if m.is_entry {
                entry_prefixes = aliases
                    .iter()
                    .map(|(alias, f)| (alias.clone(), f.prefix.clone()))
                    .collect();
            }
            let own = top_level_symbols(&m.ast);
            // Built-in stdlib import aliases (#2078, #2466): resolve `<alias>.X`
            // to `<module>.X` in the rewriter, so an alias reaches seam
            // constructors, seam annotation types and qualified exception types
            // exactly like the module name. `import concurrent.futures as cf`
            // aliases the flat `concurrent` surface (#2072). Only a single-segment
            // module path is rewritten (a dotted builtin path keeps its alias).
            let stdlib_aliases: HashMap<String, String> = m
                .ast
                .items
                .iter()
                .filter_map(|it| match it {
                    Item::Import(Import::Module {
                        path,
                        alias: Some(a),
                        ..
                    }) => {
                        if path == "concurrent.futures" {
                            Some((a.clone(), "concurrent".to_string()))
                        } else if !path.contains('.')
                            && zapc_syntax::arch::arch_submodule(path).is_none()
                            && zapc_sema::is_builtin_module(path)
                        {
                            Some((a.clone(), path.clone()))
                        } else {
                            None
                        }
                    }
                    _ => None,
                })
                .collect();
            let mut rw = rewrite::Rewriter {
                stdlib_aliases: &stdlib_aliases,
                prefix: &m.prefix,
                own: &own,
                aliases: &aliases,
                file: &m.file,
                diags: &mut rw_diags,
            };
            for item in &m.ast.items {
                // The linker consumes imports of user modules. Keep Python,
                // architecture and stdlib imports for alias resolution. Bare
                // stdlib imports also drive prelude discovery when a module's
                // only use is inside an f-string field (#2445).
                if let Item::Import(Import::Module { path, .. }) = item {
                    let is_arch = zapc_syntax::arch::arch_submodule(path).is_some();
                    if !is_arch
                        && !zapc_sema::is_builtin_module(path)
                        && path != "concurrent.futures"
                    {
                        continue;
                    }
                }
                let mut it = item.clone();
                // `import concurrent.futures [as cf]` is `import concurrent [as
                // cf]` (#2072), so an alias binds through the ordinary stdlib
                // alias machinery (#2078).
                if let Item::Import(Import::Module { path, alias, .. }) = &mut it {
                    if path == "concurrent.futures" {
                        *path = "concurrent".to_string();
                        *alias = None;
                    }
                }
                rw.item(&mut it);
                items.push(it);
            }
        }
        self.diags.extend(rw_diags);
        self.entry_import_prefixes = entry_prefixes;
        let span = self
            .modules
            .first()
            .map(|m| m.ast.span)
            .unwrap_or(Span::new(0, 0));
        Module { items, span }
    }

    fn diag(&mut self, code: ErrorCode, message: String, span: Span, file: &str) {
        self.diags.push(ModDiag {
            code,
            message,
            span,
            file: file.to_string(),
        });
    }
}

impl SrcModule {
    fn display_name(&self) -> String {
        if self.is_entry {
            format!("{} (entry)", self.path)
        } else {
            self.path.clone()
        }
    }
}

/// Turn a dotted module path into a prefix-safe token (`a.b` → `a_b`).
fn sanitize(path: &str) -> String {
    path.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// Recursive DFS for cycle detection. Returns the nodes of a cycle (the gray
/// node first, through to the node whose edge closed it) on the first back-edge,
/// else `None`.
fn dfs_cycle(
    node: usize,
    adj: &[Vec<usize>],
    color: &mut [u8],
    path: &mut Vec<usize>,
) -> Option<Vec<usize>> {
    color[node] = 1;
    path.push(node);
    for &next in &adj[node] {
        match color[next] {
            1 => {
                let pos = path.iter().position(|&n| n == next).unwrap();
                return Some(path[pos..].to_vec());
            }
            0 => {
                if let Some(c) = dfs_cycle(next, adj, color, path) {
                    return Some(c);
                }
            }
            _ => {}
        }
    }
    path.pop();
    color[node] = 2;
    None
}

/// Scan a parsed module's `import` statements into raw (bound-name, path) pairs,
/// skipping `import python`. Stdlib vs dependency vs local is decided later, at
/// resolution time, since it depends on the importing module's package root.
fn collect_imports(ast: &Module) -> Vec<RawImport> {
    let mut out = Vec::new();
    for item in &ast.items {
        if let Item::Import(Import::Module { path, alias, span }) = item {
            let bound = alias
                .clone()
                .unwrap_or_else(|| path.rsplit('.').next().unwrap_or(path).to_string());
            out.push(RawImport {
                bound,
                path: path.clone(),
                span: *span,
            });
        }
    }
    out
}

/// The set of top-level symbol names a module declares that participate in
/// qualified cross-module access and mangling (functions, structs, enums,
/// interfaces). Annotation/decorator declarations are intentionally excluded in
/// Stage A.
fn top_level_symbols(ast: &Module) -> HashSet<String> {
    let mut s = HashSet::new();
    for item in &ast.items {
        match item {
            Item::Function(f) => {
                s.insert(f.name.clone());
            }
            Item::Struct(d) => {
                s.insert(d.name.clone());
            }
            Item::Enum(e) => {
                s.insert(e.name.clone());
            }
            Item::TypeAlias(a) => {
                s.insert(a.name.clone());
            }
            Item::Interface(i) => {
                s.insert(i.name.clone());
            }
            // A module-level binding (D-0112) — `const` (#658) or mutable (#662)
            // — is a module member like any other top-level declaration: it is
            // visible to the module's own code, mangled with the module prefix,
            // and reachable across modules as `alias.NAME` (unless `_`-private).
            // Other top-level statements never reach here (rejected before merge).
            Item::Stmt(Stmt::Let { name, .. }) => {
                s.insert(name.clone());
            }
            _ => {}
        }
    }
    s
}

/// Canonicalize a path for load-once identity, falling back to the lexical path
/// when the file cannot be canonicalized.
fn canonical(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf())
}

/// A module docstring (D-0041): a bare, non-f-string string-literal statement.
/// Such a statement carries no runtime behaviour (it never lowers to code), so
/// it is allowed at module scope where an executable statement is not. An
/// f-string is *not* a docstring — its interpolations are executable — so it is
/// not exempted here.
fn is_doc_stmt(st: &Stmt) -> bool {
    matches!(st, Stmt::Expr(Expr::Str { fstring: false, .. }))
}

/// The source span of a statement (for the top-level-statement diagnostic).
fn stmt_span(st: &Stmt) -> Span {
    match st {
        Stmt::Let { span, .. }
        | Stmt::LetTuple { span, .. }
        | Stmt::Assign { span, .. }
        | Stmt::AssignChain { span, .. }
        | Stmt::Del { span, .. }
        | Stmt::AugAssign { span, .. }
        | Stmt::If { span, .. }
        | Stmt::While { span, .. }
        | Stmt::DoWhile { span, .. }
        | Stmt::For { span, .. }
        | Stmt::ComptimeFor { span, .. }
        | Stmt::Match { span, .. }
        | Stmt::Select { span, .. }
        | Stmt::Return { span, .. }
        | Stmt::Raise { span, .. }
        | Stmt::Assert { span, .. }
        | Stmt::Try { span, .. }
        | Stmt::With { span, .. }
        | Stmt::Spawn { span, .. }
        | Stmt::AssignTuple { span, .. }
        | Stmt::Scope { span, .. }
        | Stmt::Unsafe { span, .. } => *span,
        Stmt::Break(s) | Stmt::Continue(s) | Stmt::Pass(s) => *s,
        Stmt::Expr(e) => expr_span(e),
        Stmt::Cfg(b) => b.span,
    }
}

fn expr_span(e: &Expr) -> Span {
    use Expr::*;
    match e {
        Int(_, s) | Float(_, s) | Imaginary(_, s) | Bool(_, s) | None(s) | Name(_, s) => *s,
        Str { span, .. }
        | Tuple(_, span)
        | List(_, span)
        | Dict(_, span)
        | Set(_, span)
        | Starred { span, .. }
        | ListComp { span, .. }
        | DictComp { span, .. }
        | SetComp { span, .. }
        | GenExp { span, .. }
        | Comptime { span, .. }
        | Unary { span, .. }
        | Binary { span, .. }
        | Compare { span, .. }
        | Call { span, .. }
        | Index { span, .. }
        | Slice { span, .. }
        | SliceSpec { span, .. }
        | Attr { span, .. }
        | Lambda { span, .. }
        | RegexMatch { span, .. }
        | RegexSubst { span, .. }
        | ChanRecv { span, .. }
        | Yield { span, .. }
        | IfElse { span, .. }
        | Named { span, .. }
        | TypeArg { span, .. }
        | Cast { span, .. } => *span,
    }
}

#[cfg(test)]
mod tests;
