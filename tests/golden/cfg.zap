# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 4 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: cfg_arch_select ===
# Compile-time architecture selection (`when target.*`, I#139 / D-0079).
# Each arm defines `kind` for its target; cfg resolution keeps exactly one, so
# there is never a duplicate definition. All arms print the same text, so the
# program's output is target-independent (x86_64 and aarch64 both print "ok").
when target.arch == .x86_64:
    def kind() -> str:
        return "ok"
elif target.arch == .aarch64:
    def kind() -> str:
        return "ok"
else:
    def kind() -> str:
        return "ok"

def c0_main():
    print(kind())

# === case: cfg_has_feature ===
# Compile-time feature probe (I#139 / D-0079). `target.has(.f)` is true only
# when `f` was baked into the build via `--target-feature`. The golden harness
# passes no feature flag, so the `else` arm is selected and the feature arm
# (which names an undefined intrinsic) is skipped as a dead arm.
when target.has(.sse4_2):
    def checksum() -> int64:
        return hardware_crc32c()
else:
    def checksum() -> int64:
        return 0

def c1_main():
    print(checksum())

# === case: cfg_os_deadarm ===
# Dead-arm skip (I#139 / D-0079): the Windows arm calls a function that does
# not exist. On every host that runs the golden suite (Linux x86_64/aarch64)
# that arm is dead and is skipped — parsed, but never name-resolved or
# type-checked — so the program still compiles and the `else` arm runs.
when target.os == .windows:
    def sep() -> str:
        return windows_only_path_separator()
else:
    def sep() -> str:
        return "/"

def c2_main():
    print(sep())

# === case: cfg_stmt_level ===
# Statement-position `when target.*` (I#139 / D-0079): the Windows arm is a
# dead arm on the Linux golden hosts and is skipped, so the `else` branch's
# binding is the one that survives.
def label() -> str:
    when target.os == .windows:
        auto s = windows_label()
    else:
        auto s = "posix"
    return s

def c3_main():
    print(label())

def main():
    print("== case: cfg_arch_select ==")
    c0_main()
    print("== case: cfg_has_feature ==")
    c1_main()
    print("== case: cfg_os_deadarm ==")
    c2_main()
    print("== case: cfg_stmt_level ==")
    c3_main()
