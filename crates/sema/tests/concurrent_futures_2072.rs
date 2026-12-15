//! The `concurrent.futures` surface (#2072–#2076, epic #2068): type-checking of
//! `concurrent.ThreadPoolExecutor`, `submit`, `Future[T]`, `map`, `shutdown`,
//! `wait` / `as_completed` and the failure types. The Python spelling
//! `concurrent.futures.X` is canonicalized by the module linker (covered by the
//! driver tests); here the flat `concurrent.X` surface is checked. Host-only.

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

#[track_caller]
fn assert_rejected(src: &str) {
    assert!(!sema_errors(src).is_empty(), "expected a sema error");
}

const LIB: &str = "\
import concurrent

def square(int64 x) -> int64:
    return x * x

def side():
    print(\"side\")

";

fn prog(body: &str) -> String {
    format!("{LIB}def main():\n{body}")
}

// --- #2072: executor, submit, Future.result ----------------------------------

#[test]
fn executor_constructor_keywords_and_defaults() {
    assert_ok(&prog("    auto ex = concurrent.ThreadPoolExecutor()\n"));
    assert_ok(&prog("    auto ex = concurrent.ThreadPoolExecutor(4)\n"));
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor(max_workers=4)\n",
    ));
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor(max_workers=2, thread_name_prefix=\"w\", initializer=lambda: print(\"init\"))\n",
    ));
    assert_ok(&prog(
        "    concurrent.ThreadPoolExecutor ex = concurrent.ThreadPoolExecutor(max_workers=None)\n",
    ));
    assert_ok(&prog(
        "    concurrent.Executor ex = concurrent.ThreadPoolExecutor()\n",
    ));
}

#[test]
fn executor_constructor_rejects_bad_arguments() {
    assert_error(
        &prog("    auto ex = concurrent.ThreadPoolExecutor(workers=4)\n"),
        "ZAP4023",
        "workers",
    );
    // `max_workers` is `Optional[int64]`; a wrong payload type through the
    // Optional lift is a pre-existing gap (#2468), so only the non-Optional
    // parameter is asserted here.
    assert_rejected(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor(thread_name_prefix=3)\n",
    ));
}

#[test]
fn submit_returns_a_typed_future_from_a_lambda() {
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    concurrent.Future[int64] f = ex.submit(lambda: square(7))\n    int64 r = f.result()\n",
    ));
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    auto f = ex.submit(lambda: \"s\")\n    str r = f.result(timeout=1.5)\n",
    ));
    // Generic instance type arguments are not yet compared (#2467), so a
    // wrong `Future[..]` instance type is not asserted here.
}

#[test]
fn submit_of_a_function_without_a_result_is_a_future_of_none() {
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    concurrent.Future[None] f = ex.submit(side)\n    None r = f.result()\n",
    ));
    // Generic instance type arguments are not yet compared (#2467), so a
    // wrong `Future[..]` instance type is not asserted here.
}

#[test]
fn submit_takes_the_callable_positionally() {
    assert_rejected(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    auto f = ex.submit(fn_=side)\n",
    ));
}

#[test]
fn process_pool_is_a_located_diagnostic() {
    assert_error(
        &prog("    auto ex = concurrent.ProcessPoolExecutor()\n"),
        "ZAP3003",
        "concurrent.ThreadPoolExecutor",
    );
    assert_error(
        &prog("    auto ex = concurrent.ProcessPoolExecutor(max_workers=2)\n"),
        "ZAP3003",
        "ProcessPoolExecutor is not provided",
    );
}

// --- #2073: Future state, cancellation, callbacks, exception types -----------

#[test]
fn future_state_and_cancellation_methods() {
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    auto f = ex.submit(lambda: 1)\n\
         \x20   bool a = f.cancel()\n    bool b = f.cancelled()\n    bool c = f.running()\n    bool d = f.done()\n\
         \x20   Optional[Exception] e = f.exception()\n    Optional[Exception] e2 = f.exception(timeout=0.5)\n",
    ));
}

#[test]
fn done_callback_receives_the_future() {
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    auto f = ex.submit(lambda: 5)\n    f.add_done_callback(lambda fut: print(fut.result()))\n",
    ));
}

#[test]
fn a_future_can_be_constructed_and_completed_by_hand() {
    assert_ok(&prog(
        "    concurrent.Future[str] f = concurrent.Future[str]()\n    bool ok = f.set_running_or_notify_cancel()\n    f.set_result(\"x\")\n    str r = f.result()\n",
    ));
    assert_ok(&prog(
        "    concurrent.Future[int64] f = concurrent.Future()\n    f.set_exception(ValueError(\"bad\"))\n",
    ));
    // Argument checks on a generic struct's methods (`set_result(5)` on a
    // `Future[str]`) wait on #2467.
}

#[test]
fn failure_types_are_exception_classes() {
    for (name, base) in [
        ("concurrent.CancelledError", "Exception"),
        ("concurrent.InvalidStateError", "Exception"),
        ("concurrent.BrokenExecutor", "RuntimeError"),
        ("concurrent.BrokenThreadPool", "concurrent.BrokenExecutor"),
        ("concurrent.BrokenThreadPool", "RuntimeError"),
    ] {
        assert_ok(&prog(&format!(
            "    {base} e = {name}(\"m\")\n    print(e)\n"
        )));
    }
    assert_error(
        &prog("    concurrent.CancelledError e = Exception(\"m\")\n"),
        "ZAP4001",
        "Exception to concurrent.CancelledError",
    );
    // The coroutine-level `Cancelled` (BaseException) is a different class.
    assert_error(
        &prog("    Exception e = Cancelled(\"m\")\n"),
        "ZAP4001",
        "Cancelled to Exception",
    );
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    auto f = ex.submit(lambda: 1)\n    try:\n        f.result(timeout=0.1)\n    except concurrent.CancelledError as c:\n        print(c)\n    except TimeoutError as t:\n        print(t)\n",
    ));
}

// --- #2074: shutdown and with -------------------------------------------------

#[test]
fn shutdown_forms() {
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    ex.shutdown()\n    ex.shutdown(False)\n    ex.shutdown(wait=False, cancel_futures=True)\n",
    ));
    // `cancel_futures` is keyword-only (Python); methods do not enforce
    // keyword-only parameters yet (#2469).
}

#[test]
fn executor_is_a_context_manager() {
    assert_ok(&prog(
        "    with concurrent.ThreadPoolExecutor(max_workers=2) as ex:\n        int64 r = ex.submit(lambda: square(2)).result()\n",
    ));
}

// --- #2075: Executor.map -----------------------------------------------------

#[test]
fn map_infers_the_result_type_and_iterates() {
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    for s in ex.map(lambda x: str(x), [1, 2]):\n        str t = s\n",
    ));
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    list[int64] r = list(ex.map(square, [1, 2, 3], timeout=5.0, chunksize=2))\n",
    ));
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    auto it = ex.map(lambda x: x * 2, [1])\n    int64 first = next(it)\n",
    ));
    // timeout / chunksize are keyword-only after the iterable (enforcement on
    // methods waits on #2469).
}

// --- #2076: wait and as_completed --------------------------------------------

#[test]
fn wait_returns_done_and_not_done() {
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    list[concurrent.Future[int64]] fs = [ex.submit(lambda: 1), ex.submit(lambda: 2)]\n\
         \x20   auto r = concurrent.wait(fs)\n    list[concurrent.Future[int64]] done = r[0]\n    list[concurrent.Future[int64]] pending = r[1]\n\
         \x20   auto r2 = concurrent.wait(fs, timeout=1.0, return_when=concurrent.FIRST_COMPLETED)\n\
         \x20   auto r3 = concurrent.wait(fs, return_when=concurrent.FIRST_EXCEPTION)\n\
         \x20   auto r4 = concurrent.wait(fs, return_when=concurrent.ALL_COMPLETED)\n",
    ));
}

#[test]
fn wait_return_when_is_checked_at_compile_time() {
    assert_rejected(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    list[concurrent.Future[int64]] fs = [ex.submit(lambda: 1)]\n    auto r = concurrent.wait(fs, return_when=\"FIRST_COMPLETED\")\n",
    ));
    assert_rejected(&prog("    auto x = concurrent.NOT_A_CONSTANT\n"));
}

#[test]
fn as_completed_yields_futures() {
    assert_ok(&prog(
        "    auto ex = concurrent.ThreadPoolExecutor()\n    list[concurrent.Future[str]] fs = [ex.submit(lambda: \"a\")]\n\
         \x20   for f in concurrent.as_completed(fs):\n        str s = f.result()\n\
         \x20   for f in concurrent.as_completed(fs, timeout=2.0):\n        print(f.done())\n",
    ));
    // Generic instance type arguments are not yet compared (#2467), so a
    // wrong `Future[..]` instance type is not asserted here.
}

#[test]
fn user_type_named_future_does_not_break_the_surface() {
    // The backing prelude types are `Futures*`, so a user `Future` / `Executor`
    // type coexists with `concurrent.Future`.
    assert_ok(&format!(
        "{LIB}struct Future:\n    int64 n\n\nstruct Executor:\n    int64 m\n\n\
         def main():\n    Future mine = Future(1)\n    auto ex = concurrent.ThreadPoolExecutor()\n    concurrent.Future[int64] f = ex.submit(lambda: mine.n)\n    print(f.result())\n"
    ));
}

#[test]
fn user_types_named_like_sync_wrappers_do_not_drop_the_futures_prelude() {
    for name in ["Condition", "Lock", "Event", "Semaphore", "Thread"] {
        assert_ok(&format!(
            "{LIB}struct {name}:\n    int64 n\n\n\
             def main():\n    {name} mine = {name}(1)\n    auto ex = concurrent.ThreadPoolExecutor()\n    concurrent.Future[int64] f = ex.submit(lambda: mine.n)\n    print(f.result())\n    ex.shutdown()\n"
        ));
    }
}
