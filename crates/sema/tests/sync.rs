use zapc_sema::check_str;

#[test]
fn flat_operations_require_the_matching_sync_type_and_valid_arguments() {
    for expr in [
        "sync.lock(sync.waitgroup())",
        "sync.wait(sync.mutex())",
        "sync.lock(b\"abc\")",
        "sync.unlock(42)",
        "sync.add(sync.waitgroup(), \"one\")",
        "sync.semaphore(True)",
        "sync.semaphore(\"three\")",
        "sync.add(n=1, wg=sync.waitgroup())",
        "sync.semaphore(bogus=3)",
        "sync.event_wait_timeout(sync.event(), \"soon\")",
        "sync.cond_notify(sync.condition(), 0.5)",
        "len(sync.mutex())",
        "sync.mutex()[0]",
        "sync.mutex()[0:4]",
        "sync.mutex() + b\"x\"",
        "sync.mutex() == sync.waitgroup()",
    ] {
        let source = format!("import sync\ndef main():\n    {expr}\n");
        let (errors, parse, lex) = check_str(&source);
        assert!(
            parse.is_empty() && lex.is_empty(),
            "{expr}: {parse:?} {lex:?}"
        );
        assert!(!errors.is_empty(), "accepted invalid expression {expr}");
    }
}

#[test]
fn flat_operations_accept_typed_parameters_integer_counts_and_real_timeouts() {
    let (errors, parse, lex) = check_str(
        "import sync\n\
         def run(sync.Mutex m, sync.WaitGroup w, int32 n):\n    \
         sync.add(w, n)\n    \
         sync.lock_timeout(m, 1)\n    \
         sync.event_wait_timeout(sync.event(), 0.25)\n    \
         sync.sem_acquire_timeout(sync.semaphore(n), n)\n\
         def main():\n    \
         run(sync.mutex(), sync.waitgroup(), 2)\n",
    );
    assert!(parse.is_empty() && lex.is_empty(), "{parse:?} {lex:?}");
    assert!(errors.is_empty(), "{errors:?}");
}
