---
title: ArgumentParser Python parity
status: Proposed
issue: 1907
date: 2026-12-16
domain: stdlib
---

# ArgumentParser Python parity

## Defaults and repeated options (#1912)

For a shared destination, the first declaration supplies the default. A
parser-level `set_default(name, value)` overrides the declaration. The
namespace tracks whether a value came from argv independently of its default.
A string default for a list destination is a single list element, and
`get_list` returns an empty list when the destination has no default. Repeated
`store` options replace the entire previous value. `append`, `append_const`
and `extend` accumulate. Zap exposes these results through a flat
`list[str]`, including when `append` consumes more than one value per
occurrence. Python retains the individual occurrences as nested lists.

## Static types (#1916)

`type="bool"` accepts case-insensitive `true` and `false`. Use
`get_bool(name)` or `get_bool_list(name)` to read the result. Other strings
raise a parse error. Python's `type=bool` tests string truthiness, so even
`"false"` is true there. A string default used during parsing is checked
against its declared type. Defaults for positional `?` and `*` also
undergo choice validation. Zap normalizes its string-form typed defaults and
choices before checking membership. Option defaults can be outside the
option's choices.

Numeric arities and declaration defaults keep the string spelling
(`nargs="2"`, `default="3"`), and list defaults use the scalar seed
described above. Use `has(name)` before calling a numeric getter on an
optional argument with no default. Typed scalar getters retain their return
types. For list payloads outside the boolean, integer, and float getters,
read the raw strings with `get_list` and apply the desired conversion.

## Mutually exclusive groups (#1913)

Arguments in a group conflict when two distinct members consume input.
Repeated occurrences and aliases of the same member are allowed. An optional
positional can participate. Required group members are rejected at declaration.
An argument group can contain a mutually exclusive group while retaining its
members in the same help section.

## Declarations (#1915)

Invalid names, aliases, action and type tags, arities, missing version text
and option spelling conflicts raise `ValueError` at registration. Zap
supports one optional alias as the second argument or as `alias=`. A third
positional string binds to `action` and must name a supported action. An
omitted `const_value` uses the empty string, including for constant actions.
Unsupported keywords on an action raise `TypeError`. A value-taking action
accepts `const_value` with `nargs="?"`.

## Option tokens (#1910)

The parser and completion resolve full option spellings before short option
clusters, including single-prefix long names and custom prefixes. A short
cluster preserves the unrecognized suffix in a known parse. An attached
value is one token and cannot satisfy a larger fixed arity. Numeric literals
beginning with a minus sign are values unless a negative-number option is
declared. An otherwise unrecognized token containing a space can be used as
a positional value.

## Help and version actions (#1911)

Automatic help and explicit `action="help"` use normal option matching,
including abbreviations and short clusters. Help and version end parsing as
soon as the action fires, including inside a subcommand. The result exposes
`help_requested()` or `version_requested()`. The version value supports
`%(prog)s` interpolation. The application decides what to print and when
to exit.

## Positional allocation (#1908)

Each contiguous run of positional words matches the largest possible prefix
of remaining declarations. Variable arities leave room for the minimum
arity of later declarations in that run. A subparser occupies the position
where it was declared. Its child receives the longest argv segment that
leaves room for later parent positionals. The parent resumes with those
positionals and any remaining options. Completion uses the same boundary
and positional widths. The `--` separator lets option-shaped words
participate in a positional run.

## Remainder and intermixed parses (#1909)

Once a positional `nargs="..."` starts, it captures the rest of argv,
including option-shaped tokens. An option with that arity collects values
through the last token before `--`. `parse_intermixed_args` and
`parse_known_intermixed_args` collect positional words across option tokens
before allocating their arities. The known form returns unknown tokens in
their input order. Both intermixed forms reject subparsers and positional
remainders.

## Subparser configuration (#1917)

The selector displays its metavar or the ordered command names and aliases.
The help body includes the selector's help and individual commands' help.
An unselected command has an empty destination string with `has(dest)` false.
Child program names include the parent's program and the command name by
default. `add_subparsers(prog=)` changes the common prefix, and
`add_parser(prog=)` supplies a full override. Child configuration accepts
`description`, `epilog`, `usage`, `add_help`, and `parents`.

## Usage synopsis (#1918)

An unspecified program name is the basename of `sys.argv[0]` (or `zap`
when the process supplied no arguments). Option metavars default to uppercase
destinations. Explicit metavars and choice sets keep their spelling.
Mutually exclusive groups appear as `[a | b]` when optional and `(a | b)`
when required. Zap groups visible members together even when they mix
options and positionals. CPython can render a non-contiguous group as
separate arguments. Suppressed members are omitted.

## Help body (#1919)

Help retains option spellings in declaration order, renders value arities,
and places grouped options and positionals in their named sections. Empty
sections disappear. Help fields include `%(prog)s`, `%(default)s`,
`%(dest)s`, `%(type)s`, `%(metavar)s`, and `%(choices)s`. Use `%%`
for a literal percent. Default formatting collapses whitespace. Raw
formatting preserves it. Rows retain the fixed two-space layout.

## Parse errors (#1920)

`argparse.ArgumentError` derives from `ValueError` and covers parse failures.
Messages identify the argument, invalid value, choices, ambiguity candidates,
missing required declarations, or conflicting group member as applicable.
Applications can call `parser.error(message)` to raise the same type.
The parser has no process-exiting `exit` method. Applications own exit status.
The compiler and native runtime reserve built-in exception ID 57 for
`argparse.ArgumentError`.

## Default argv and remaining declaration options (#1921)

`parse_args()` and `parse_known_args()` use `sys.argv()[1:]`. An explicit
list, including `[]`, takes precedence. The intermixed forms use the same
default. `action=argparse.BooleanOptionalAction` selects Zap's string-tagged
action, which creates a `--no-` counterpart for each long option spelling.
`argparse.SUPPRESS` hides an argument when used as `help`, and leaves an
absent destination unset when used as `default`.
`ArgumentParser(usage=)` and `set_usage(text)` override the synopsis and
support `%(prog)s`. `print_help(file=)` and `print_usage(file=)` accept the
existing `sys` writer streams and default to stdout. An open `File` can
write the result of `format_help()` or `format_usage()`. An argument
declared with `deprecated=True` warns on stderr when supplied.

## Parser configuration and inheritance (#1914)

`inherit(parent)` copies declarations, remaps exclusive-group indices, and
inherits defaults, help sections, and subparser configuration. The child
shares the subparser registry, including commands registered on the parent
after inheritance. Each parser owns its automatic help and formatter
settings. CPython can report a help spelling conflict when both parsers
enable automatic help.
Conflict handler `"resolve"` removes only the conflicting option spelling,
leaving any other alias active. With `"error"`, a conflict raises at
registration. Argument-file expansion reads one argument per line,
supports nested files, and raises on unreadable files or recursion. Formatter
`"default"` collapses whitespace and `"raw"` preserves it.
