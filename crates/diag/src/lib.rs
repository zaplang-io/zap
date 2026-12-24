//! Zap's stable error-code scheme — `ZAPnnnn` (I#157/F1, issue #239).
//!
//! Every diagnostic the front-end (and, later, the back end) emits carries a
//! stable [`ErrorCode`]. The code — not the human-readable message — is the
//! machine-parseable, compatibility-governed identifier a tool or coding agent
//! keys off. This is the pillar-1 multiplier: a stable code lets an agent map a
//! failure to a fix without parsing prose that may change between releases.
//!
//! # The scheme
//!
//! A code is `ZAP` + a four-digit number. The leading digit is the **category**
//! (roughly, the compiler phase that produces it):
//!
//! | Range          | Category    | Phase |
//! |----------------|-------------|-------|
//! | `ZAP0001`–`0999` | meta        | internal / cross-cutting |
//! | `ZAP1xxx`        | lexical     | lex |
//! | `ZAP2xxx`        | syntax      | parse |
//! | `ZAP3xxx`        | name        | sema (resolution / imports) |
//! | `ZAP4xxx`        | type        | sema (type checking) |
//! | `ZAP5xxx`        | semantic    | sema (declaration / rule validation) |
//! | `ZAP6xxx`        | backend     | lowering / IR / codegen |
//! | `ZAP7xxx`        | const-eval  | comptime evaluation / `@derive` (#1256) |
//! | `ZAP8xxx`–`9xxx` | *reserved*  | future phases (linker, …) |
//!
//! Severity (error vs warning) is **orthogonal** and is carried by the
//! diagnostic, not encoded in the code: a code names a *condition*, which could
//! in principle be reported at either severity.
//!
//! # Stability
//!
//! The scheme is a public tooling surface governed by `docs/STABILITY.md`. Its
//! contract, in one line: a code's *documented meaning* is stable within a
//! MAJOR; *adding* codes is a MINOR change; *renumbering, removing or
//! repurposing* a stable code is breaking; and the *message text* is never
//! stable — tools key off the code. Pre-1.0 (the current 0.x regime) makes no
//! promise, and every code ships **Experimental** until the #206 spec-freeze
//! audit ratifies the stable set.
//!
//! # Single source of truth
//!
//! The [`define_codes!`] table below generates *both* the typed associated
//! constants (so emission sites are compile-checked — you cannot emit a code
//! that is not in the table) *and* the [`REGISTRY`] that backs `zap explain`
//! and documentation. A test asserts the table has no duplicate numbers.

#![forbid(unsafe_code)]

use core::fmt;

pub mod render;

/// A stable diagnostic identifier, rendered `ZAPnnnn`.
///
/// The inner number is private: the only way to name a code is through a
/// generated associated constant (e.g. [`ErrorCode::ZAP4001`]) or [`parse`],
/// both of which are guaranteed to be present in the [`REGISTRY`]. That is what
/// makes "every emitted code is a registered code" a compile-time property.
///
/// [`parse`]: ErrorCode::parse
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ErrorCode(u16);

/// The category of a code, derived from its leading digit. Purely a convenience
/// for grouping and triage; the code itself is the stable identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    /// `ZAP0xxx` — internal or cross-cutting (ICE, not-yet-implemented).
    Meta,
    /// `ZAP1xxx` — lexing.
    Lexical,
    /// `ZAP2xxx` — parsing.
    Syntax,
    /// `ZAP3xxx` — name resolution and imports.
    Name,
    /// `ZAP4xxx` — type checking.
    Type,
    /// `ZAP5xxx` — declaration and semantic-rule validation.
    Semantic,
    /// `ZAP6xxx` — lowering, IR, and codegen.
    Backend,
    /// `ZAP7xxx` — compile-time evaluation (the comptime engine, `@derive`),
    /// the const-eval phase (#1256, epic #1249).
    ConstEval,
    /// `ZAP8xxx`–`ZAP9xxx` — reserved for future phases.
    Reserved,
}

impl Category {
    /// A short, stable, lower-case slug (used by `zap explain` and docs).
    pub fn slug(self) -> &'static str {
        match self {
            Category::Meta => "meta",
            Category::Lexical => "lexical",
            Category::Syntax => "syntax",
            Category::Name => "name",
            Category::Type => "type",
            Category::Semantic => "semantic",
            Category::Backend => "backend",
            Category::ConstEval => "const-eval",
            Category::Reserved => "reserved",
        }
    }
}

/// One entry in the [`REGISTRY`]: a code plus the human-facing text that
/// `zap explain` prints. The `title` is a short noun phrase; the `explanation`
/// is one or two sentences saying what the condition is and how to fix it.
#[derive(Clone, Copy, Debug)]
pub struct ErrorInfo {
    pub code: ErrorCode,
    pub title: &'static str,
    pub explanation: &'static str,
}

impl ErrorInfo {
    /// The code's category.
    pub fn category(&self) -> Category {
        self.code.category()
    }
}

impl ErrorCode {
    /// The bare number (e.g. `4001`).
    pub const fn number(self) -> u16 {
        self.0
    }

    /// This code's category, from its leading digit.
    pub const fn category(self) -> Category {
        match self.0 / 1000 {
            0 => Category::Meta,
            1 => Category::Lexical,
            2 => Category::Syntax,
            3 => Category::Name,
            4 => Category::Type,
            5 => Category::Semantic,
            6 => Category::Backend,
            7 => Category::ConstEval,
            _ => Category::Reserved,
        }
    }

    /// The registry entry for this code (always `Some` for a code obtained from
    /// a constant or [`parse`](ErrorCode::parse)).
    pub fn info(self) -> Option<&'static ErrorInfo> {
        REGISTRY.iter().find(|e| e.code == self)
    }

    /// Parse a `ZAPnnnn` string into a registered code. Returns `None` if the
    /// string is malformed or names a number that is not in the registry, so a
    /// caller (e.g. `zap explain`) can report an unknown code cleanly. The
    /// `ZAP` prefix is matched case-insensitively.
    pub fn parse(s: &str) -> Option<ErrorCode> {
        let s = s.trim();
        let digits = s
            .strip_prefix("ZAP")
            .or_else(|| s.strip_prefix("zap"))
            .or_else(|| s.strip_prefix("Zap"))?;
        // Reject anything that is not exactly the numeric tail (no signs, no
        // whitespace, no leading `+`), but accept any digit count the registry
        // might use.
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let n: u16 = digits.parse().ok()?;
        let code = ErrorCode(n);
        code.info().map(|_| code)
    }
}

impl fmt::Display for ErrorCode {
    /// Renders `ZAPnnnn`, zero-padded to four digits.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ZAP{:04}", self.0)
    }
}

impl fmt::Debug for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ErrorCode({self})")
    }
}

/// Declare the code table once; generate the typed constants and the registry
/// from it. Each row is `NAME = number : "title", "explanation";`. The category
/// is derived from the number, so it is never stated twice.
macro_rules! define_codes {
    ($( $(#[$m:meta])* $name:ident = $num:literal : $title:literal , $explain:literal ; )+) => {
        impl ErrorCode {
            $( $(#[$m])* #[doc = $title] pub const $name: ErrorCode = ErrorCode($num); )+
        }

        /// Every registered code, in declaration order. The single source of
        /// truth for `zap explain` and generated documentation.
        pub static REGISTRY: &[ErrorInfo] = &[
            $( ErrorInfo { code: ErrorCode($num), title: $title, explanation: $explain }, )+
        ];
    };
}

define_codes! {
    // ---- ZAP0xxx — meta / cross-cutting ------------------------------------
    ZAP0001 = 1 : "internal compiler error",
        "The compiler hit a state it believes is impossible. This is a bug in \
         Zap, not in your program — please report it with a minimal reproducer.";
    ZAP0002 = 2 : "feature not yet implemented",
        "The construct is valid Zap but this toolchain version does not support \
         it yet. Check the issue tracker for the tracking ticket.";

    // ---- ZAP1xxx — lexical -------------------------------------------------
    ZAP1001 = 1001 : "unterminated string literal",
        "A string literal was opened but never closed before end of line/file. \
         Add the closing quote.";
    ZAP1002 = 1002 : "unterminated regex literal",
        "A regex literal (`/.../` or `m/.../`) was opened but never closed. Add \
         the closing delimiter.";
    ZAP1003 = 1003 : "unterminated substitution literal",
        "A substitution literal (`s/.../.../`) was opened but never closed. Add \
         the closing delimiter.";
    ZAP1004 = 1004 : "missing substitution delimiter",
        "An `s{...}{...}` substitution is missing the replacement part. Provide \
         both the pattern and the replacement.";
    ZAP1005 = 1005 : "inconsistent indentation",
        "A line's indentation does not match any enclosing block. Align it with \
         one of the open indentation levels.";
    ZAP1006 = 1006 : "unexpected character",
        "A character that is not part of any Zap token appeared in the source. \
         Remove it or fix the surrounding token.";
    ZAP1007 = 1007 : "stray `!`",
        "`!` is not a Zap operator. Use `!=` for inequality or `not` for logical \
         negation.";
    ZAP1008 = 1008 : "tab in indentation",
        "Zap indentation must use spaces, not tabs. Replace the leading tab(s) \
         with spaces.";

    // ---- ZAP2xxx — syntax --------------------------------------------------
    ZAP2001 = 2001 : "unexpected token",
        "The parser expected a particular token or construct here and found \
         something else. The message names what was expected.";
    ZAP2002 = 2002 : "unexpected token at top level",
        "Only declarations (functions, types, imports, …) may appear at the top \
         level of a module.";
    ZAP2003 = 2003 : "misplaced decorator",
        "A decorator (`@name`) must immediately precede the declaration it \
         applies to.";
    ZAP2004 = 2004 : "unexpected token in struct body",
        "A struct body contains only field declarations and methods. Remove or \
         fix the offending token.";
    ZAP2005 = 2005 : "invalid bitfield width",
        "A bitfield width must be written as a plain decimal integer, e.g. \
         `: 3`.";
    ZAP2006 = 2006 : "missing bitfield width",
        "A `:` in a bitfield field must be followed by an integer width, e.g. \
         `flags: int32 : 3`.";
    ZAP2007 = 2007 : "expected a string literal",
        "This position requires a string literal.";
    ZAP2008 = 2008 : "unexpected token in block",
        "A statement block contains something that is not a statement. Check for \
         a stray token or missing keyword.";
    ZAP2009 = 2009 : "expected a newline",
        "Statements are newline-terminated; a second statement cannot share a \
         line without an explicit separator.";
    ZAP2010 = 2010 : "expected a type",
        "A type is required here (e.g. after `:` or `->`).";
    ZAP2011 = 2011 : "expected a regex literal",
        "The `=~` / `!~` match operators require a regex literal on the right.";
    ZAP2012 = 2012 : "expected a substitution literal",
        "The `~=` operator requires a substitution literal (`s/.../.../`) on the \
         right.";
    ZAP2013 = 2013 : "expected an index expression",
        "An indexing `[...]` must contain an index expression.";
    ZAP2014 = 2014 : "expected an expression",
        "An expression is required here and none was found.";
    ZAP2015 = 2015 : "invalid `when` target predicate",
        "A `when target.*` arm must test the build target in one of the v1 \
         forms: `target.arch == .<arch>`, `target.os == .<os>`, or \
         `target.has(.<feature>)` (I#139, D-0079). Boolean combinators are not \
         supported yet.";
    ZAP2016 = 2016 : "unknown target name in `when`",
        "The architecture or OS named in a `when target.*` predicate is not one \
         the compiler knows. v1 accepts `.x86_64`/`.aarch64` for `target.arch` \
         and `.linux`/`.windows`/`.macos` for `target.os`.";
    ZAP2017 = 2017 : "malformed f-string",
        "An f-string replacement field is ill-formed (D-0026): an unmatched \
         `{` or `}` (write `{{`/`}}` for a literal brace), an empty `{}`, or a \
         field whose contents are not a single valid expression.";
    ZAP2018 = 2018 : "misplaced keyword-only marker",
        "The bare `*` keyword-only separator in a parameter list is misplaced \
         (I#496). It must be followed by at least one parameter — every \
         parameter after it is keyword-only — and may appear at most once.";
    ZAP2019 = 2019 : "misplaced positional-only marker",
        "The bare `/` positional-only separator in a parameter list is misplaced \
         (#602). It must follow at least one parameter — every parameter before \
         it is positional-only — may appear at most once, and must come before \
         the `*` keyword-only separator.";
    ZAP2020 = 2020 : "`:=` is not a declaration",
        "`:=` is the walrus assignment-expression (#600): it binds a name and \
         evaluates to the value, and is only valid inside parentheses — as part \
         of an `if`/`while` condition or a comprehension filter, e.g. \
         `if (n := len(xs)) > 10:`. It is deliberately not a declaration \
         shorthand (that would duplicate `auto` and clash with the walrus \
         meaning); to introduce a binding use `auto name = expr` or a typed \
         declaration (D-0003).";
    ZAP2021 = 2021 : "malformed `as` pattern capture",
        "In a `match` pattern, `as` must be followed by a single plain binding \
         name — `case <pattern> as name:` (D11, #603). It binds the whole \
         matched value to `name`, in scope in the arm body and its guard. The \
         name cannot be `_` (use the pattern without `as` to discard), a \
         dotted/qualified name, or any non-identifier token.";
    ZAP2022 = 2022 : "invalid extern ABI",
        "An `extern \"<abi>\":` block declares foreign functions for a named \
         ABI (C FFI, FFI-1 / #541). The ABI must be a string literal, and in \
         this toolchain version only \"c\" is supported — other ABI names are \
         reserved for future work. Write `extern \"c\":`.";
    ZAP2023 = 2023 : "extern function must not have a body",
        "A `def` inside an `extern` block is a bodyless foreign-function \
         *declaration* — its implementation lives in the linked C library \
         (FFI-1 / #541). Write the signature only, e.g. \
         `def PQfinish(cptr[PGconn] conn) -> void`, with no trailing `:` block.";
    ZAP2024 = 2024 : "invalid link directive",
        "A `link:` block contains linkage directives, each one of `system \
         \"name\"`, `static \"name\"`, or `source \"path\"` (C FFI, FFI-1 / \
         #541). The directive keyword must be one of those three and its \
         argument must be a string literal.";
    ZAP2025 = 2025 : "empty FFI block",
        "An `extern`/`link` block must declare at least one member (C FFI, \
         FFI-1 / #541): an `extern` block needs at least one `def` \
         declaration, and a `link` block at least one `system`/`static`/\
         `source` directive. Remove the empty block or add a member.";

    // ---- ZAP3xxx — name resolution / imports -------------------------------
    ZAP3001 = 3001 : "unknown name",
        "The name is not defined in any enclosing scope. Check the spelling, or \
         declare or import it before use.";
    ZAP3002 = 3002 : "assignment to undeclared variable",
        "Assigning to a name that was never declared. Introduce it with a \
         declaration (e.g. `x = ...` at its first use, or a typed `let`).";
    ZAP3003 = 3003 : "call to unknown function",
        "The called function is not defined or imported. Check the spelling or \
         add the definition/import.";
    // Zap-to-Zap module & package imports (I#283, D-0081).
    ZAP3010 = 3010 : "module not found",
        "An `import` names a Zap module that could not be resolved to a file. A \
         module `a` resolves to `<src>/a.zap` and `a.b` to `<src>/a/b.zap` \
         (D-0081). Check the path and that the file exists.";
    ZAP3011 = 3011 : "circular import",
        "Two or more modules import each other, forming a cycle. v1 rejects \
         import cycles (D-0081); break the cycle, e.g. by moving the shared \
         declarations into a third module both import.";
    ZAP3012 = 3012 : "access to a private module member",
        "A name beginning with `_` is private to its defining module and cannot \
         be accessed through an import (D-0028, enforced). Remove the leading \
         underscore to export it, or access it only from within its module.";
    ZAP3013 = 3013 : "no such public member in module",
        "The imported module has no public top-level declaration with this name. \
         Check the spelling, or that the declaration exists and is not private \
         (a leading `_`).";
    ZAP3014 = 3014 : "top-level statement in an imported module",
        "An imported module is declaration-only (D-0081): it may hold only \
         declarations (and an optional leading docstring), not executable \
         statements. Move executable code into a function the importer calls.";
    ZAP3015 = 3015 : "module name used as a value",
        "An imported module's name is not a value — use it only to qualify a \
         member access (`m.item`), not on its own.";
    ZAP3016 = 3016 : "top-level executable statement",
        "A compiled Zap program runs from `def main()`, not from top-level \
         statements: an executable statement at module scope would never run \
         (D-0081/D-0021, ticket #459). Move it — and any registering decorator \
         such as `@app.get(...)` on a `def` — inside `def main()` (or another \
         function). A leading bare-string module docstring is still allowed. \
         A module-level declaration — `const T NAME = expr` (immutable, #658) or \
         `T NAME = expr` (mutable, #662) — is allowed (D-0112).";
    ZAP3017 = 3017 : "assignment to a constant binding",
        "A `const` binding is immutable (D-0003): it cannot be reassigned, \
         augmented (`+=`), or otherwise rebound after its declaration. Declare \
         it without `const` if the binding must change.";
    ZAP3018 = 3018 : "module-level tuple-destructuring declaration not supported",
        "A module-level declaration that destructures a tuple (`T a, b = expr`) \
         is not supported (D-0112). Declare each binding on its own line \
         (`T a = ...`). Only single-name module-level declarations are admitted \
         at module scope: `const T NAME = expr` (immutable, #658) and \
         `T NAME = expr` (mutable, #662).";
    ZAP3019 = 3019 : "architecture-specific module imported for the wrong target",
        "An `arch.x86_64` / `arch.aarch64` intrinsics module (I#139 Tier 2, \
         D-0199) compiles only into a build whose target is that architecture — \
         there is no silent software fallback (D-0079 rule 0.3). Importing it on \
         another target is a hard error. Guard the import with compile-time \
         conditional compilation so one source carries both paths, e.g. \
         `when target.arch == .x86_64:` / `elif target.arch == .aarch64:` / \
         `else:`, or stay on the portable layer (`std.hash.crc32c`, the \
         numeric-array SIMD types).";

    // ---- ZAP4xxx — type checking -------------------------------------------
    ZAP4001 = 4001 : "type mismatch in assignment",
        "The value's type is not assignable to the target's declared type. \
         Convert the value or adjust the declared type.";
    ZAP4002 = 4002 : "type mismatch in augmented assignment",
        "An augmented assignment (`+=`, `-=`, …) produced a type that does not \
         match the variable's type.";
    ZAP4003 = 4003 : "return type mismatch",
        "A `return` value's type does not match the function's declared return \
         type.";
    ZAP4004 = 4004 : "missing return value",
        "A function with a declared return type reached a `return` with no \
         value, or an end of body, where a value is required.";
    ZAP4010 = 4010 : "unary operator needs a number",
        "Unary `+`/`-` require a numeric operand.";
    ZAP4011 = 4011 : "`~` needs an integer",
        "Bitwise-not `~` requires an integer operand.";
    ZAP4012 = 4012 : "arithmetic needs numbers",
        "A binary arithmetic operator was applied to a non-numeric operand (or \
         two types with no common numeric type).";
    ZAP4013 = 4013 : "division needs numbers",
        "`/` / `//` / `%` require numeric operands.";
    ZAP4014 = 4014 : "bitwise operator needs integers",
        "Bitwise operators (`&`, `|`, `^`, `<<`, `>>`) require integer \
         operands.";
    ZAP4015 = 4015 : "mixed signed and unsigned operands",
        "A signed and an unsigned integer were combined in one arithmetic, \
         comparison, or bitwise operation. Zap performs no implicit \
         signed<->unsigned conversion (#552, D-0019): convert one side \
         explicitly first, e.g. `uint64(x)` or `int64(x)`.";
    ZAP4016 = 4016 : "integer literal out of range for its type",
        "An untyped integer literal was inferred into a fixed-width integer \
         type (a narrow declared/annotated target, or the concrete operand of \
         a width-stable arithmetic operation) but is not representable in it \
         (#1654). Fixed-width integer arithmetic is width-stable and the \
         literal adopts the context type, so it must fit; use the explicit \
         `uintN(...)` / `intN(...)` wrapping conversion if truncation is \
         intended.";
    ZAP4020 = 4020 : "wrong number of arguments",
        "A call passed too few or too many arguments for the callee's arity.";
    ZAP4021 = 4021 : "argument type mismatch",
        "A positional argument's type does not match the parameter's type.";
    ZAP4022 = 4022 : "keyword argument type mismatch",
        "A keyword argument's type does not match the parameter's type.";
    ZAP4023 = 4023 : "unknown parameter",
        "A keyword argument names a parameter the function does not have. Check \
         the spelling.";
    ZAP4024 = 4024 : "built-in argument type mismatch",
        "A built-in was called with an argument of the wrong type.";
    ZAP4026 = 4026 : "invalid format spec",
        "A format spec (`{expr:spec}` in an f-string, or the second argument to \
         `format`) is not valid for the value's type, or uses a feature this \
         toolchain does not support (D-0026). v1 supports the common Python \
         mini-language: `[[fill]align][sign][#][0][width][.precision][type]`, \
         with integer types `b/o/x/X/d`, float types `e/f/g`, and `s` for \
         strings; the `!r`/`!a` conversions require the Display protocol (#274).";
    ZAP4025 = 4025 : "wrong number of arguments to built-in",
        "A built-in was called with the wrong number of arguments.";
    ZAP4027 = 4027 : "collection element not yet representable",
        "This element type satisfies its container's capability bound but the \
         backend cannot lay out a collection slot for it yet (a representation \
         gap, not a type-law failure, D-0139/#807). `f32`/`float32` is the \
         remaining case — only `f64` is supported as a collection element so far; \
         use `array[f32]` for dense `f32` data.";
    ZAP4028 = 4028 : "unsupported array construction",
        "Experimental arrays require one flat list literal and a supported dtype: \
         f64, i64, uint8, or bool (including their documented aliases).";
    ZAP4029 = 4029 : "keyword-only argument supplied positionally",
        "A parameter declared after the bare `*` separator is keyword-only \
         (I#496) and must be passed by name (`name=value`), not positionally.";
    ZAP4030 = 4030 : "receive needs a channel",
        "The `<-` receive operator requires a channel operand.";
    ZAP4031 = 4031 : "send needs a channel",
        "The left operand of a `<-` send must be a channel.";
    ZAP4032 = 4032 : "channel send type mismatch",
        "The sent value's type does not match the channel's element type.";
    ZAP4033 = 4033 : "invalid channel capacity",
        "A channel's buffer capacity must be an integer.";
    ZAP4034 = 4034 : "positional-only argument supplied by name",
        "A parameter declared before the bare `/` separator is positional-only \
         (#602) and must be passed positionally, not by name (`name=value`).";
    ZAP4035 = 4035 : "invalid select statement",
        "A `select` must have at least one case, at most one `default`, and \
         each receive case must bind plain name(s) (D-0031).";
    ZAP4040 = 4040 : "match operand must be a string",
        "The left operand of `=~` / `!~` must be a `str`.";
    ZAP4041 = 4041 : "substitution operand must be a string",
        "The left operand of a substitution (`s/.../.../`) must be a `str`.";
    ZAP4050 = 4050 : "tuple index out of range",
        "A tuple index refers past the end of the tuple.";
    ZAP4051 = 4051 : "non-constant tuple index",
        "A tuple must be indexed by a compile-time integer constant, because \
         each element may have a different type.";
    ZAP4060 = 4060 : "unknown enum variant",
        "The enum has no variant with this name. Check the spelling against the \
         enum's declaration.";
    ZAP4061 = 4061 : "variant carries data",
        "This variant carries data and cannot be used as a bare value; \
         construct it with its fields.";
    ZAP4062 = 4062 : "wrong number of variant fields",
        "A data-carrying variant was constructed with the wrong number of \
         fields.";
    ZAP4063 = 4063 : "unknown variant field",
        "A variant field name does not exist on the variant.";
    ZAP4064 = 4064 : "variant field type mismatch",
        "A value given for a variant field has the wrong type.";
    ZAP4065 = 4065 : "type has no such attribute",
        "Attribute (`.name`) access was used on a value whose type exposes no \
         such attribute. A tuple, scalar, or built-in collection has no named \
         fields — index a tuple with `t[0]` and call a method with `t.m(...)`. \
         (Python raises `AttributeError` here.)";
    ZAP4070 = 4070 : "type is not iterable",
        "A value used in a `for`/iteration context is of a type that defines no \
         `__iter__`.";
    ZAP4071 = 4071 : "operator not supported",
        "A type does not define the dunder required for this operator.";
    ZAP4072 = 4072 : "`in` not supported",
        "A type does not define `__contains__`, so `in` cannot be used with it.";
    ZAP4073 = 4073 : "`is` needs reference operands",
        "`is` / `is not` test reference identity (same allocation), so both \
         operands must be reference types — a plain `struct` (D-0023), a \
         `list`/`dict`/`set`/`heap`, a `channel`, or `Optional[T]`. A value \
         type or scalar (int, float, bool, char, `str`, `bytes`, a `value \
         struct`, an `enum`, or a tuple) has value semantics and no distinct \
         identity, so use `==` to compare it by value.";
    ZAP4074 = 4074 : "value can never be None",
        "`x is None` / `x is not None` is only meaningful for a nullable type — \
         a plain reference `struct` (which may be a null pointer) or an \
         `Optional[T]` (whose `None` is the empty variant). The operand here is \
         a non-nullable value type that can never be None, so the test is \
         always a constant; drop it, or use `==` / a pattern match if value \
         comparison was intended.";
    ZAP4080 = 4080 : "no such method",
        "An interface or a type parameter's bound does not declare the method \
         being called.";
    ZAP4081 = 4081 : "interface refines a non-interface",
        "An `interface X: Y` refinement names a supertype `Y` that is not an \
         interface (D-0139/#806). An interface may only refine another interface.";
    ZAP4082 = 4082 : "cyclic interface refinement",
        "An interface refines, directly or through other interfaces, back to \
         itself (D-0139/#806). Refinement must be a strict hierarchy — break the \
         cycle.";
    ZAP4083 = 4083 : "duplicate interface supertype",
        "An `interface X: …` refinement lists the same supertype more than once \
         (D-0139/#806). Name each refined interface at most once.";
    ZAP4084 = 4084 : "generic-interface bound arity mismatch",
        "A type parameter's bound names a generic interface with the wrong number \
         of type arguments (#1206). A bound `[T: Iface[A, …]]` must supply exactly \
         as many arguments as the interface declares type parameters.";
    ZAP4085 = 4085 : "associated function called on an instance",
        "A receiverless `def` on a struct/enum is an associated function (#1260): \
         it takes no `self` receiver and is called only as `Type.func(...)`, never \
         on a value. Call it on the type, not on an instance.";
    ZAP4086 = 4086 : "instance method called without a receiver",
        "A `def` whose first parameter is `self` is an instance method (#1260): it \
         needs a receiver and is called as `value.method(...)`, not as \
         `Type.method(...)`.";
    ZAP4087 = 4087 : "unknown associated function",
        "The named type has no associated function (a receiverless `def`, #1260) \
         with this name, nor a derived decoder (`from_json`/`from_csv`/`from_yaml`). \
         Check the spelling against the type's declaration.";

    ZAP4090 = 4090 : "cyclic type alias",
        "A transparent type alias (`type X = …`) expands, directly or through \
         other aliases, back to itself, so it has no underlying type. Break the \
         cycle — a nominal recursive type is a `struct` or `enum` instead.";
    ZAP4091 = 4091 : "reserved type name",
        "A numeric-width type name is reserved for a future version of Zap and \
         is not yet available (#1654, decisions/lang/\
         1654-fixed-width-integer-semantics.md rule 8): `float8`/`f8`, \
         `float16`/`f16`, `int128`/`i128`, `uint128`/`u128`, and `isize`. These \
         names are recognized in a type position and rejected on purpose so they \
         neither resolve to an opaque unknown type nor are mistaken for a \
         user-defined type; they carry no semantics yet. (`usize` is implemented \
         and unaffected.) Use an available width — `int64`/`uint64`/`float64` or \
         a narrower one — until the reserved type lands.";
    ZAP4092 = 4092 : "redundant Optional[Any]",
        "`Optional[Any]` is redundant (#1724, decisions/lang/1724-any-type.md): \
         the universal `Any` type already spans \"no value\" via its \
         none-descriptor, so an `Any` value can itself be the boxed `None` \
         (`Any(None)`). Write the type as `Any` and box an absent value with \
         `Any(None)` instead of wrapping `Any` in `Optional`.";
    ZAP4093 = 4093 : "invalid `Any` downcast",
        "The `Any` unbox surface (#1727, decisions/lang/1724-any-type.md) gets a \
         concrete type back out of an `Any`: `anyval as T` is the checked \
         downcast (raising a catchable `TypeError` on a runtime type mismatch), \
         `x as Any` is the widening box (equivalent to `Any(x)`), and \
         `isinstance(anyval, T)` tests the held type at run time. In this slice \
         the downcast/`isinstance` receiver must be an `Any`, and `T` must be a \
         type an `Any` can hold (the static-receiver form is a follow-up, \
         #1383). `as` is not a general-purpose conversion: use a numeric \
         conversion (`int64(x)`, `float64(x)`, D-0020) to change a scalar's \
         type, or box with `Any(x)` / `x as Any` before downcasting.";
    ZAP4094 = 4094 : "`Any` as a collection key",
        "`Any` as a hashed/ordered collection *key* is not supported yet (#1728, \
         decisions/lang/1724-any-type.md): `set[Any]`, `dict[Any, _]`, \
         `heap[Any]`, and `oset[Any]` (and a tuple containing `Any` used as a \
         key) need hash- and compare-through-descriptor dispatch, a deferred \
         follow-up on the `Any` epic (#1724). `Any` IS supported as a container \
         *value* — `list[Any]`, a `dict` / `channel` value (e.g. \
         `dict[str, Any]`), and a tuple field — so key the collection by a \
         concrete `Hashable` type and keep the `Any` in the value position.";
    ZAP4095 = 4095 : "runtime-name attribute access requires `@reflect`",
        "Runtime-name attribute access (#1731, decisions/lang/1724-any-type.md): \
         `getattr(obj, name)`, `setattr(obj, name, value)`, and `hasattr(obj, \
         name)` — where `name` is a runtime `str` — read/write a field through \
         the type's runtime field table, returning/accepting the universal `Any` \
         type. They are available only on a type that OPTS IN with the \
         `@reflect` marker (`@reflect` on the `struct`), so reflection stays \
         pay-only-where-used and ordinary structs carry no field table. Add \
         `@reflect` to the struct declaration, or access the field by its \
         literal name (`obj.field`) when the name is known at compile time. \
         `delattr` is never supported — Zap struct layouts are fixed.";
    ZAP4096 = 4096 : "invalid introspection argument",
        "A compile-time introspection built-in (#1383) was given an argument of \
         the wrong shape. `issubclass(A, B)` takes two *type names* (a struct, \
         enum, interface, or scalar type), not values. `dir(x)` takes exactly \
         one argument — a value or a type name. `isinstance(x, T)`'s second \
         argument must name a type an `Any` can hold, or be a `Type` handle. \
         Pass a type where a type is required, e.g. `issubclass(Circle, Shape)`.";
    ZAP4097 = 4097 : "invalid typed attribute access by constant name",
        "When the attribute name is a compile-time-constant string literal, \
         `getattr`/`setattr`/`hasattr` take a zero-cost TYPED field-access path \
         on a plain (non-`@reflect`) struct (#2191, \
         decisions/lang/2191-getattr-const-name.md): `getattr(p, \"f\")` is \
         exactly `p.f` typed as the field's real static type, `setattr(p, \"f\", \
         v)` is exactly `p.f = v`, and `hasattr(p, \"f\")` folds to a \
         compile-time `bool`. The constant name must resolve to a declared DATA \
         FIELD: an unknown field is a typo caught at compile time (not a runtime \
         `AttributeError`), and a METHOD name is rejected because v1 has no \
         first-class bound-method values to return. `setattr` is further \
         rejected on a `value struct` — its copy-on-receipt semantics make a \
         reflective store misleading; assign the field directly (`p.f = v`) \
         instead. A constant name on an enum, a scalar, a collection, an \
         `Optional`, an interface or function value, or a `Type` handle is an \
         error: those carry no named data fields. (A RUNTIME `str` name still \
         needs an `@reflect` receiver and takes the dynamic `Any` path, #1731.)";
    ZAP4098 = 4098 : "malformed C pointer type",
        "`cptr[T]` is a raw C pointer (C FFI, #542, docs/design/c-ffi.md §4) and \
         must carry exactly one pointee type. Write `cptr[int64]`, a nested \
         `cptr[cptr[int64]]`, or `cptr[cvoid]` for an opaque `void*`. A bare \
         `cptr` with no pointee, or one given more than one type argument, is \
         rejected.";

    ZAP4099 = 4099 : "match literal can never equal the scrutinee",
        "A `case` literal whose value can never equal the `match` scrutinee is a \
         dead arm (#2541): a `str` literal against a number, a number or `bytes` \
         literal against a `str`, a `str` literal against `bytes`, or a string \
         literal that is not exactly one codepoint against a `char` (a `char` \
         matches a one-character string literal by value, and an integer literal \
         by codepoint). Use a literal of the scrutinee's type, or convert the \
         scrutinee (`str(c)`).";
    ZAP4100 = 4100 : "value is not callable",
        "A call `name(...)` whose `name` is an in-scope local or parameter calls \
         that value, even when a built-in function has the same name (#2458): a \
         local shadows a built-in exactly as in Python. A value of a \
         non-callable type (a number, a string, a collection, ...) cannot be \
         called. Rename the local, or call a function value or a callable \
         struct (one with `__call__`).";
    ZAP4101 = 4101 : "None given for a type that cannot be None",
        "Only reference types (`str`, `bytes`, collections, plain `struct` \
         instances, interfaces) and `Optional[T]` can hold `None` (D-0014). A \
         scalar (`int64`, `float64`, `bool`, `char`, ...), a named-constant \
         enum and a `value struct` cannot (#2606). This applies to every typed \
         position: an argument, a binding, a return, a field or element store, \
         an element of a collection display, a tuple field, a branch of a \
         conditional expression, and a parameter or field default. Declare the \
         type as `Optional[T]` (`Optional[int64] n = None`) or pass a real \
         value.";
    ZAP4102 = 4102 : "member access on an Optional without unwrapping it",
        "An `Optional[T]` value is either `Some(T)` or `None`, so it has no \
         fields or methods of `T` (#2606). Reach the payload first: `match` on \
         it (`case Some(v): v.name`), call `.unwrap()` / `.unwrap_or(d)`, or \
         narrow it with `if x is not None:` (or an early `return` on \
         `x is None`), after which `x.name` is allowed. The `Optional` enum's \
         own methods (`is_some`, `is_none`, `unwrap`, `unwrap_or`, ...) are \
         callable directly.";

    // ---- ZAP5xxx — declaration / semantic-rule validation ------------------
    ZAP5001 = 5001 : "recursive value struct",
        "A `value struct` cannot contain itself by value (that would need \
         infinite storage). Use a reference, or an indirection.";
    ZAP5010 = 5010 : "bit width on a non-value-struct field",
        "Bit widths are only allowed on `value struct` fields (D-0068).";
    ZAP5011 = 5011 : "incomplete bitfield",
        "Every field of a bitfield `value struct` must declare a bit width.";
    ZAP5012 = 5012 : "bitfield width too small",
        "A bitfield must be at least 1 bit wide.";
    ZAP5013 = 5013 : "bitfield width exceeds type",
        "A bitfield is wider than the bits its declared type can hold.";
    ZAP5014 = 5014 : "bitfield too narrow for enum",
        "A bitfield is too narrow to represent all of its enum's \
         discriminants.";
    ZAP5015 = 5015 : "bitfield struct exceeds machine word",
        "A bitfield `value struct` packs more bits than one 64-bit machine \
         word.";
    ZAP5016 = 5016 : "reference enum in bitfield",
        "A tagged (reference) enum cannot be packed into a bitfield.";
    ZAP5017 = 5017 : "negative discriminant in bitfield enum",
        "An enum with a negative discriminant cannot be packed into a \
         bitfield.";
    ZAP5018 = 5018 : "invalid bitfield type",
        "A bitfield must be a fixed-width integer, `bool`, or a tier-1 enum — \
         not a pointer/reference, float, char, or bigint (D-0068).";
    ZAP5030 = 5030 : "unknown annotation field",
        "An annotation was given a field it does not define.";
    ZAP5031 = 5031 : "too many annotation arguments",
        "An annotation was given more arguments than it accepts.";
    ZAP5032 = 5032 : "unknown decorator or annotation",
        "The `@name` is neither a built-in decorator/annotation nor a \
         user-defined one in scope.";
    ZAP5033 = 5033 : "empty @derive",
        "`@derive(...)` needs at least one trait name, e.g. `@derive(Eq, \
         Repr)`.";
    ZAP5034 = 5034 : "@derive takes positional names",
        "`@derive` takes positional trait names, not keyword arguments.";
    ZAP5035 = 5035 : "unknown derivable trait",
        "`@derive` was given a trait it cannot derive.";
    ZAP5036 = 5036 : "@derive expects trait names",
        "`@derive` arguments must be trait names, e.g. `@derive(Eq)`.";
    ZAP5037 = 5037 : "invalid @on_signal argument",
        "`@on_signal` takes exactly one `Signal` member, e.g. \
         `@on_signal(Signal.SIGINT)`.";
    ZAP5038 = 5038 : "invalid @default argument",
        "`@default(expr)` takes exactly one expression.";
    ZAP5039 = 5039 : "invalid @range bounds",
        "`@range(...)` takes keyword bounds `min`/`max`, at least one of them.";
    ZAP5040 = 5040 : "invalid @validate argument",
        "`@validate(...)` takes keyword constraints, e.g. `@validate(max_len=50)`.";
    ZAP5041 = 5041 : "decorator takes no arguments",
        "This decorator accepts no arguments.";
    ZAP5042 = 5042 : "invalid @deprecated argument",
        "`@deprecated` takes an optional message string.";
    ZAP5043 = 5043 : "invalid @skip argument",
        "`@skip` takes an optional reason string.";
    ZAP5044 = 5044 : "invalid @skip_if arguments",
        "`@skip_if` takes a condition and an optional reason.";
    ZAP5045 = 5045 : "invalid @expect_raises argument",
        "`@expect_raises` takes exactly one exception type.";
    ZAP5046 = 5046 : "invalid @parametrize argument",
        "`@parametrize` takes a single `cases` list.";
    ZAP5047 = 5047 : "decorator on wrong target",
        "This decorator does not apply to the kind of declaration it was placed \
         on.";
    ZAP5048 = 5048 : "invalid dependency injection",
        "A handler parameter default `Depends(provider)` (I#466, D-0092) could \
         not be resolved into a request-time adapter: the provider must name a \
         top-level function, each provider parameter must itself be \
         `Depends(...)` (request-derived dependencies are not injected in v1), \
         and the dependency graph must be acyclic.";
    ZAP5049 = 5049 : "unknown decorator hook",
        "A behavioral `decorator` body may declare only `before(ctx)`, \
         `after(ctx, result)`, and/or `wrap(call)` hooks (D-0036). Any other \
         `def` in the body is not a recognized hook.";
    ZAP5050 = 5050 : "behavioral decorator on unsupported target",
        "A behavioral (`before`/`after`/`wrap`) decorator generates code around a \
         free `def`. Applying one to a struct, field, method, enum, or parameter \
         is not supported yet (epic #651); use a built-in or a declared \
         metadata-only decorator there.";
    ZAP5051 = 5051 : "decorator hook has the wrong parameters",
        "`before` takes one parameter (`ctx`); `after` takes two (`ctx, \
         result`). The declared hook's parameter count does not match (D-0036).";
    ZAP5052 = 5052 : "unsupported `wrap` decorator body shape",
        "A `wrap(call)` hook must be exactly a nested `def inner(*args):` whose \
         body forwards to the original via `call(*args)`, followed by \
         `return inner` (D-0036, #653). The body as written is not this shape: \
         a `wrap` hook may not also declare `before`/`after`, `inner` must take a \
         single `*args` forwarder, `call` may be used only as `call(*args)`, and \
         `*args` is a compile-time forwarding template — it is not a runtime \
         value that can be read, indexed, or iterated.";
    ZAP5053 = 5053 : "invalid behavioral decorator application",
        "A behavioral decorator could not be expanded: its arguments do not match \
         the `decorator`'s parameters, an `after(ctx, result)` hook was applied to \
         a function that returns nothing, or a hook used `ctx` other than as \
         `ctx.name` (the only context field exposed, D-0036).";
    ZAP5054 = 5054 : "`wrap` decorator does not return its inner callable",
        "A `wrap(call)` hook must end with `return inner`, returning the nested \
         function it defines (D-0036, #653). The hook either does not return, or \
         returns something other than the name of its nested `def`.";
    ZAP5055 = 5055 : "built-in decorator not available in core",
        "A built-in decorator named by the original spec is not available as a \
         core decorator (I#472, D-0109). `@inject` is **declined for core**: \
         dependency injection is provided by reflection-driven `Depends(...)` \
         adapters (D-0089/D-0092, I#466), not a core decorator. (`@cache` is no \
         longer here: it shipped in #666/D-0115 now that module-level state \
         exists, epic #661.) See SPEC.md, STABILITY.md and DECISIONS.md.";
    ZAP5056 = 5056 : "@cache requires value-hashable, memoizable parameters",
        "`@cache` (#666, D-0115) memoizes a function by its argument tuple, so \
         every parameter must be a **value-hashable** key and the function must \
         return a value to store. In v1 a key must be an **integer, `bool`, or \
         `str`**. A reference type — a `struct`/`enum`, or a collection \
         (`list`/`dict`/`set`) — is rejected: it would be keyed by identity, not \
         value, so two equal-but-distinct arguments would never hit and the cache \
         would silently give no benefit (and such a key cannot be hashed by value \
         today). `float`/`bytes`/a bare tuple/an optional/a function value are \
         likewise not value keys; a variadic/`**kwargs` collector is not a stable \
         key; and a function that returns nothing, takes no parameters, or is \
         generic has nothing to key or store. `@cache` is a free-function \
         decorator in v1 (not a method). Key on a scalar/`str` id and return a \
         value, or memoize by hand over a module-level dict.";
    ZAP5057 = 5057 : "invalid @derivable",
        "`@derivable(Trait)` (E3, #1290, epic #1248) registers a derivable trait \
         so a library can implement `@derive(Trait)` as a comptime generator. It \
         takes exactly one positional trait NAME (a bare identifier, e.g. \
         `@derivable(Serialize)`) and applies to a generic free function — the \
         generator generic, `def _derive_x[T](...)`. It is rejected here when: it \
         has no argument, more than one, or a keyword/non-identifier argument; it \
         is on a non-generic function or a non-function target; the trait name \
         collides with a compiler built-in derivable (`Eq`/`Ord`/`Json`/`Csv`/ \
         `Yaml`/`Repr`/`Hash`, which cannot be redefined in v1); or the same \
         trait name is registered by `@derivable` more than once.";
    ZAP5060 = 5060 : "generator tier-1 enum method not supported",
        "Generators on a tier-1 (unboxed-integer) enum method are not supported \
         yet — tier-1 enum methods do not lower at all yet, generator or not. \
         I#449 enabled generators on tier-3 data-carrying enum methods (I#429 \
         did the struct-method case). Define the generator as a free function, a \
         struct method, or a method on a data-carrying enum.";
    ZAP5061 = 5061 : "`main` cannot be a generator",
        "The entry point `main` must not contain `yield`.";
    ZAP5062 = 5062 : "generator must not declare a return type",
        "A generator returns an iterator over its yielded values, so it must not \
         declare a return type (I#67, D-0048).";
    ZAP5063 = 5063 : "generator return cannot carry a value",
        "In this version a generator's `return` must be bare; use plain \
         `return` to end iteration (I#67 v1).";
    ZAP5064 = 5064 : "`yield` requires a value",
        "In this version `yield` must carry a value (I#67 v1).";
    ZAP5070 = 5070 : "invalid scope on_error",
        "`scope(on_error=...)` expects `OnError.Cancel` or `OnError.Wait`.";
    ZAP5072 = 5072 : "invalid scope cancel_on",
        "`scope(cancel_on=...)` expects a list of `Signal`.";
    ZAP5073 = 5073 : "invalid scope grace",
        "`scope(grace=...)` must be an integer number of milliseconds.";
    ZAP5074 = 5074 : "unknown scope option",
        "`scope()` was given an option it does not recognise.";
    ZAP5075 = 5075 : "scope options must be keywords",
        "`scope()` options must be keyword arguments, e.g. \
         `on_error=OnError.Wait`.";
    ZAP5076 = 5076 : "unsupported spawn call",
        "`spawn` accepts a named function, a user-struct method call, or a \
         first-class function value, with all arguments supplied positionally \
         (no keyword, spread, or default filling). A bare lambda literal (e.g. \
         `spawn (lambda: ...)()`) must be bound to a name first.";
    ZAP5080 = 5080 : "non-exhaustive match",
        "A `match` on an enum does not cover every variant. Add the missing \
         arm(s) or a wildcard `_`.";
    ZAP5081 = 5081 : "pattern type mismatch",
        "An enum pattern cannot match a value of the scrutinee's type.";
    ZAP5082 = 5082 : "wrong field count in pattern",
        "A variant pattern binds a different number of fields than the variant \
         has.";
    ZAP5083 = 5083 : "type-switch over a non-`Any` scrutinee",
        "A type pattern `case T binding:` is a type-switch over an `Any` value \
         (#2158, ADR `decisions/lang/2158-any-type-switch.md`): it dispatches on \
         the value's RUNTIME type descriptor. The matched value's type is already \
         known at compile time, so the test is not a runtime decision — it is \
         dead code or a mistake, the same reasoning as the statically-decidable \
         `isinstance` lint (ZAP5142). Match on an `Any` value for a genuine \
         runtime type-switch, or branch on the known type directly. (An \
         `Unknown`/dynamic scrutinee is accepted leniently.)";
    ZAP5084 = 5084 : "`Any` type-switch without a `_` arm",
        "A `match` type-switch over an `Any` value has no `_` (wildcard) arm \
         (#2158, ADR `decisions/lang/2158-any-type-switch.md`). The set of types \
         an `Any` can hold is open (every scalar, every module's structs), so — \
         unlike an enum `match` (ZAP5080) — the compiler cannot check it for \
         exhaustiveness: a value whose type matches no arm silently falls through \
         doing nothing. Add a `case _:` arm to handle the residual explicitly \
         (even `case _: pass`). This is a non-fatal advisory warning; the program \
         stays legal. Suppress the site with a `# noqa` (optionally `# noqa: \
         ZAP5084`) pragma, or make it fatal in CI with `--warnings-as-errors`. \
         Mirrors the `Any`-overuse (ZAP5141) advisory.";
    ZAP5090 = 5090 : "invalid declaration target",
        "A declaration target must be a name (or a tuple of names).";
    ZAP5091 = 5091 : "misplaced `*rest`",
        "`*rest` is only valid as an element of a tuple destructuring target.";
    ZAP5092 = 5092 : "cannot destructure",
        "The value's type cannot be destructured with this pattern.";
    ZAP5093 = 5093 : "multiple `*rest` in target",
        "A tuple target may have at most one `*rest` element.";
    ZAP5094 = 5094 : "tuple destructuring arity mismatch",
        "The number of elements in the pattern does not match the tuple.";
    ZAP5100 = 5100 : "invalid heap cmp value",
        "`heap[T](cmp=...)` must be the string `\"min\"` or `\"max\"`.";
    ZAP5101 = 5101 : "heap cmp must be a literal",
        "`heap[T](cmp=...)` must be a string literal, not a computed value.";
    ZAP5102 = 5102 : "unknown heap keyword",
        "`heap[T](...)` has only the keyword argument `cmp`.";
    ZAP5103 = 5103 : "invalid heap arguments",
        "`heap[T](...)` takes only the keyword argument `cmp`.";
    ZAP5110 = 5110 : "sum type needs a variant",
        "A sum type cannot be constructed directly; construct one of its \
         variants.";
    ZAP5120 = 5120 : "equality without `__hash__`",
        "A type defines equality but no `__hash__`, yet is used as a dict/set \
         key; its hashing will not agree with its equality (D-0047).";
    ZAP5121 = 5121 : "invalid parameter list shape",
        "A `V **name` keyword-collector (#601) must be the last parameter and \
         appear at most once; it cannot carry a default or be a variadic. A \
         `TYPE... name` variadic must precede any keyword-collector.";
    ZAP5122 = 5122 : "invalid spread argument",
        "A `*expr` spread unpacks an iterable/list/tuple into positional \
         arguments, and `**expr` unpacks a `dict[str, V]` into keyword \
         arguments (#597). A `*`-spread of statically-unknown length can only \
         feed a variadic `TYPE... name` parameter, and `**expr` can only feed a \
         `V **name` keyword-collector; they must appear in Python order \
         (positionals, then `*`, then keywords, then `**`).";
    ZAP5123 = 5123 : "invalid display unpacking",
        "A `*expr` in a list/set/tuple display splices an iterable whose \
         elements have the display's element type; a `**expr` in a dict display \
         merges another `dict[K, V]` whose keys and values have the display's \
         key/value types (#598). The operand's type must agree with the \
         surrounding display.";
    ZAP5124 = 5124 : "call to deprecated function",
        "The called function or method is marked `@deprecated` (I#472, D-0109). \
         This is a non-fatal warning emitted at the use site so a Stable surface \
         can be retired with notice before removal (STABILITY.md §5). An \
         optional message (`@deprecated(\"use X\")`) is appended when present.";
    ZAP5125 = 5125 : "shared mutable global is not @shareable",
        "A mutable module-level global (#662, D-0112) whose type is not marked \
         `@shareable` is read or written. Under Zap's light concurrency model \
         (#661/#664, D-0113) coroutines share module state with no implicit \
         synchronization, so careless shared mutable access can race. This is a \
         non-fatal advisory warning — the program stays legal — not a dialect \
         switch. Silence it by marking the type `@shareable` (a trusted \
         assertion), using a `@shareable` primitive such as `Atomic`/`Mutex` or \
         a `concurrent` collection, declaring the global `const` (never warns), \
         or suppressing the one site with a `# noqa` (optionally `# noqa: \
         ZAP5125`) pragma. A team may make it fatal in CI with \
         `--warnings-as-errors` (off by default).";
    ZAP5126 = 5126 : "intrinsic enum capability cannot be overridden",
        "A tier-1 (constant) enum's equality and hashing are INTRINSIC — a member \
         equals another iff they share the same backing value (repeated values \
         are aliases, D-0018) — so `__eq__`/`__hash__` cannot be hand-written on \
         it (D-0139/#809). Ordering may be customized with `__cmp__` (it affects \
         only sort/heap order, never equality), but it must stay a strict total \
         order over distinct members.";
    ZAP5127 = 5127 : "@scoped struct must define __enter__ and __exit__",
        "A struct that is `@scoped` (#876, D-0159) — whether marked with the \
         `@scoped` decorator or `@scoped` implicitly by owning a `@scoped` field \
         (contagion) — MUST define both `__enter__` and `__exit__`. A `@scoped` \
         type is by definition a with-bound resource that participates in the \
         context-manager protocol (D-0069, I#185); a `@scoped` marker without the \
         methods is meaningless, and is caught at the definition rather than \
         deferred to the first `with` use. Add both methods (an owner that becomes \
         `@scoped` only by ownership must still hand-write them, D-0159 Q5).";
    ZAP5128 = 5128 : "@scoped value must be bound by `with`",
        "A freshly produced `@scoped` value (#876, D-0159) may appear only as the \
         head of a `with` (`with Arena() as a:`) or as the immediate right-hand \
         side of an assignment into a `@scoped` field (ownership transfer to an \
         owner that is itself `@scoped`). A detached construction (`a = Arena()`), \
         a `return` of a freshly produced `@scoped` value, a store into a \
         non-`@scoped` slot, or passing one to a retaining call would leave the \
         resource with no bounding scope and leak its deterministic cleanup. Bind \
         it with `with`, or move it into a `@scoped` field.";
    ZAP5129 = 5129 : "@scoped value escapes its `with` scope",
        "A `with`-bound `@scoped` value (#876, D-0159) may not outlive its `with` \
         scope: returning it, storing it into a longer-lived slot, or carrying it \
         across a `spawn` / `scope:` boundary (coroutine-local, D-0158 decision 7) \
         is a compile error, because its resource is torn down at `with`-exit and \
         any surviving reference would dangle. Use it only within its own `with` \
         block.";
    ZAP5130 = 5130 : "invalid arena allocation",
        "An arena allocation (`a.alloc(...)` / `a.new(...)`, #553, D-0158) is \
         malformed. Arena v1 is LEAF-ONLY: an allocated object must be pointer-free \
         — a `bytes` buffer (`a.alloc(bytes, n)`) or a struct whose every field is a \
         scalar (`a.new(LeafStruct, ...)`). A pointer-holding type, an unsupported \
         element type, or a wrong argument shape is rejected here. Leaf-only erases \
         the `arena -> heap` edge, which pointerful arena objects (v2) need #714's \
         generational write-barrier for; express arena-internal links as scalar \
         indices into the arena instead.";
    ZAP5131 = 5131 : "arena-allocated value escapes its arena block",
        "A value whose provenance is \"allocated in arena `a`\" — anything returned \
         by `a.alloc`/`a.new`, and anything derived from it by field, element, or \
         slice access — is region-bound to `a`'s `with` block and may not outlive it \
         (#553, D-0158 §3, the compile-time dual of D-0151). Returning it, storing \
         it into a longer-lived slot (a heap-object field, a collection, a module \
         global, an outer arena), capturing it in a closure, boxing it behind an \
         escaping interface, or carrying it across a `spawn` / `scope:` boundary is \
         a compile error — the arena's backing memory is freed at block exit, so \
         there is no safe heap fallback. Passing it to a C `extern` for the call's \
         duration is a permitted borrow. Keep the value within its arena's block.";
    ZAP5132 = 5132 : "arena size exceeds cap",
        "An `arena(size=…, cap=…)` is opened with a statically-known `size` greater \
         than its `cap` (#553, D-0158) — the arena could never satisfy its own \
         initial reservation, so it is a contradiction the compiler rejects rather \
         than letting it become a latent runtime `MemoryError`. Lower `size`, raise \
         `cap`, or drop one of them. (This static check fires only when both \
         arguments are compile-time constants; a `size`/`cap` computed at runtime is \
         still bounds-checked at `arena()` open.)";
    ZAP5133 = 5133 : "invalid @multiversion",
        "A `@multiversion(...)` function decorator (#944, ISA-acceleration epic \
         #139) is malformed. It applies to a free function and takes one or more \
         positional CPU-feature tier NAMES as string literals — stable names from \
         the `cpu_features` taxonomy (#943): x86 `\"sse2\"`, `\"sse4.2\"`, `\"avx2\"`, \
         `\"avx512f\"`; aarch64 `\"neon\"`, `\"aes\"`, `\"sha2\"`, `\"crc32\"`, `\"dotprod\"`, \
         `\"i8mm\"`, `\"sve\"`, `\"sve2\"`, `\"sme\"` — plus the MANDATORY `\"default\"` \
         portable fallback, so there is never a \"no implementation for this CPU\" \
         hole. The compiler compiles one clone per tier and dispatches to the best \
         one the host supports at runtime (the lower tiers / the other arch's names \
         are simply never selected). Keyword arguments, a non-string tier, an \
         unknown feature name, or a missing `\"default\"` is rejected here.";
    ZAP5134 = 5134 : "@target_feature function called outside `unsafe`",
        "A `@target_feature(\"feat\")` function (#963, ISA-acceleration epic #139, \
         D-0200) is compiled with a CPU feature enabled, so calling it on a CPU \
         that lacks the feature is an illegal-instruction trap (SIGILL) the type \
         system cannot rule out. A direct call is therefore permitted only inside \
         an `unsafe:` block, where you assert the feature is present — typically \
         after an `arch.cpu_has(\"feat\")` check, e.g. `if arch.cpu_has(\"avx2\"): \
         unsafe: y = f(x)`. For automatic, safe dispatch across CPUs, prefer a \
         `@multiversion(...)` function instead (its clones are called only by the \
         resolver, never unguarded). The `@target_feature` decorator itself is \
         validated under ZAP5133's sibling rules (one positional feature name from \
         the `cpu_features` taxonomy, not `\"default\"`).";
    ZAP5135 = 5135 : "strview escapes its backing's frame",
        "A borrowed `strview` (#1082, borrowed-bytes RFC, discussion #1097) is a \
         non-owning view of another string's bytes, valid only while its backing \
         string is live. It is therefore affine and may not be stored anywhere \
         that could outlive the frame holding the backing: it may NOT be a struct \
         field type, a module-global type, a collection element / dict key-or-value \
         type, or a function RETURN type. Within a function a `strview` local is \
         fine — it keeps its own backing alive (the view embeds the backing as a \
         traced pointer, rewritten on a moving-GC evacuation), and a `strview` \
         PARAMETER is the intended read-only borrowing API. To keep bytes past the \
         backing's lifetime, materialize an owned copy with `.str()`. (Cross-frame \
         returning a view of a parameter needs lifetime tracking deferred past v1.)";
    ZAP5136 = 5136 : "invalid @exception application",
        "An `@exception` struct marker (#1278) is malformed. It applies to a \
         `struct` and takes an OPTIONAL single positional naming the parent \
         exception type: `@exception` makes the struct a catchable exception on \
         its own, and `@exception(Parent)` additionally groups it under another \
         `@exception` struct so `except Parent` catches it. Keyword arguments, \
         more than one argument, or a parent that is not a bare type name is \
         rejected here.";
    ZAP5137 = 5137 : "@exception parent is not an exception type",
        "The parent named in `@exception(Parent)` (#1278) must itself be a \
         `struct` carrying the `@exception` marker. A family is built out of \
         exceptions only: the parent is an ordinary `@exception` (a family root \
         is not a distinct kind and is itself raiseable), exactly like the \
         built-in `LookupError ⊃ IndexError` or Python's `OSError ⊃ \
         FileNotFoundError`. The named type is either undefined, not a struct, or \
         a struct without `@exception`. This marker adds ONLY a catch-family edge \
         — it is NOT struct inheritance (no fields or methods are inherited), so a \
         plain struct can never be an exception parent.";
    ZAP5138 = 5138 : "exception family has a cycle",
        "The `@exception(Parent)` edges (#1278) form a cycle (e.g. `A` names `B` \
         as its parent and `B` names `A`, or a type names itself). An exception \
         family is a forest: each member has at most one parent and the parent \
         chain must terminate at a root. Break the cycle so every member reaches \
         a family root.";
    ZAP5139 = 5139 : "cannot raise a non-exception type",
        "`raise X(...)` requires `X` to be a struct carrying the `@exception` \
         marker (#1278). Raising a plain struct is rejected so that a value type \
         is never accidentally thrown (the former `raise Point(\"oops\")` footgun). \
         Mark the type `@exception` (optionally grouping it under a family with \
         `@exception(Parent)`), or raise one of the built-in exception types.";
    ZAP5140 = 5140 : "cannot catch a non-exception type",
        "An `except T` clause names a type `T` that is neither a built-in \
         exception nor a struct carrying the `@exception` marker (#1278). Only \
         exceptions can be caught. Mark `T` `@exception` if it is meant to be \
         raised and caught, or catch its `@exception` family parent / a built-in \
         exception instead.";
    ZAP5141 = 5141 : "`Any` used where a type parameter would serve",
        "A declaration uses the universal `Any` type in a position a generic \
         type parameter `[T]` would usually cover — a function parameter type, a \
         function return type, or a struct field — including as a container \
         element (`list[Any]`, `dict[str, Any]`). `Any` is the \
         dynamic-boundary escape hatch (#1724, ADR \
         `decisions/lang/1724-any-type.md`), not the default: it erases the \
         static type, costs a box plus a runtime-checked unbox, and spreads \
         through every container and helper it touches — the very pre-generics \
         `interface{}` sprawl Zap was designed to avoid. A type parameter \
         monomorphizes with zero runtime type cost and keeps the type visible. \
         This is a non-fatal advisory warning — `Any` stays legal — not a \
         dialect switch. Prefer a generic (`fn first[T](list[T] xs) -> T`). If \
         the boundary is genuinely dynamic (decoding data of unknown shape, \
         serde, FFI, the reflection APIs), mark the declaration `@dynamic` (on \
         the `fn`, a single parameter, a struct field, or the `struct`) to opt \
         out, or suppress the one site with a `# noqa` (optionally `# noqa: \
         ZAP5141`) pragma. A team may make it fatal in CI with \
         `--warnings-as-errors` (off by default). Mirrors the `@shareable` / \
         `@scoped` contagion lints.";
    ZAP5142 = 5142 : "`isinstance` is statically decidable",
        "An `isinstance(x, T)` test has a statically-typed (non-`Any`) first \
         argument, so Zap already knows the answer at compile time and folds it \
         to a constant `True`/`False` (#1383). Unlike Python, a value's static \
         type is fixed and known, so the test is not a runtime decision — it is \
         either always true or always false, which usually signals dead code or \
         a misunderstanding. This is a non-fatal advisory warning; the program \
         stays legal. Use `isinstance` on an `Any` value for a genuine runtime \
         type test, or drop the redundant check. Suppress the site with a \
         `# noqa` (optionally `# noqa: ZAP5142`) pragma.";
    ZAP5143 = 5143 : "malformed `@repr`",
        "`@repr(...)` (C FFI, #542, docs/design/c-ffi.md §4) selects a type's \
         memory representation and takes exactly one representation keyword. The \
         only representation supported today is `@repr(c)` — a C-ABI struct with \
         guaranteed field order, padding and alignment. Write `@repr(c)` on a \
         `struct`; a missing, extra, keyword, or non-`c` argument is rejected \
         (`@repr(packed)` and other reprs are reserved for later).";
    ZAP5144 = 5144 : "non-C field in a `@repr(c)` struct",
        "Every field of a `@repr(c)` struct (C FFI, #542) must be a C-ABI type, \
         so the aggregate has a well-defined C layout and holds no GC references \
         (it stays a collector leaf). Allowed: the fixed-width integers \
         (`int8/16/32/64`, `uint8/16/32/64`), `float32`/`float64`, `bool`, \
         `char`, the `c_*` aliases, the raw pointers `cptr[T]`/`cstr`/`cvoid`, \
         and a NESTED `@repr(c)` struct. Rejected: GC references (`str`, \
         `bytes`, `list`/`dict`/`set`, `Optional[...]`, a class instance) and \
         any non-`@repr(c)` struct (its Zap layout is unspecified, D-0051, so it \
         must not be embedded into a C aggregate). Marshal a Zap `str`/`bytes` \
         across the boundary with a `cstr`/`cptr` instead of storing it inline.";
    ZAP5145 = 5145 : "non-C type in an `extern \"c\"` signature",
        "Every parameter and return type of an `extern \"c\"` function (C FFI, \
         FFI-3 / #543) must be a C-boundary type so the call is a direct C call \
         with no marshalling interpreter. Allowed: the fixed-width integers \
         (`int8/16/32/64`, `uint8/16/32/64`), `usize`, `float32`/`float64`, \
         `bool`, `char`, the `c_*` aliases, and the raw pointers \
         `cptr[T]`/`cstr`/`cvoid` (`cvoid`/`void` in return position only). A \
         `@repr(c)` struct crosses the boundary BY POINTER only in this version \
         (`cptr[T]`); by-value aggregate passing (SysV/AAPCS register \
         classification) is tracked in #2225. A Zap GC value (`str`, `bytes`, a \
         `list`/`dict`/`set`, `Optional[...]`, a tuple, a class instance, a \
         function value) cannot be handed to C directly: pass a `cptr`/`cstr`, or \
         pin it for the call with `with pin(...)`; automatic value marshalling is \
         FFI-4 (#544).";
    ZAP5146 = 5146 : "`with pin(...)` operand is not pinnable",
        "`with pin(x) as p:` (C FFI, FFI-3 / #543) excludes a Zap heap buffer \
         from the moving collector for the block so its address can be handed to \
         C (`p.ptr`, `p.len`). Its operand must be a GC-managed byte buffer — a \
         `bytes`, `str`, or `bytearray` (FFI-4 / #544); numeric `array` \
         marshalling is a tracked FFI follow-up. A scalar, a `cptr`/`cstr` \
         (already a raw C pointer, nothing to pin), or a class instance is not a \
         pinnable buffer.";
    ZAP5147 = 5147 : "invalid `ffi` memory-surface call",
        "The `ffi` module (C FFI, FFI-4 / #544, docs/design/c-ffi.md §5) is the \
         user-facing memory/lifetime surface over the pin/root/finalizer runtime: \
         `ffi.root(obj) -> Handle` (keep a Zap pointer live + pinned while C holds \
         it; `h.release()` to drop it), `ffi.to_cstr(s) -> bytes` / \
         `ffi.from_cstr(p)` (NUL-terminated C-string marshalling), \
         `ffi.unroot(id)`, and \
         `ffi.on_finalize(obj, free_fn, raw)` (run a C free function when `obj` is \
         collected). The free function must be a declared `extern \"c\"` function \
         naming the resource it frees; the other calls take the argument types \
         shown above.";
    ZAP5148 = 5148 : "malformed `leaf(...)` region head",
        "`with leaf(n) as b:` (C FFI, FFI-4 / #544, docs/design/c-ffi.md §5) \
         allocates a zeroed, pointer-free buffer of `n` bytes, excluded from the \
         moving collector for the block, whose `b.ptr` / `b.len` are handed to C \
         (e.g. a read target). `leaf()` takes exactly one argument: an `int64` byte \
         count.";
    ZAP5149 = 5149 : "`ffi.checked(...)` argument is not a direct `extern \"c\"` call",
        "`ffi.checked(call)` / `ffi.checked_code(call)` (C FFI, FFI-5 / #545, \
         docs/design/c-ffi.md §8) wrap a SINGLE foreign call so the compiler can \
         capture its failure signal (errno / return code) at the boundary and \
         raise a typed exception. The first argument must therefore be a direct \
         call to a function declared in an `extern \"c\":` block — e.g. \
         `ffi.checked(open(path, flags))` — not a variable, a nested expression, \
         or a call to an ordinary Zap function.";
    ZAP5150 = 5150 : "invalid `ffi.checked(...)` failure sentinel",
        "`ffi.checked(call [, fails=N | fails_negative=true])` (C FFI, FFI-5 / \
         #545) raises when the wrapped call returns its failure sentinel, reading \
         errno at the boundary. The default sentinel is `-1` for a signed-integer \
         return and NULL for a pointer (`cptr`/`cstr`) return; `fails=N` (an \
         integer literal) or `fails_negative=true` overrides it for an integer \
         return. `fails=`/`fails_negative=` do not apply to a pointer return \
         (use the NULL default), may not both be given, and a `void` / float \
         return has no failure sentinel at all.";
    ZAP5151 = 5151 : "invalid `ffi.checked_code(...)` call",
        "`ffi.checked_code(call, ok=N)` (C FFI, FFI-5 / #545) treats the wrapped \
         call's RETURN VALUE as the error code and raises an `OSError` when it is \
         not `ok` (no errno is read). The wrapped `extern \"c\"` call must return \
         a fixed-width integer, and `ok=` must be an integer literal (default \
         `0`). A pointer / `void` / float return is not an error-code convention — \
         use `ffi.checked(...)` for an errno-and-sentinel API.";
    ZAP5152 = 5152 : "conflicting `ffi.checked(...)` sentinel options",
        "`ffi.checked(...)` (C FFI, FFI-5 / #545) accepts at most one of `fails=N` \
         and `fails_negative=true`: they describe two different failure sentinels \
         for the same return and cannot both apply. Keep the one that matches the \
         C function's documented convention.";
    ZAP5153 = 5153 : "invalid `ffi.checked(..., errcheck=...)` predicate",
        "`ffi.checked(call, errcheck=pred)` (C FFI, FFI-5 follow-up / #2241, \
         docs/design/c-ffi.md §8) replaces the built-in failure sentinel with a \
         user predicate for conditions outside the `fails=`/`fails_negative=` \
         vocabulary. `pred` must be a bare reference to a TOP-LEVEL `def` (so it \
         captures nothing) taking a single parameter whose type accepts the \
         wrapped call's return value and returning `bool` — e.g. \
         `def failed(int32 rc) -> bool: return rc < 0 or rc == 42`, then \
         `ffi.checked(f(x), errcheck=failed)`. A lambda, a local variable, a \
         method, or an `extern \"c\"` function is not accepted. The predicate \
         runs AFTER the boundary on the already-captured errno, never in the \
         capture gap.";
    ZAP5154 = 5154 : "conflicting `ffi.checked(...)` failure options",
        "`ffi.checked(...)` (C FFI, FFI-5 follow-up / #2241) accepts at most one \
         failure specification: `errcheck=` supplies a complete predicate, so it \
         may not be combined with `fails=N` or `fails_negative=true`. Keep either \
         the predicate OR a sentinel.";
    ZAP5155 = 5155 : "invalid `ffi.checked_code(..., strerror=...)` hook",
        "`ffi.checked_code(call, strerror=fn)` (C FFI, FFI-5 follow-up / #2241, \
         docs/design/c-ffi.md §8) renders the raised `OSError` message with a \
         library's own domain text instead of the bare `error code <rc>`. `fn` \
         must be a bare reference to a declared `extern \"c\"` function taking a \
         single integer argument (the code) and returning a C string \
         (`cstr`) — e.g. `gai_strerror`, `sqlite3_errstr`, `curl_easy_strerror`, \
         `zError`. It is called on the cold failure path through the normal FFI-0 \
         boundary bracket (it is user-supplied, so it is not assumed leaf). A Zap \
         function, a lambda, or a wrong signature is not accepted.";
    // ZAP5153-5155 above are the FFI-5 follow-up (#2241 / PR #2245).
    // ZAP5156 (the #2237 `with pin` complex128 deferral guard) was RETIRED by
    // #2247: a `complex128` array's `(re, im)` f64-pair element is byte-identical
    // to C99 `double _Complex` (verified by the `borrow_complex` golden), so it
    // now pins like the real dtypes with no diagnostic. The number is not reused.
    // ZAP5157-5159 are the FFI-5 out-param follow-up (#2244).
    ZAP5157 = 5157 : "invalid `ffi.out(...)` out-param marker",
        "`ffi.out(var)` (C FFI, FFI-5 follow-up / #2244, docs/design/c-ffi.md §8) \
         names the out-parameter of an `ffi.checked_out(...)` call — the argument \
         whose ADDRESS the C function writes a status code into. It is valid ONLY \
         as an argument of the wrapped `extern \"c\"` call inside \
         `ffi.checked_out(...)`, and its own argument must be a bare local \
         variable of a fixed-width integer type (the status slot read back after \
         the boundary), e.g. \
         `status: int32 = 0` then \
         `ffi.checked_out(api(x, ffi.out(status)), code=status, ok=0)`. A nested \
         expression, a non-integer variable, or an `ffi.out(...)` used anywhere \
         other than a `checked_out` out-param is rejected here.";
    ZAP5158 = 5158 : "invalid `ffi.checked_out(...)` call",
        "`ffi.checked_out(call, code=var, ok=N [, errno=true] [, strerror=fn])` \
         (C FFI, FFI-5 follow-up / #2244, docs/design/c-ffi.md §8) wraps a C API \
         that reports failure through an out-parameter (an `int*` the caller \
         passes by address) rather than through the return value. The first \
         argument must be a direct `extern \"c\"` call carrying EXACTLY ONE \
         `ffi.out(var)` marker; `code=` must name that same out-param variable \
         (which holds the status read back AFTER the boundary — caller memory \
         `exitsyscall` never clobbers); `ok=` is the success code (an integer \
         literal, default `0`); the optional `errno=` is a bool literal. A missing \
         or duplicated `ffi.out(...)` marker, a `code=` that names a different \
         variable, a non-literal `ok=`, a non-bool `errno=`, or an unknown keyword \
         is rejected here.";
    ZAP5159 = 5159 : "conflicting `ffi.checked_out(...)` options",
        "`ffi.checked_out(...)` (C FFI, FFI-5 follow-up / #2244) accepts at most \
         one failure-message convention: `errno=true` maps the out-param code \
         through the errno hierarchy (`strerror(errno)`), while `strerror=fn` \
         decodes it with a library's own domain mapper. They describe the same \
         code two incompatible ways and may not both be given. Keep `errno=true` \
         for a POSIX errno-shaped out-param, or `strerror=fn` for a domain code.";
    // ZAP5160-5162 are the FFI-6 callbacks surface (#546, docs/design/c-ffi.md §6).
    ZAP5160 = 5160 : "invalid `cfn` coercion",
        "A `cfn[(A, B) -> R]` C function pointer (C FFI, FFI-6 / #546, \
         docs/design/c-ffi.md §6) is a bare C-ABI code address a C library stores \
         and later calls. Only a value that has NO captured environment may become \
         one: a bare reference to a top-level `def` (non-capturing by \
         construction, lowered to a synthesized C-ABI reverse-boundary trampoline), \
         or an `extern \"c\"` function's own address. A `lambda`, a local closure \
         variable, a bound method, or any other expression is rejected — it would \
         need a captured environment C cannot carry. A `cfn` is strictly disjoint \
         from a Zap `fn(...)->...` value (I#163): the two never convert in either \
         direction.";
    ZAP5161 = 5161 : "malformed `cfn` type or signature mismatch",
        "A `cfn[(A, B) -> R]` C function pointer (C FFI, FFI-6 / #546) takes \
         exactly one argument, a callback signature written in the `fn`-less arrow \
         form `(A, B) -> R`, and every parameter and the return must be a C-ABI \
         type (a C callback is invoked with the C ABI, so a GC value in its \
         signature is as unsound as one in a direct `extern` signature). This also \
         fires when the coerced top-level `def`'s signature does not match the \
         `cfn` target — a different arity, parameter type, or return type — since \
         the trampoline is emitted to a fixed ABI. Write e.g. \
         `cfn[(c_int, cptr[cvoid]) -> c_int]` and a `def` of exactly that shape.";
    ZAP5162 = 5162 : "invalid `ffi.from_handle(...)` use",
        "`ffi.from_handle(userdata) -> T` (C FFI, FFI-6 / #546, \
         docs/design/c-ffi.md §6) recovers the rooted Zap object carried through a \
         C callback's `void*` userdata — the generation-tagged handle id an \
         `ffi.root(obj)` produced. It takes exactly one raw-pointer argument (the \
         `cptr[cvoid]`/`cstr` userdata, or a `Handle`), and its result type `T` \
         must be fixed by the binding or an annotation so the recovered object is \
         typed. A stale, released, or invalid id raises a catchable error at \
         runtime; a wrong arity or a non-pointer argument is rejected here.";
    // ZAP5163-5166 are the FFI-7 `link:`-block build directives (#547,
    // docs/design/c-ffi.md §10). They fire at build time (link is a build
    // concern, not runtime/codegen), when the merged module's `link:` directives
    // are resolved against the declaring package before the native compile/link.
    ZAP5163 = 5163 : "`link source` file not found",
        "A `link: source \"<path>\"` directive (C FFI, FFI-7 / #547, \
         docs/design/c-ffi.md §10) names a vendored C source file to compile and \
         link into the program, but no readable file exists at that path. The \
         path is resolved relative to the directory of the `.zap` file that \
         declares the `link:` block (so a `-sys` package vendors its C under its \
         own source tree, e.g. `source \"csrc/shim.c\"`). Check the spelling and \
         that the file ships with the package.";
    ZAP5164 = 5164 : "`link static` archive not found",
        "A `link: static \"<name>\"` directive (C FFI, FFI-7 / #547, \
         docs/design/c-ffi.md §10) statically links a vendored archive, resolved \
         relative to the declaring `.zap` file's directory as `lib<name>.a` (or, \
         when the value ends in `.a`, as that literal relative path). No such \
         archive was found. Vendor the `.a` under the package source tree, or use \
         `system \"<name>\"` to link a system-provided library instead. (Linking a \
         system-installed static library is a tracked follow-up.)";
    ZAP5165 = 5165 : "invalid `link` library name",
        "A `link: system \"<name>\"` or `link: static \"<name>\"` directive (C \
         FFI, FFI-7 / #547, docs/design/c-ffi.md §10), or an FFI-7a (#2322) \
         `link: pkg_config \"<name>\"` / `cflags_from_pkg_config \"<name>\"` \
         probe, takes a name that becomes a linker or `pkg-config` argument \
         (`-l<name>`, `lib<name>.a`, or `pkg-config <name>`). The name is empty or \
         contains characters that are not a bare token (whitespace, a path \
         separator, or a shell metacharacter), which is rejected so a directive \
         can never inject extra linker / pkg-config / shell arguments. Use a \
         plain name such as `pq`, `z`, or `libpq`.";
    ZAP5166 = 5166 : "`link` path escapes its package",
        "A `link: source`/`static` path (C FFI, FFI-7 / #547, \
         docs/design/c-ffi.md §10) must be a relative path that stays within the \
         directory of the `.zap` file that declares it: it may not be absolute \
         and may not use `..` to escape that directory. This keeps a dependency's \
         `link:` block from reaching an arbitrary file on the builder's machine \
         to compile or link (a supply-chain guardrail; see §13). Vendor the C \
         source or archive under the package's own source tree and reference it \
         by a package-relative path.";
    ZAP5167 = 5167 : "`ffi.allocator` misuse",
        "An `ffi.allocator()` call (C FFI, FFI-8 / #548, docs/design/c-ffi.md §9) \
         was given an argument, or an internal allocator-accounting accessor \
         (`ffi._alloc_live`/`_alloc_bytes`/`_alloc_count`, behind the `Allocator` \
         methods) was called with the wrong shape. `ffi.allocator()` takes no \
         arguments and returns an `Allocator`; hand its `.opaque()` token to a C \
         library's own allocator-registration API and read accounting back with \
         `.live_bytes()` / `.bytes()` / `.allocations()`.";
    ZAP5168 = 5168 : "`Allocator.set_limit` misuse",
        "`Allocator.set_limit(n)` (C FFI, FFI-8 / #548, docs/design/c-ffi.md §9) \
         takes a single `int64` byte cap on the allocator's outstanding live \
         bytes (0 = unlimited); once the cap is reached a registered allocation \
         hook returns NULL, the C library's own out-of-memory path. The limit \
         was not a valid `int64`.";
    // ZAP5169 is the FFI-6b callback error-return sentinel (#2260,
    // docs/design/c-ffi.md §6), the `ffi.callback(f, on_uncaught=...)` wrapper.
    ZAP5169 = 5169 : "invalid callback error sentinel",
        "`ffi.callback(f, on_uncaught=<sentinel>)` (C FFI, FFI-6b / #2260, \
         docs/design/c-ffi.md §6) makes a `cfn` callback return a chosen value to \
         C when its body raises an uncaught Zap exception, instead of aborting the \
         process (the default). The wrapper takes the bare top-level `def` (or \
         `extern \"c\"` function) that fills a `cfn` as its one positional \
         argument, plus the keyword `on_uncaught`. The sentinel must be a \
         compile-time literal whose type matches the `cfn` target's return: an \
         integer literal for an integer return, `0`/NULL for a pointer return, and \
         for a `void`/`cvoid` callback `on_uncaught` must be omitted (there is \
         nothing to return — the exception is swallowed and control returns to C). \
         A mismatched, non-literal, or missing/surplus sentinel, or any other \
         misuse of `ffi.callback`, is rejected here.";

    // ZAP5170-5172 are the FFI-10 `zap bindgen` header→binding generator
    // (#550, docs/design/c-ffi.md §15 item 11). They are *tool* conditions
    // reported by the `zap bindgen` subcommand (not source-compile diagnostics):
    // the header is read, clang is driven as a subprocess to parse it, and the
    // emitted `-sys` module is produced. An *unsupported C construct* is never
    // one of these — it becomes a skip-with-`# NOTE:` comment in the output.
    ZAP5170 = 5170 : "bindgen: C header not found",
        "`zap bindgen <header>` (C FFI, FFI-10 / #550, docs/design/c-ffi.md §15) \
         could not read the C header at the given path. Check the spelling and \
         that the file exists; pass include directories the header needs with \
         `-I<dir>` (forwarded to clang).";
    ZAP5171 = 5171 : "bindgen: `clang` could not be run",
        "`zap bindgen` (C FFI, FFI-10 / #550) parses the C header by running \
         `clang` as a subprocess (the chosen engine — no libclang dependency). \
         The `clang` program could not be launched. Install clang (the C-FFI \
         build/link toolchain already requires a C compiler) and ensure it is on \
         `PATH`, or pass `--clang <path>`.";
    ZAP5172 = 5172 : "bindgen: clang failed to parse the header",
        "`zap bindgen` (C FFI, FFI-10 / #550) ran `clang` but it reported errors \
         parsing the header, so no bindings were generated. The clang diagnostics \
         are shown; the header likely needs extra include paths (`-I<dir>`) or \
         macro definitions (`-D<name>`), which `zap bindgen` forwards to clang.";

    // ZAP5173 is the FFI-11 experimental arena-backed C allocator (#551,
    // docs/design/c-ffi.md §9 option 3 + Appendix A), `a.c_allocator()`.
    ZAP5173 = 5173 : "`arena.c_allocator` misuse",
        "`a.c_allocator()` (C FFI, FFI-11 / #551, docs/design/c-ffi.md §9 \
         option 3 + Appendix A) is an EXPERIMENTAL method on a `with arena(...) \
         as a:` handle: it returns a `CArena`, an arena-backed C allocator \
         context whose `.opaque()` token a trusted leaf library's own \
         allocator-registration API receives (through its `opaque`/`pAppData` \
         channel) so the library's allocations land in the arena's non-moving, \
         bulk-freed region instead of system `malloc`. It takes no arguments. It \
         is sound ONLY for a library that allocates synchronously, on the \
         calling coroutine's own thread, inside the `with arena` block; a \
         library allocating on a background thread, from an async/signal path, \
         or before GC init must use the system-`malloc`-backed `ffi.allocator()` \
         (FFI-8) instead. Like every arena value, the `CArena` may not escape \
         the block (ZAP5129/ZAP5131).";

    // ---- ZAP6xxx — lowering / IR / codegen (Experimental) ------------------
    ZAP6001 = 6001 : "lowering error",
        "The front-end accepted the program but it could not be lowered to IR. \
         The message gives the specific reason.";
    ZAP6002 = 6002 : "re-raise outside a handler",
        "A bare `raise` (re-raise the active exception) appears where no \
         exception is being handled. A bare `raise` is only meaningful \
         lexically inside an `except` handler, where it re-raises the exception \
         that handler caught (#657, D-0116, Python parity D-0007). Unlike \
         Python — which defers this to a runtime `RuntimeError: No active \
         exception to re-raise` — Zap tracks the active exception lexically and \
         per function, so it can reject the impossible cases at compile time: a \
         bare `raise` in a `try` body, in an `else`/`finally`, at top level, or \
         in a function merely *called* from a handler. Name the exception to \
         raise (`raise E(...)`), or move the bare `raise` into the `except` \
         block that should re-raise.";

    // ---- ZAP6xxx — package registry (Experimental, D-0070 §4; I#236) -------
    // The registry client is a host-side (back-end-category) tool surface; its
    // conditions carry stable codes so an agent can map a failure to a fix
    // without parsing prose (D-0071). Codes name conditions; severity is on the
    // diagnostic (e.g. ZAP6102 is a warning).
    ZAP6100 = 6100 : "package checksum mismatch",
        "A downloaded registry package's content hash does not match the \
         `zap1:` checksum pinned in the index or the lockfile. The package was \
         discarded; the bytes have been tampered with or corrupted, or the \
         lockfile pins a different version's content.";
    ZAP6101 = 6101 : "package archive digest mismatch",
        "A downloaded registry archive's byte digest does not match the one the \
         index records. This is the cheap pre-unpack transfer check; re-fetch \
         the archive, which may have been truncated or corrupted in transit.";
    ZAP6102 = 6102 : "yanked version selected",
        "Resolution selected a version that has been yanked from the registry. \
         A yanked version still builds for an existing lock, but a fresh \
         resolve should raise the requirement's minimum to an unyanked version.";
    ZAP6103 = 6103 : "toolchain too old for package",
        "A registry package declares a `min_zap` toolchain version newer than \
         the one in use. Upgrade the Zap toolchain, or pin an earlier version \
         of the package whose `min_zap` this toolchain satisfies.";
    ZAP6104 = 6104 : "registry package name conflict",
        "A registry package name is invalid, reserved, or normalizes to the \
         same identity as another dependency (names fold case and `-`/`_`, so \
         `json-lib` and `json_lib` are the same). Rename or deduplicate it.";
    ZAP6105 = 6105 : "malformed or unreachable registry index",
        "A registry's `config.json` or a package index file could not be \
         fetched or parsed, or a requested version is absent from the index. \
         Check the index base URL and network access.";

    // ---- `zap publish` write path (Experimental, D-0083; I#237) -----------
    ZAP6106 = 6106 : "package version already published",
        "`zap publish` refused to overwrite a `(name, version)` that the index \
         already records. Published versions are immutable (D-0027 §4): bump \
         the `[package].version` and publish again, or `yank` the old one.";
    ZAP6107 = 6107 : "incomplete package for publish",
        "`zap publish` requires a well-formed `[package]` table: a `name` that \
         is a valid, non-reserved registry name and a `version` that parses as \
         SemVer. Fix `zap.toml` and retry.";
    ZAP6108 = 6108 : "registry publish target unavailable",
        "`zap publish` can write to a static index served from a local path or \
         `file://` URL, but the chosen target needs the hosted, authenticated \
         write API (an `https://` index), which is not yet deployed (gated on \
         the org move, D-0027 §5.2/§7). Publish to a local/`file://` index, or \
         point `--index`/`ZAP_REGISTRY` at one.";
    ZAP6109 = 6109 : "missing or invalid registry credentials",
        "A registry operation needs an authentication token (`zap login`), or \
         the stored token is empty/unreadable. Tokens live outside the repo in \
         `$ZAP_CACHE/credentials` and are only consumed by the hosted write \
         API; a local/`file://` index needs none.";

    // ---- ZAP7xxx — const-eval / comptime engine (Experimental; #1256, #1249) --
    // The compile-time evaluation engine (`crates/comptime`, epic #1249) runs a
    // pure, bounded subset of Zap at compile time. Its failures carry stable
    // codes so a tool/agent can key off the condition without parsing prose, and
    // so the `@derive` diagnostics (#1256, HQ4) read like any other front-end
    // error. Severity is on the diagnostic, not the code.
    ZAP7001 = 7001 : "comptime evaluation error",
        "The compile-time evaluator rejected a construct or hit a fault while \
         folding comptime code (epic #1249): a construct outside the pure \
         comptime fragment (I/O, FFI, spawn, channels, recursion, floats/bigint, \
         `match`, …, reported as `not available at comptime`), a value fault \
         (division by zero, an out-of-range index), or a resource cap (the fixed \
         step/recursion budget). The message names the specific construct and \
         the span points at it.";
    ZAP7002 = 7002 : "error raised by comptime code",
        "A library's compile-time generator deliberately aborted compilation \
         with `comptime.error(at, msg)` (the Zig `@compileError` model, #1256) — \
         for example a codec that does not support a particular field type. The \
         message is the library author's own text and the span points at the \
         offending declaration (typically the user's field). This is a \
         library-authored diagnostic, not a compiler fault.";
    ZAP7003 = 7003 : "cannot derive trait for type",
        "A `@derive(X)` could not be applied to a type (#1256, epic #1249): the \
         derived trait's generator cannot handle one of the type's fields or \
         variants. The diagnostic points at the user's own offending field and, \
         for a nested cause, renders the `required because of …` instantiation \
         backtrace down to the failing point. It is always consumer-grade — it \
         names your declaration, never a comptime-internal symbol.";
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn registry_has_no_duplicate_numbers() {
        let mut seen = BTreeSet::new();
        for e in REGISTRY {
            assert!(
                seen.insert(e.code.number()),
                "duplicate error-code number {}",
                e.code
            );
        }
    }

    #[test]
    fn registry_is_non_empty_and_all_renders_are_well_formed() {
        assert!(!REGISTRY.is_empty());
        for e in REGISTRY {
            let s = e.code.to_string();
            assert!(s.starts_with("ZAP"));
            assert_eq!(s.len(), 7, "code {s} is not ZAP + 4 digits");
            assert!(!e.title.is_empty());
            assert!(!e.explanation.is_empty());
            // Round-trips through parse.
            assert_eq!(ErrorCode::parse(&s), Some(e.code));
        }
    }

    #[test]
    fn category_from_leading_digit() {
        assert_eq!(ErrorCode::ZAP0001.category(), Category::Meta);
        assert_eq!(ErrorCode::ZAP1001.category(), Category::Lexical);
        assert_eq!(ErrorCode::ZAP2001.category(), Category::Syntax);
        assert_eq!(ErrorCode::ZAP3001.category(), Category::Name);
        assert_eq!(ErrorCode::ZAP4001.category(), Category::Type);
        assert_eq!(ErrorCode::ZAP5001.category(), Category::Semantic);
        assert_eq!(ErrorCode::ZAP6001.category(), Category::Backend);
        assert_eq!(ErrorCode::ZAP7001.category(), Category::ConstEval);
    }

    #[test]
    fn parse_rejects_garbage_and_unregistered() {
        assert_eq!(ErrorCode::parse(""), None);
        assert_eq!(ErrorCode::parse("ZAP"), None);
        assert_eq!(ErrorCode::parse("ZAPxyz"), None);
        assert_eq!(ErrorCode::parse("4001"), None); // missing prefix
        assert_eq!(ErrorCode::parse("ZAP9999"), None); // not registered
        assert_eq!(ErrorCode::parse("zap4001"), Some(ErrorCode::ZAP4001));
        assert_eq!(ErrorCode::parse("  ZAP4001  "), Some(ErrorCode::ZAP4001));
    }
}
