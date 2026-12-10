/* Typed Zap callbacks are invoked by generated Zap code. Native logging
 * snapshots the route under its mutex and returns a GC-owned plan containing
 * no GC references. No native logging lock or scratch allocation survives
 * into a callback, even when the callback raises, yields, or reenters logging. */

typedef struct ZapLogCallback {
    struct ZapLogCallback *next;
    void *closure;
    int64_t id;
} ZapLogCallback;

static const int32_t zap_log_callback_offsets[] = {
    offsetof(ZapLogCallback, next), offsetof(ZapLogCallback, closure),
};
static const ZapTypeDesc zap_log_callback_desc = {
    sizeof(ZapLogCallback), ZAP_TD_PRECISE, 2, zap_log_callback_offsets, 0, NULL,
};
/* Registered callbacks are retained for the life of the process and never
 * pruned: a handler/formatter/filter and its closure stay reachable the way a
 * Python handler does, and ids must stay stable for the plans that reference
 * them. Building throwaway callback objects therefore accumulates entries and
 * lengthens the `zap_log_callback` id scan; callers reuse them like Python. */
static ZapLogCallback *g_log_callbacks;

int64_t zap_logging_store_callback(void *closure) {
    if (!closure) return 0;
    ZapLogCallback *node = zap_obj(&zap_log_callback_desc);
    node->closure = closure;
    zap_np_lock(&g_log_mu);
    if (!g_log_callbacks) zap_gc_add_root((void **)&g_log_callbacks);
    node->next = g_log_callbacks;
    node->id = 1 + (node->next ? node->next->id : 0);
    int64_t id = node->id;
    g_log_callbacks = node;
    zap_gc_write_barrier((void **)&g_log_callbacks);
    zap_np_unlock(&g_log_mu);
    return id;
}

static void *zap_log_callback(int64_t id) {
    if (!id) return NULL;
    zap_np_lock(&g_log_mu);
    ZapLogCallback *node = g_log_callbacks;
    while (node && node->id != id) node = node->next;
    void *closure = node ? node->closure : NULL;
    zap_np_unlock(&g_log_mu);
    return closure;
}

void *zap_logging_callback_handler(int64_t emit) {
    if (!emit) zap_sys_fail_typed(ZAP_EXC_VALUE_ERROR, "logging.Handler", "missing emit callback");
    ZapLogHandler *handler = zap_log_new_handler(ZAP_LOG_CALLBACK);
    handler->emit = emit;
    zap_np_lock(&g_log_mu);
    zap_log_register_handler(handler);
    zap_np_unlock(&g_log_mu);
    return handler;
}

void *zap_logging_formatter_with_render(void *format, void *datefmt, void *style,
                                        int64_t utc, void *fields, int64_t render) {
    ZapLogFormatter *formatter = zap_log_new_formatter(zap_log_text(format), zap_log_text(datefmt),
                                                       zap_log_text(style), utc, fields);
    formatter->render = render;
    return formatter;
}

void *zap_logging_formatter_callback(void *formatter_) {
    const ZapLogFormatter *formatter = formatter_;
    return zap_log_callback(formatter->render);
}

void *zap_logging_filter_with_callbacks(void *name, void *replacement,
                                         int64_t predicate, int64_t transform) {
    ZapLogFilter *filter = zap_logging_filter(name, replacement);
    filter->predicate = predicate;
    filter->transform = transform;
    return filter;
}

void *zap_logging_filter_callback(void *filter_) {
    const ZapLogFilter *filter = filter_;
    return zap_log_callback(filter->predicate);
}

/* This enum is mirrored by the Zap IR dispatch worker. */
enum {
    ZAP_LOG_FINISH = 0,
    ZAP_LOG_PREFIX = 1,
    ZAP_LOG_PREDICATE = 2,
    ZAP_LOG_TRANSFORM = 3,
    ZAP_LOG_LOGGER_END = 4,
    ZAP_LOG_BEGIN_HANDLER = 5,
    ZAP_LOG_RENDER = 6,
    ZAP_LOG_NATIVE_FORMAT = 7,
    ZAP_LOG_WRITE = 8,
    ZAP_LOG_EMIT = 9,
};

typedef struct {
    int kind;
    int64_t callback;
    void *target; /* Only process-lifetime native Handler/Filter objects. */
} ZapLogStep;

typedef struct {
    size_t count, cursor;
    int in_handler;
    /* The packed atomic LogRecord immediately follows the step array. */
    ZapLogStep steps[];
} ZapLogDispatch;

static void zap_log_step_add(ZapSB *steps, int kind, int64_t callback, void *target) {
    ZapLogStep step = {kind, callback, target};
    zap_sb_add(steps, (const char *)&step, sizeof step);
}

static int zap_log_plan_filters(ZapSB *steps, const ZapLogFilterLink *filters) {
    int has_callback = 0;
    for (; filters; filters = filters->next) {
        ZapLogFilter *filter = filters->filter;
        zap_log_step_add(steps, ZAP_LOG_PREFIX, 0, filter);
        if (filter->predicate) {
            zap_log_step_add(steps, ZAP_LOG_PREDICATE, filter->predicate, NULL);
            has_callback = 1;
        }
        if (filter->transform) {
            zap_log_step_add(steps, ZAP_LOG_TRANSFORM, filter->transform, NULL);
            has_callback = 1;
        }
    }
    return has_callback;
}

static int zap_log_plan_handler(ZapSB *steps, ZapLogHandler *handler, int64_t level) {
    if (handler->closed || handler->kind == ZAP_LOG_NULL || level < handler->level) return 0;
    zap_log_step_add(steps, ZAP_LOG_BEGIN_HANDLER, 0, handler);
    int has_callback = zap_log_plan_filters(steps, handler->filters);
    int64_t render = handler->formatter ? handler->formatter->render : 0;
    zap_log_step_add(steps, render ? ZAP_LOG_RENDER : ZAP_LOG_NATIVE_FORMAT, render, handler);
    zap_log_step_add(steps, handler->emit ? ZAP_LOG_EMIT : ZAP_LOG_WRITE, handler->emit, handler);
    return has_callback || render || handler->emit;
}

void *zap_logging_dispatch(void *logger_, int64_t level, void *msg, void *args, void *mapping,
                           int64_t mapping_kind, void *extra, int64_t extra_kind,
                           int64_t exc_info, void *exc, void *pathname, int64_t lineno, void *function) {
    ZapSB steps = {0}, packed = {0};
    ZapLogRecordScratch scratch = {0};
    ZapLogMapping fields = {extra, (int)extra_kind};
    zap_np_lock(&g_log_mu);
    ZapLogger *logger = zap_log_logger(logger_);
    if (!logger_) zap_log_enable_default();
    if (zap_log_enabled(logger, level) &&
        zap_log_prepare_record(&scratch, logger, level, msg, args,
            (ZapLogMapping){mapping, (int)mapping_kind}, pathname, lineno,
            function, exc_info ? exc : NULL)) {
        int has_callback = 0;
        if (g_log_callbacks) {
            has_callback = zap_log_plan_filters(&steps, logger->filters);
            zap_log_step_add(&steps, ZAP_LOG_LOGGER_END, 0, NULL);
            int found = 0;
            for (ZapLogger *cursor = logger; cursor; cursor = cursor->parent) {
                for (ZapLogHandlerLink *link = cursor->handlers; link; link = link->next) {
                    found = 1;
                    has_callback |= zap_log_plan_handler(&steps, link->handler, level);
                }
                if (!cursor->propagate) break;
            }
            if (!found) has_callback |= zap_log_plan_handler(&steps, &g_log_last_resort, level);
        }
        if (has_callback) {
            ZapSB extras = {0};
            zap_log_pack_extras(&extras, fields);
            scratch.view.extras = (ZapLogText){extras.p, extras.len};
            zap_log_pack_record(&packed, &scratch.view);
            free(extras.p);
        } else {
            zap_log_deliver_native(logger, scratch.view, fields);
        }
    }
    zap_np_unlock(&g_log_mu);
    zap_log_free_record_scratch(&scratch);
    ZapLogDispatch *plan = NULL;
    if (packed.len) {
        plan = zap_buf((int64_t)(sizeof *plan + steps.len + packed.len));
        *plan = (ZapLogDispatch){.count = steps.len / sizeof(ZapLogStep)};
        memcpy(plan->steps, steps.p, steps.len);
        memcpy(plan->steps + plan->count, packed.p, packed.len);
    }
    free(steps.p);
    free(packed.p);
    return plan;
}

void *zap_logging_dispatch_record(void *plan_) {
    ZapLogDispatch *plan = plan_;
    const ZapLogSavedRecord *record = (void *)(plan->steps + plan->count);
    ZapLogRecordView view = zap_log_record_view(record);
    return zap_log_save_record(&view);
}

int64_t zap_logging_dispatch_step(void *plan_) {
    ZapLogDispatch *plan = plan_;
    if (plan->cursor >= plan->count) return ZAP_LOG_FINISH;
    int kind = plan->steps[plan->cursor++].kind;
    if (kind == ZAP_LOG_BEGIN_HANDLER) plan->in_handler = 1;
    return kind;
}

void zap_logging_dispatch_reject(void *plan_) {
    ZapLogDispatch *plan = plan_;
    if (!plan->in_handler) {
        plan->cursor = plan->count;
        return;
    }
    while (plan->cursor < plan->count &&
           plan->steps[plan->cursor].kind != ZAP_LOG_BEGIN_HANDLER)
        ++plan->cursor;
}

void *zap_logging_dispatch_callback(void *plan_) {
    ZapLogDispatch *plan = plan_;
    return zap_log_callback(plan->steps[plan->cursor - 1].callback);
}

void *zap_logging_dispatch_prefix(void *plan_, void *record_) {
    ZapLogDispatch *plan = plan_;
    const ZapLogFilter *filter = plan->steps[plan->cursor - 1].target;
    ZapLogRecordView record = zap_log_record_view(record_);
    if (!zap_log_filter_accept(filter, record.name)) return NULL;
    if (!filter->replacement.data) return record_;
    record.message = filter->replacement;
    return zap_log_save_record(&record);
}

void *zap_logging_dispatch_format(void *plan_, void *record_) {
    ZapLogDispatch *plan = plan_;
    ZapLogHandler *handler = plan->steps[plan->cursor - 1].target;
    ZapLogRecordView record = zap_log_record_view(record_);
    ZapSB line = {0};
    zap_np_lock(&g_log_mu);
    int ok = !handler->closed && zap_log_render_line(handler, &record,
        (ZapLogMapping){0}, &line);
    zap_np_unlock(&g_log_mu);
    void *text = ok ? zap_str_new(line.p ? line.p : "", (int64_t)line.len) : NULL;
    free(line.p);
    return text;
}

void zap_logging_dispatch_write(void *plan_, void *text_) {
    ZapLogDispatch *plan = plan_;
    ZapLogHandler *handler = plan->steps[plan->cursor - 1].target;
    ZapLogText text = zap_log_text(text_);
    ZapSB line = {0};
    zap_sb_add(&line, text.data, text.len);
    zap_np_lock(&g_log_mu);
    if (!handler->closed) zap_log_write_line(handler, &line);
    zap_np_unlock(&g_log_mu);
    free(line.p);
}
