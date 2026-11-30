# Merged golden fixtures (zaplang-io/zap#2206 Tier 3): 3 cases,
# one compile+link+run cycle. Banner `== case: <stem> ==` localizes a diff.
# Strategy: bin-packed (no symbol rename).

# === case: fn_decorator_bind_object ===
# Golden fixture: an object-binding (replacing) function decorator (#1509).
#
# A *dotted* decorator whose receiver method RETURNS a value binds the decorated
# name to that returned object, Click-style, instead of registering-and-
# discarding (the void case, see fn_decorator_register). The decision is
# return-type-driven (mechanism A, decisions/lang/1509-decorator-binds-object.md):
# `Cli.command(...) -> Command` returns a value, so `greet` becomes the Command.
#
#     @cli.command                       auto cli = Cli()
#     @cli.option("--count")             auto greet = cli.command(          # the
#     @cli.argument("greet")        ==>      cli.option("--count",          # name
#     def greet(str name) -> str:            cli.argument("greet",          # binds
#         ...                                    greet$impl)))               # to the
#     def main():                        greet.run()                       # object
#         greet.run()
#
# Stacked decorators compose bottom-up into one nested call: the decorator
# closest to `def` is innermost, and the `@option`/`@argument` arguments ride
# along as the library methods' arguments, so their metadata ("--count",
# "greet") survives for the command object to use. The original function is kept,
# renamed `greet$impl`, and handed to the chain as a typed `fn(str) -> str`
# callable (D-0067) — the command stores it and invokes it from `run()`.

struct Command:
    str label
    str opt
    fn(str) -> str handler

    def run(self):
        fn(str) -> str h = self.handler
        print("run " + self.label)
        print("opt " + self.opt)
        print(h("World"))

struct Cli:
    def argument(self, str label, fn(str) -> str handler) -> Command:
        return Command(label, "", handler)

    def option(self, str flag, Command c) -> Command:
        return Command(c.label, flag, c.handler)

    def command(self, Command c) -> Command:
        return Command("cmd:" + c.label, c.opt, c.handler)

@cli.command
@cli.option("--count")
@cli.argument("greet")
def greet(str name) -> str:
    return "Hello " + name

def c0_main():
    auto cli = Cli()
    # The replacing decorators run here, after `cli` is bound: `greet` is now the
    # Command object, so `greet.run()` dispatches to Command.run.
    greet.run()

# === case: fn_decorator_reflect ===
# Golden fixture: declared decorators/annotations on a FUNCTION (I#457, D-0087).
#
# #26/D-0036 shipped struct/field/enum reflection but left function decorators
# erroring ZAP6001 ("not implemented yet"). A bare, declared `annotation` or
# `decorator` on a `def` now attaches reflection metadata keyed by the function
# name — the same model as struct-level reflection — queryable with `reflect_has`
# / `reflect_names`. The function body lowers unchanged; the decorator is the
# metadata (behavioral wrap/before/after codegen stays the deferred user-macro
# piece). Decorators stack, recorded in source order.

annotation Route:
    str path = ""

decorator audited:
    pass

@Route(path="/users")
@audited
def list_users() -> int64:
    return 0

def c1_main():
    if reflect_has("list_users", "Route"):
        print("list_users @Route")
    if reflect_has("list_users", "audited"):
        print("list_users @audited")
    if not reflect_has("list_users", "Nope"):
        print("no @Nope")
    print(reflect_names("list_users"))

# === case: fn_decorator_register ===
# Golden fixture: a registering function decorator (I#457, D-0087).
#
# `@app.get("/path")` is a *dotted* decorator name — a registering callable
# target. Instead of erroring ZAP5032 ("unknown decorator"), it desugars (before
# sema, so the result is fully type-checked) into the method-call registration
# the receiver already accepts:
#
#     @app.get("/hello")                 auto app = App()
#     def hello(str body) -> str:   ==>  app.get("/hello", hello)   # inserted
#         ...                            def hello(str body) -> str: ...
#
# which is exactly the surface fastzap v1 uses (`app.get(path, handler)`,
# zap#312). The registration is spliced in right after the receiver's binding,
# in route-declaration order, so `@app.get` is pure sugar over the existing
# engine. The handler is a top-level `def` passed as a first-class fn value
# (D-0067); the method invokes it to prove it received a live callable. Per-
# parameter typed injection is a separate capability (zap#458).

struct App:
    def get(self, str path, fn(str) -> str handler):
        fn(str) -> str h = handler
        print("registered " + path + " -> " + h("world"))

@app.get("/hello")
def hello(str body) -> str:
    return "hello " + body

@app.get("/bye")
def bye(str body) -> str:
    return "bye " + body

def c2_main():
    auto app = App()
    # The two `@app.get` registrations run here, right after `app` is bound.
    print("ready")

def main():
    print("== case: fn_decorator_bind_object ==")
    c0_main()
    print("== case: fn_decorator_reflect ==")
    c1_main()
    print("== case: fn_decorator_register ==")
    c2_main()
