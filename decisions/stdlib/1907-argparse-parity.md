# #1907 — ArgumentParser Python parity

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
