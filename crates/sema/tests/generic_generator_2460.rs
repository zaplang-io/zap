//! #2460: a generic generator function (or generic generator method) is typed
//! as its generator iterator, exactly like a non-generic one, so its result can
//! be iterated, passed to `next()`, `list()`, `sum()` and comprehensions.
//!
//! Before #2460 the generic call surface substituted the bound type parameters
//! into the *declared* return of the generator — which, for a generator, is the
//! unit type — so `for v in results([1, 2])` was `ZAP4070: type 'None' is not
//! iterable` and `next(results(...))` was ZAP4024. Host-only sema checks.

use zapc_sema::check_str;

#[track_caller]
fn sema_errors(src: &str) -> Vec<(String, String)> {
    let (terrs, perrs, lerrs) = check_str(src);
    assert!(lerrs.is_empty(), "unexpected lex errors: {lerrs:?}");
    assert!(perrs.is_empty(), "unexpected parse errors: {perrs:?}");
    terrs
        .into_iter()
        .map(|e| (e.code.to_string(), e.message))
        .collect()
}

#[track_caller]
fn assert_ok(src: &str) {
    let errs = sema_errors(src);
    assert!(errs.is_empty(), "expected no sema errors, got: {errs:?}");
}

#[track_caller]
fn assert_error(src: &str, code: &str, needle: &str) {
    let errs = sema_errors(src);
    assert!(
        errs.iter().any(|(c, m)| c == code && m.contains(needle)),
        "expected {code} containing {needle:?}, got: {errs:?}"
    );
}

const LIB: &str = "\
def results[T](list[T] xs):
    for x in xs:
        yield x

def pairs[K, V](dict[K, V] d):
    for k in d:
        yield (k, d[k])

def plain(list[int64] xs):
    for x in xs:
        yield x

struct Walker:
    int64 n

    def each[T](self, list[T] xs):
        for x in xs:
            yield x

enum Shape:
    Circle(float64 r)
    Square(float64 side)

    def repeat[T](self, T x, int64 n):
        for i in range(n):
            yield x

";

#[test]
fn generic_generator_is_iterable_in_for() {
    assert_ok(&format!(
        "{LIB}def main():\n    for v in results([1, 2]):\n        print(v)\n"
    ));
}

#[test]
fn generic_generator_result_feeds_next() {
    assert_ok(&format!(
        "{LIB}def main():\n    auto it = results([\"a\", \"b\"])\n    print(next(it))\n"
    ));
}

#[test]
fn generic_generator_result_feeds_list_sum_and_comprehension() {
    assert_ok(&format!(
        "{LIB}def main():\n    print(list(results([1.5])))\n    print(sum(results([1, 2, 3])))\n    print([x * 2 for x in results([3, 4])])\n"
    ));
}

#[test]
fn generic_generator_with_two_type_parameters() {
    assert_ok(&format!(
        "{LIB}def main():\n    for kv in pairs({{\"a\": 1}}):\n        print(kv)\n"
    ));
}

#[test]
fn generic_generator_method_on_struct_is_iterable() {
    assert_ok(&format!(
        "{LIB}def main():\n    for s in Walker(1).each([\"p\", \"q\"]):\n        print(s)\n    auto it = Walker(2).each([1])\n    print(next(it))\n"
    ));
}

#[test]
fn generic_generator_method_on_enum_is_iterable() {
    assert_ok(&format!(
        "{LIB}def main():\n    Shape s = Shape.Circle(1.0)\n    for v in s.repeat(\"x\", 2):\n        print(v)\n"
    ));
}

#[test]
fn non_generic_generator_is_unchanged() {
    assert_ok(&format!(
        "{LIB}def main():\n    for v in plain([1]):\n        print(v)\n    print(next(plain([2])))\n"
    ));
}

#[test]
fn generic_generator_still_checks_its_arguments() {
    // The generic surface still binds `T` from the arguments: two arguments
    // that disagree on `T` are still a located ZAP4021.
    assert_error(
        "def both[T](T a, T b):\n    yield a\n    yield b\n\ndef main():\n    for v in both(1, \"x\"):\n        print(v)\n",
        "ZAP4021",
        "type parameter 'T'",
    );
}

#[test]
fn generic_generator_with_declared_return_is_still_rejected() {
    // A generator must not declare a return type, generic or not.
    let errs = sema_errors("def bad[T](T x) -> T:\n    yield x\n\ndef main():\n    print(1)\n");
    assert!(!errs.is_empty(), "expected a declared-return rejection");
}
