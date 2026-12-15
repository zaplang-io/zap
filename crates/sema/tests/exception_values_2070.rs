//! #2070: exceptions are first-class values — `Exception` and its subclasses
//! (built-in and `@exception` structs) are usable as variable, field,
//! parameter, element and return types; a subclass value is usable where its
//! base class is expected; and, for compatibility with message-only handlers,
//! an exception value is usable where a `str` is expected. Host-only sema.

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

const DECLS: &str = "\
@exception
struct AppError:
    str message
    int64 code

@exception(AppError)
struct DbError:
    str message
    int64 code

";

fn prog(body: &str) -> String {
    format!("{DECLS}def main():\n{body}")
}

#[test]
fn builtin_exception_types_hold_exception_values() {
    for (decl, ctor) in [
        ("Exception", "ValueError(\"x\")"),
        ("ValueError", "ValueError(\"x\")"),
        ("LookupError", "KeyError(\"k\")"),
        ("LookupError", "IndexError(\"i\")"),
        ("ArithmeticError", "ZeroDivisionError(\"z\")"),
        ("OSError", "FileNotFoundError(\"f\")"),
        ("OSError", "ConnectionResetError(\"c\")"),
        ("BaseException", "Exception(\"e\")"),
        ("ValueError", "statistics.StatisticsError(\"s\")"),
    ] {
        assert_ok(&prog(&format!("    {decl} e = {ctor}\n    print(e)\n")));
    }
}

#[test]
fn builtin_constructor_still_takes_one_message() {
    assert_error(
        &prog("    Exception e = ValueError()\n"),
        "ZAP4025",
        "one positional message",
    );
    assert_error(
        &prog("    Exception e = ValueError(3)\n"),
        "ZAP4024",
        "message must be str",
    );
}

#[test]
fn user_exception_family_subtyping() {
    assert_ok(&prog("    AppError a = DbError(\"d\", 1)\n"));
    assert_ok(&prog("    Exception a = DbError(\"d\", 1)\n"));
    assert_ok(&prog("    BaseException a = AppError(\"a\", 1)\n"));
    assert_error(
        &prog("    DbError d = AppError(\"a\", 1)\n"),
        "ZAP4001",
        "AppError to DbError",
    );
    assert_error(
        &prog("    ValueError v = AppError(\"a\", 1)\n"),
        "ZAP4001",
        "to ValueError",
    );
}

#[test]
fn a_base_class_value_is_not_a_subclass_value() {
    assert_error(
        &prog("    ValueError v = Exception(\"x\")\n"),
        "ZAP4001",
        "Exception to ValueError",
    );
    assert_error(
        &prog("    KeyError k = LookupError(\"l\")\n"),
        "ZAP4001",
        "LookupError to KeyError",
    );
    assert_error(
        &prog("    ValueError v = KeyError(\"k\")\n"),
        "ZAP4001",
        "KeyError to ValueError",
    );
    assert_error(
        &prog("    Exception e = Cancelled(\"c\")\n"),
        "ZAP4001",
        "Cancelled to Exception",
    );
}

#[test]
fn exception_and_non_exception_values_do_not_mix() {
    assert_error(
        &prog("    int64 n = ValueError(\"x\")\n"),
        "ZAP4001",
        "ValueError to int64",
    );
    assert_error(&prog("    Exception e = 5\n"), "ZAP4001", "to Exception");
    assert_error(
        &prog("    Exception e = \"msg\"\n"),
        "ZAP4001",
        "str to Exception",
    );
}

#[test]
fn exception_value_is_usable_as_its_message() {
    assert_ok(&prog(
        "    Exception e = ValueError(\"x\")\n    str s = e\n",
    ));
    assert_ok(&prog(
        "    AppError a = AppError(\"a\", 1)\n    str s = a\n    print(s.upper())\n",
    ));
}

#[test]
fn exception_types_in_every_position() {
    assert_ok(&format!(
        "{DECLS}struct Holder:\n    Exception err\n    Optional[ValueError] maybe\n\n\
         def make(int64 n) -> Exception:\n    return ValueError(\"z\")\n\n\
         def take(Exception e) -> str:\n    return str(e)\n\n\
         def main():\n    Holder h = Holder(err=make(0), maybe=None)\n    print(take(h.err))\n\
         \x20   list[Exception] xs = [ValueError(\"a\"), KeyError(\"b\"), AppError(\"c\", 1)]\n\
         \x20   dict[str, Exception] d = {{\"a\": xs[0]}}\n\
         \x20   channel[Exception] ch = channel[Exception](1)\n\
         \x20   Optional[Exception] o = None\n    print(d, o.is_none())\n"
    ));
}

#[test]
fn caught_exception_can_be_stored_and_reraised() {
    assert_ok(&prog(
        "    Optional[Exception] saved = None\n    try:\n        raise ValueError(\"bad\")\n\
         \x20   except Exception as e:\n        saved = Optional.Some(e)\n\
         \x20   raise saved.unwrap()\n",
    ));
    assert_ok(&prog(
        "    Exception saved = Exception(\"none\")\n    try:\n        raise KeyError(\"k\")\n\
         \x20   except LookupError as e:\n        saved = e\n    raise saved\n",
    ));
    assert_ok(&prog(
        "    try:\n        raise ValueError(\"x\")\n    except Exception as e:\n        raise e\n",
    ));
}

#[test]
fn identity_and_runtime_isinstance() {
    assert_ok(&prog(
        "    Exception e = ValueError(\"x\")\n    Exception f = e\n    print(e is f)\n",
    ));
    // `isinstance` on an exception value is a runtime test of its dynamic class,
    // not a compile-time fold (a value held as `Exception` may be a ValueError).
    let errs = sema_errors(&prog(
        "    Exception e = ValueError(\"x\")\n    print(isinstance(e, ValueError))\n    print(isinstance(e, DbError))\n",
    ));
    assert!(
        !errs.iter().any(|(c, _)| c == "ZAP5142"),
        "isinstance on an exception was folded: {errs:?}"
    );
}

#[test]
fn user_type_shadowing_a_builtin_exception_name_is_a_plain_type() {
    // A user (non-`@exception`) struct named like a built-in exception is an
    // ordinary struct, not an exception value.
    assert_error(
        "struct TimeoutError:\n    int64 n\n\ndef main():\n    TimeoutError t = TimeoutError(1)\n    Exception e = t\n",
        "ZAP4001",
        "to Exception",
    );
}
