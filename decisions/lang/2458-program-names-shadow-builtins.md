---
title: A program's own names shadow built-ins, runtime seams and prelude functions
status: Locked
issue: 2458
pr:
date: 2026-12-23
domain: lang
supersedes:
superseded-by:
---

# A program's own names shadow built-ins

**Status:** Locked. Closes #2458 and #2457. Amends the Consequences of
[2525-close-is-not-reserved](2525-close-is-not-reserved.md) and
[2525-range-is-not-reserved](2525-range-is-not-reserved.md).

## Context

A top-level `def len(...)`, `def open(...)`, `def close(...)`, `def range(...)`
or `struct range` was accepted and then ignored: every unqualified use still
reached the built-in. The checker and the lowerer special-case a built-in by
name in many places (the call dispatch, `for ... in range(...)`, `key=`,
`map(f, ...)`, f-string fields), and each of them was consulted before the
program's own definition. A function value `auto f = len` was the one place the
user definition won, so the same program called two different `len`s. A local
or parameter named like a built-in was ignored the same way: `auto len = k;
len(x)` and a parameter `fn(str) -> int64 len` both called the built-in, and
`int64 len = 3; len(x)` compiled.

Two neighbours share the cause. A user function named like a runtime seam
(`def zap_str_concat`, #2457) replaced the runtime function for every call the
compiler generates (`a + b`), because ZIR and codegen keep one flat function
namespace. A user function named like a prelude function (`def new_counter`)
captured the stdlib calls that the seam rewrite produces
(`collections.Counter[str]()`).

An imported module already behaved like Python: modlink mangles its top-level
names (`__zm1_mymod__len`), so its own `len(...)` calls reached its own `len`.

## Decision

Python's scoping rule applies: a name resolves to the enclosing callable's
local, then to the program's module-level definition, then to the built-in.

1. **Top-level definitions.** A program function, module-level variable,
   struct, enum, interface or type alias whose name is reserved shadows the
   reserved meaning for every reference in the program's own code: calls,
   function values, `key=` arguments, `for` headers, f-string fields,
   comprehensions, type annotations, constructor calls and match patterns.
   Reserved means:
   - a built-in callable (`len`, `open`, `close`, `range`, `print`, `abs`,
     `sorted`, `zip`, ..., listed in `zapc_syntax::shadow::BUILTIN_CALLABLES`);
   - for functions and variables, also a runtime seam name (`zap_*`) and a
     prelude function name (`new_counter`, `__zap_open`, ...).

   A user type named like a prelude TYPE keeps the #689 rule (the prelude type
   and everything built on it is dropped).
2. **Locals.** A parameter, local variable, loop target, `with`/`except`/
   pattern binding, lambda parameter or comprehension variable named like a
   built-in shadows it inside its scope. `len(x)` with a local `len` calls
   that value (a function value, a callable struct, a Python callable). A
   local whose type can never be called (a number, a string, a collection) is
   a located error, `ZAP4100: 'len' is a local of type int64, which is not
   callable`, where Python raises `TypeError` at run time.
3. **The prelude keeps the real built-ins.** The injected prelude is a
   separate namespace, like Python's `builtins` module: a user `len` never
   changes what the prelude's `len(...)` calls.
4. **Names as written.** Diagnostics, `repr`/`str`, `type(x)`, enum display,
   reflection (`reflect_sig("len")`) and run-time messages name the program's
   definition as the user wrote it.

### Mechanism

`zapc_syntax::shadow::rename_shadowing_items` runs inside
`parser::with_prelude`, the one helper sema, monomorphization and lowering all
call, over the program's items only. A reserved top-level definition is renamed
`__zr_<name>`, with every reference to it that is not shadowed by a local. Once
renamed, no built-in special case can match it, wherever that special case
sits, and the prelude (never rewritten) keeps the built-in. A program without
a reserved top-level name is left byte for byte unchanged.

- Local scoping follows modlink's rule for an imported module's own names
  (`crates/driver/src/modlink/rewrite.rs`): a name bound anywhere in a callable
  is a local throughout it. Lambda parameters and comprehension variables are
  scoped to their own expression.
- f-string fields are re-parsed from the literal text, so the renamed field
  expressions are recorded in `Expr::Str::fstring_fields`. Sema,
  monomorphization and lowering use recorded fields when present.
- Locals (decision 2) are resolved by the checker and the lowerer, which now
  look up an in-scope local before any built-in arm.
- `shadow::demangle_text` / `display_name` strip the prefix in sema
  diagnostics, compiler-generated string constants and type descriptor names.
  User string literals are never rewritten.
- The prefix uses identifier characters only and no `$`, which
  monomorphization uses to split instance names. A user name that already
  starts with `__zr_` is itself renamed, so the mapping stays one-to-one.

### libc interposition

A program function is internal linkage and `nobuiltin` since #2454, and a
shadowing definition is emitted under its renamed symbol (`__zr_open`), so no
program symbol is named `open`, `read`, `close`, ... at all.
`tests_codegen_ir.rs::shadowing_open_is_called_and_never_a_libc_symbol_2458`
pins it. The Linux symbolication alias and a backtrace show the internal
symbol (`zap.__zr_open`).

## Rationale

- **Python parity.** Shadowing is the Python behaviour, and the locked
  [`close`](2525-close-is-not-reserved.md) decision already promised it.
- **Rejected: a compile error on redefining a built-in name.** Cheaper, but
  un-Pythonic. It would break ported code that defines `open`, `range`,
  `filter`, ..., and it does not cover locals.
- **Rejected: guard each built-in special case.** Checking "is there a user
  definition" at every name-keyed special case in sema and lowering needs a
  per-function "is this prelude code" flag. It also fails silently for any
  site that is missed. The rename makes a miss impossible, isolates the
  prelude for free, and fixes #2457 with the same mechanism.
- **Rejected for #2457: a separate ZIR/codegen namespace for runtime
  functions.** The rename already gives the program's function a distinct
  symbol, so codegen's flat function table needs no change.
- **Types shadow too.** Python has one namespace, so `class range` hides
  `range()`. The maintainer chose shadowing over a declaration error.

## Consequences

- Programs that defined a reserved name and relied on the built-in still being
  called change behaviour. In-tree, only `tuple_multiret` (`divmod`, same
  result) and `aot_libc_symbol_names` (`open`, never called) define one.
- `__zap*` is not reserved as a prefix: the driver injects synthetic entry
  thunks (`__zap_build_entry`) into the program's items, and the prelude's own
  `__zap_*` helpers are covered as prelude function names.
- Scoping is flat per callable, as in modlink. A function that binds a local
  `len` in one block and calls the module-level `len` in another reads the
  call as the local. A `for` target is block-scoped in Zap, so after the loop
  the built-in is visible again. Python would leak the loop variable.
- A new built-in callable must be added to `BUILTIN_CALLABLES`.

## Amends

- [2525-close-is-not-reserved](2525-close-is-not-reserved.md), Consequences:
  "A user-defined free function named `close` shadows the built-in" was not
  true when written (the built-in call won). It is true from this decision on.
- [2525-range-is-not-reserved](2525-range-is-not-reserved.md), Consequences:
  "An unqualified call `range(...)` always reaches the built-in, also where a
  local or top-level function named `range` is in scope" no longer holds. A
  local or program-level `range` now shadows the built-in.
