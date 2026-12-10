//! `logging` module — runtime-symbol declarations (ticket #101, D-0056).
//!
//! Leveled logging over a raw fd (default stderr). `str` flows as `ptr` (a
//! `ZapStr*`); the level is an `int64`. The level thresholds (`logging.DEBUG`,
//! …) are constants emitted inline by the lowerer, so they declare no runtime
//! symbol. See the "logging / argparse" section of `zaprt.c`.

use inkwell::AddressSpace;

use super::Cg;

pub(crate) fn declare_rt(cg: &mut Cg) {
    let i = cg.ctx.i64_type();
    let p = cg.ctx.ptr_type(AddressSpace::default());
    cg.declare_rt("zap_logging_log", &[i.into(), p.into()], None);
    cg.declare_rt("zap_logging_set_level", &[i.into()], None);
    cg.declare_rt("zap_logging_set_level_name", &[p.into()], None);
    cg.declare_rt("zap_logging_get_level_name", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_logging_add_level_name", &[i.into(), p.into()], None);
    cg.declare_rt("zap_logging_disable", &[i.into()], None);
    cg.declare_rt("zap_logging_enabled", &[i.into()], Some(i.into()));
    cg.declare_rt("zap_logging_level_names", &[], Some(p.into()));
    cg.declare_rt("zap_logging_get_logger", &[p.into()], Some(p.into()));
    for name in ["name", "parent", "children"] {
        cg.declare_rt(
            &format!("zap_logging_logger_{name}"),
            &[p.into()],
            Some(p.into()),
        );
    }
    cg.declare_rt(
        "zap_logging_logger_child",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    for name in ["set_level", "set_propagate", "set_disabled"] {
        cg.declare_rt(
            &format!("zap_logging_logger_{name}"),
            &[p.into(), i.into()],
            None,
        );
    }
    for name in ["effective_level", "propagate", "disabled"] {
        cg.declare_rt(
            &format!("zap_logging_logger_{name}"),
            &[p.into()],
            Some(i.into()),
        );
    }
    cg.declare_rt(
        "zap_logging_logger_set_level_name",
        &[p.into(), p.into()],
        None,
    );
    cg.declare_rt(
        "zap_logging_logger_enabled",
        &[p.into(), i.into()],
        Some(i.into()),
    );
    cg.declare_rt("zap_logging_prepare", &[p.into(), i.into()], Some(i.into()));
    cg.declare_rt("zap_logging_stream_handler", &[i.into()], Some(p.into()));
    cg.declare_rt("zap_logging_null_handler", &[], Some(p.into()));
    cg.declare_rt(
        "zap_logging_file_handler",
        &[p.into(), p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_logging_handler_by_name", &[p.into()], Some(p.into()));
    cg.declare_rt("zap_logging_handler_names", &[], Some(p.into()));
    cg.declare_rt(
        "zap_logging_logger_has_handlers",
        &[p.into()],
        Some(i.into()),
    );
    for name in ["add_handler", "remove_handler"] {
        cg.declare_rt(
            &format!("zap_logging_logger_{name}"),
            &[p.into(), p.into()],
            None,
        );
    }
    cg.declare_rt("zap_logging_handler_set_level", &[p.into(), i.into()], None);
    for name in ["set_format", "set_level_name", "set_name", "set_terminator"] {
        cg.declare_rt(
            &format!("zap_logging_handler_{name}"),
            &[p.into(), p.into()],
            None,
        );
    }
    for name in ["name", "terminator"] {
        cg.declare_rt(
            &format!("zap_logging_handler_{name}"),
            &[p.into()],
            Some(p.into()),
        );
    }
    for name in ["flush", "close"] {
        cg.declare_rt(&format!("zap_logging_handler_{name}"), &[p.into()], None);
    }
    cg.declare_rt("zap_logging_handler_closed", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_logging_get_level", &[], Some(i.into()));
    cg.declare_rt("zap_logging_set_stream", &[i.into()], None);
    cg.declare_rt("zap_logging_set_format_fields", &[p.into(), p.into()], None);
    cg.declare_rt("zap_logging_shutdown", &[], None);
    cg.declare_rt(
        "zap_logging_basic_config",
        &[
            i.into(),
            i.into(),
            p.into(),
            p.into(),
            p.into(),
            p.into(),
            p.into(),
            i.into(),
            i.into(),
            p.into(),
            i.into(),
            p.into(),
        ],
        None,
    );
    cg.declare_rt("zap_logging_set_utc", &[i.into()], None);
    cg.declare_rt(
        "zap_logging_formatter",
        &[p.into(), p.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_logging_formatter_render",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    cg.declare_rt("zap_logging_formatter_set_utc", &[p.into(), i.into()], None);
    cg.declare_rt(
        "zap_logging_handler_set_formatter",
        &[p.into(), p.into()],
        None,
    );
    cg.declare_rt(
        "zap_logging_saved_record",
        &[p.into(), i.into(), p.into(), p.into(), i.into(), p.into()],
        Some(p.into()),
    );
    for name in ["message", "name"] {
        cg.declare_rt(
            &format!("zap_logging_record_{name}"),
            &[p.into()],
            Some(p.into()),
        );
    }
    cg.declare_rt("zap_logging_record_level", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_logging_filter", &[p.into(), p.into()], Some(p.into()));
    cg.declare_rt(
        "zap_logging_filter_accept",
        &[p.into(), p.into()],
        Some(i.into()),
    );
    for name in [
        "logger_add_filter",
        "logger_remove_filter",
        "handler_add_filter",
        "handler_remove_filter",
    ] {
        cg.declare_rt(&format!("zap_logging_{name}"), &[p.into(), p.into()], None);
    }
    cg.declare_rt("zap_logging_store_callback", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_logging_callback_handler", &[i.into()], Some(p.into()));
    cg.declare_rt(
        "zap_logging_formatter_with_render",
        &[p.into(), p.into(), p.into(), i.into(), p.into(), i.into()],
        Some(p.into()),
    );
    cg.declare_rt(
        "zap_logging_filter_with_callbacks",
        &[p.into(), p.into(), i.into(), i.into()],
        Some(p.into()),
    );
    for name in [
        "formatter_callback",
        "filter_callback",
        "dispatch_callback",
        "dispatch_record",
    ] {
        cg.declare_rt(&format!("zap_logging_{name}"), &[p.into()], Some(p.into()));
    }
    for name in ["dispatch_prefix", "record_field", "record_with_message"] {
        cg.declare_rt(
            &format!("zap_logging_{name}"),
            &[p.into(), p.into()],
            Some(p.into()),
        );
    }
    cg.declare_rt("zap_logging_dispatch_step", &[p.into()], Some(i.into()));
    cg.declare_rt("zap_logging_dispatch_reject", &[p.into()], None);
    cg.declare_rt("zap_logging_dispatch_write", &[p.into(), p.into()], None);
    cg.declare_rt(
        "zap_logging_dispatch_format",
        &[p.into(), p.into()],
        Some(p.into()),
    );
    for name in ["formatter_time", "formatter_exception"] {
        cg.declare_rt(
            &format!("zap_logging_{name}"),
            &[p.into(), p.into()],
            Some(p.into()),
        );
    }
    cg.declare_rt(
        "zap_logging_formatter_uses_time",
        &[p.into()],
        Some(i.into()),
    );
    cg.declare_rt(
        "zap_logging_dispatch",
        &[
            p.into(),
            i.into(),
            p.into(),
            p.into(),
            p.into(),
            i.into(),
            p.into(),
            i.into(),
            i.into(),
            p.into(),
            p.into(),
            i.into(),
            p.into(),
        ],
        Some(p.into()),
    );
}
