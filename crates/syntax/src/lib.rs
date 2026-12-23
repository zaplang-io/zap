//! Zap syntax crate.
//!
//! Phase 0 scope: the data structures the rest of the compiler is built
//! against — source [`span`]s, lexical [`token`]s, and the [`ast`]. Freezing
//! these lets the lexer, parser and type-checker be built independently
//! (see `ROADMAP.md`). No lexing or parsing *logic* lives here yet.

pub mod arch;
pub mod ast;
pub mod cfg;
pub mod fstring;
pub mod genanalysis;
pub mod lexer;
pub mod parser;
pub mod seam;
pub mod seam_sigs;
pub mod shadow;
pub mod span;
pub mod token;
pub mod trivia;

/// The language/compiler version these definitions target.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The `@shareable` concurrency-safety marker (epic #661, #664, D-0113).
///
/// A nominal, metadata-only annotation (D-0036) a type author applies to a
/// `struct` to assert — as a *trusted, unverified* claim — that the type is
/// safe under concurrent shared access. It is reflectable via
/// `reflect_has(T, "shareable")` and is the single predicate the static sharing
/// lint (ZAP5125) consults: there is no hardcoded type allowlist in the lint.
pub const SHAREABLE_MARKER: &str = "shareable";

/// The `@scoped` affine-resource marker (#876, D-0159).
///
/// A nominal annotation (D-0036) a type author applies to a `struct` to make it
/// a *with-bound affine resource*: its values must be consumed exactly once — by
/// a `with` head or by a move into another `@scoped` struct's field — and are
/// torn down deterministically at scope exit, enforced statically. A `@scoped`
/// struct MUST define both `__enter__` and `__exit__` (the context-manager
/// protocol, D-0069). Scopedness is contagious through ownership (a struct owning
/// a `@scoped` field is itself `@scoped`). The first consumer is the #553 arena
/// (D-0158); the full spec is `docs/design/scoped.md`.
pub const SCOPED_MARKER: &str = "scoped";

/// The `@exception` exception-type marker (#1278).
///
/// A nominal marker a type author applies to a `struct` to make it a
/// *catchable exception*: only an `@exception` struct may be `raise`d or named
/// in an `except` clause (a plain struct may not — closing the `raise Point(..)`
/// footgun). `@exception(Parent)` additionally groups the struct under another
/// `@exception` struct, so `except Parent` catches it (and every other member of
/// the family). A family root is not a distinct kind — it is simply an
/// `@exception` that other exceptions point at, and stays raiseable itself.
/// Families are emergent and may be multi-level, exactly like the built-in
/// hierarchy (`LookupError ⊃ IndexError`) and Python's `OSError ⊃
/// FileNotFoundError`. This adds exactly ONE catch-family edge per member: NO
/// field or method inheritance, NO subtype assignability (strictly disjoint from
/// the deferred Full-OO epic #66). The full spec is Discussion #1280 and
/// `decisions/lang/1278-exception-families.md`.
pub const EXCEPTION_MARKER: &str = "exception";

/// The `@dynamic` escape-hatch marker for the `Any`-overuse lint (#1729, ADR
/// `decisions/lang/1724-any-type.md`).
///
/// A nominal, metadata-only marker that opts a declaration out of the default-on
/// `Any`-overuse lint (ZAP5141). `Any` is the dynamic-boundary escape hatch, not
/// a general-purpose type, so the lint fires wherever `Any` appears in a
/// declaration's type surface a generic type parameter could have served — a
/// function parameter or return type, or a struct field — nudging toward
/// `[T]`. `@dynamic` marks a *genuine* dynamic boundary (decoding data of
/// unknown shape, serde, FFI, the reflection APIs) so no lint fires there. It
/// attaches to a `fn` (silences its whole signature), a single parameter, a
/// struct field, or a `struct` (silences all its fields); it takes no arguments
/// and carries no runtime or codegen effect — it is read only by the lint. This
/// mirrors the `@shareable` / `@scoped` contagion-lint escape markers: teeth
/// without a hard wall.
pub const DYNAMIC_MARKER: &str = "dynamic";

/// The `@reflect` opt-in marker for runtime-name attribute access (#1731, ADR
/// `decisions/lang/1724-any-type.md`).
///
/// A nominal, metadata-only marker on a `struct` that opts the type into the
/// runtime-name reflection surface: `getattr(obj, name)` / `setattr(obj, name,
/// value)` / `hasattr(obj, name)` where `name` is a runtime `str`, returning and
/// accepting the universal `Any` type (#1724). Only an opted-in type can be the
/// receiver of a runtime-name accessor; a non-`@reflect` type is a compile error
/// (ZAP4095), keeping reflection pay-only-where-used so ordinary structs stay
/// lean. The accessors dispatch over the type's statically-known field set (the
/// per-type "field table"), so the marker takes no arguments. The follow-up
/// `vars(obj) -> dict[str, Any]` (#1732) reuses the same opt-in + field set.
pub const REFLECT_MARKER: &str = "reflect";

/// The built-in types that carry the `@shareable` marker implicitly (#664,
/// D-0113): the concurrency primitives and concurrent collections whose whole
/// purpose is safe concurrent shared access. Seeding the lint's one membership
/// test with these — rather than special-casing them inside the lint — is what
/// lets `@shareable` be "one uniform rule" across user and built-in types.
///
/// - `Atomic` — the prelude `Atomic[T]` (I#176, D-0066).
/// - `Mutex`, `WaitGroup`, `Once` — the `sync.*` primitives (D-0063).
/// - `Counter`, `Queue` — the `concurrent.*` lock-free collections (#184,
///   D-0078).
///
/// Shareability is decided on a type's nominal base name, so a generic spelling
/// such as `Atomic[int64]` or `Queue[str]` is covered by its base (`Atomic`,
/// `Queue`).
pub const BUILTIN_SHAREABLE_TYPES: &[&str] = &[
    "Atomic",
    "Mutex",
    "WaitGroup",
    "Once",
    "Counter",
    "Queue",
    "AtomicArray",
    "ConcurrentMap",
    "ConcurrentSet",
    "ConcurrentStack",
    // `ContextVar` — coroutine-local execution context (#1237): a key safely
    // readable/bindable from any coroutine, so it may back a module global.
    "ContextVar",
];

/// The parameters of the `open(...)` built-in in CPython's positional order
/// (#1791, #1793): `open(file, mode="r", buffering=-1, encoding="utf-8",
/// errors="strict", newline=None, closefd=True)`. Shared by the sema check and
/// the lowering so both bind positional and keyword arguments identically.
pub const OPEN_BUILTIN_PARAMS: [&str; 7] = [
    "file",
    "mode",
    "buffering",
    "encoding",
    "errors",
    "newline",
    "closefd",
];

/// The parameter slot a keyword binds to in `open(...)`. `path` is accepted as a
/// synonym for `file` (the keyword spelling before #1793). `opener` is not
/// provided (no Zap function value can stand in for CPython's fd opener).
pub fn open_builtin_param(name: &str) -> Option<usize> {
    if name == "path" {
        return Some(0);
    }
    OPEN_BUILTIN_PARAMS.iter().position(|p| *p == name)
}
