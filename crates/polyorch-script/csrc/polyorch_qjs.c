/* C shim over the vendored QuickJS engine.
 * No bytecode reader/writer is exposed or called anywhere in this shim.
 * The default entry points (po_qjs_new/eval/eval_bridge) stay usable without
 * Rust callbacks so the security/fuzz target links only this file. */
#include "quickjs.h"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define PO_STOP_NONE 0
#define PO_STOP_TIME 1
#define PO_STOP_TICKS 2
#define PO_STOP_CANCEL 3

typedef struct PoHost {
    void *opaque;
    int (*log)(void *opaque, const char *msg, size_t len);
    int (*fs_op)(void *opaque, const char *op, size_t op_len,
                 const char *p1, size_t p1_len, const char *p2, size_t p2_len,
                 const char *data, size_t data_len, int data_is_bytes, int flags,
                 char **out_data, size_t *out_len, int *out_kind,
                 char **err_code, char **err_msg);
    int (*module_check)(void *opaque, const char *base, size_t base_len,
                        const char *name, size_t name_len,
                        char **out_canonical, char **err_code, char **err_msg);
    int (*module_load)(void *opaque, const char *path, size_t path_len,
                       char **out_source, size_t *out_len,
                       char **err_code, char **err_msg);
    int (*process_run)(void *opaque, const char *request, size_t request_len,
                       char **out_json, size_t *out_len,
                       char **err_code, char **err_msg);
} PoHost;

typedef struct PoQjs {
    JSRuntime *rt;
    JSContext *ctx;
    PoHost host;
    int has_host;
    int running;
    uint64_t time_ms;
    uint64_t interrupt_ticks;
    uint64_t ticks;
    int64_t start_ms;
    uint64_t seed;
    uint64_t rng_state;
    uint64_t fixed_clock;
    int stop_reason;
    int in_job;
    int (*is_cancelled)(void *);
    void *cancel_opaque;
    int unhandled_pending;
    char *unhandled_code;
    char *unhandled_msg;
    char *unhandled_stack;
} PoQjs;

static char *po_strdup(const char *s) {
    size_t n;
    char *p;
    if (!s)
        return NULL;
    n = strlen(s);
    p = (char *)malloc(n + 1);
    if (!p)
        return NULL;
    memcpy(p, s, n + 1);
    return p;
}

static int64_t po_now_ms(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0)
        return 0;
    return (int64_t)ts.tv_sec * 1000 + (int64_t)(ts.tv_nsec / 1000000);
}

const char *po_qjs_version(void) {
    return CONFIG_VERSION;
}

PoQjs *po_qjs_new(size_t memory_limit, size_t stack_limit) {
    PoQjs *q = (PoQjs *)calloc(1, sizeof(PoQjs));
    if (!q)
        return NULL;
    q->rt = JS_NewRuntime();
    if (!q->rt) {
        free(q);
        return NULL;
    }
    if (memory_limit)
        JS_SetMemoryLimit(q->rt, (size_t)memory_limit);
    if (stack_limit)
        JS_SetMaxStackSize(q->rt, (size_t)stack_limit);
    q->ctx = JS_NewContext(q->rt);
    if (!q->ctx) {
        JS_FreeRuntime(q->rt);
        free(q);
        return NULL;
    }
    JS_SetContextOpaque(q->ctx, q);
    return q;
}

void po_qjs_free(PoQjs *q) {
    if (!q)
        return;
    if (q->ctx)
        JS_FreeContext(q->ctx);
    if (q->rt)
        JS_FreeRuntime(q->rt);
    free(q->unhandled_code);
    free(q->unhandled_msg);
    free(q->unhandled_stack);
    free(q);
}

static char *po_take_exception(JSContext *ctx) {
    JSValue ex = JS_GetException(ctx);
    const char *s = JS_ToCString(ctx, ex);
    char *out = po_strdup(s ? s : "JS exception");
    if (s)
        JS_FreeCString(ctx, s);
    JS_FreeValue(ctx, ex);
    return out;
}

static JSValue po_throw_code(JSContext *ctx, const char *code, const char *msg) {
    JSValue err = JS_NewError(ctx);
    if (JS_IsException(err))
        return JS_EXCEPTION;
    JS_SetPropertyStr(ctx, err, "message", JS_NewString(ctx, msg ? msg : ""));
    JS_SetPropertyStr(ctx, err, "code", JS_NewString(ctx, code ? code : ""));
    return JS_Throw(ctx, err);
}

static JSValue po_throw_code_uncatchable(JSContext *ctx, const char *code,
                                         const char *msg) {
    JSValue r = po_throw_code(ctx, code, msg);
    JS_SetUncatchableException(ctx, 1);
    return r;
}

static char *po_value_to_cstring(JSContext *ctx, JSValueConst val) {
    const char *s = JS_ToCString(ctx, val);
    char *out;
    if (!s)
        return po_strdup("");
    out = po_strdup(s);
    JS_FreeCString(ctx, s);
    return out;
}

static void po_capture_value(JSContext *ctx, JSValueConst ex, char **code,
                             char **msg, char **stack) {
    char *c = NULL, *m = NULL, *s = NULL;
    if (JS_IsObject(ex)) {
        JSValue cval = JS_GetPropertyStr(ctx, ex, "code");
        if (!JS_IsException(cval)) {
            if (JS_IsString(cval))
                c = po_value_to_cstring(ctx, cval);
            JS_FreeValue(ctx, cval);
        }
        JSValue mval = JS_GetPropertyStr(ctx, ex, "message");
        if (!JS_IsException(mval)) {
            if (JS_IsString(mval))
                m = po_value_to_cstring(ctx, mval);
            JS_FreeValue(ctx, mval);
        }
        if (!m)
            m = po_value_to_cstring(ctx, ex);
        JSValue sval = JS_GetPropertyStr(ctx, ex, "stack");
        if (!JS_IsException(sval)) {
            if (JS_IsString(sval))
                s = po_value_to_cstring(ctx, sval);
            JS_FreeValue(ctx, sval);
        }
    } else {
        m = po_value_to_cstring(ctx, ex);
    }
    if (!m)
        m = po_strdup("JavaScript task failed");
    if (!s)
        s = po_strdup(m);
    if (code)
        *code = c;
    else
        free(c);
    if (msg)
        *msg = m;
    else
        free(m);
    if (stack)
        *stack = s;
    else
        free(s);
}

static void po_capture_exception(JSContext *ctx, char **code, char **msg,
                                 char **stack) {
    JSValue ex = JS_GetException(ctx);
    po_capture_value(ctx, ex, code, msg, stack);
    JS_FreeValue(ctx, ex);
}

static void po_override_error(PoQjs *q, char **code, char **msg, char **stack) {
    const char *c = NULL;
    const char *m = NULL;
    if (q->stop_reason == PO_STOP_CANCEL) {
        c = "POLYORCH_TASK_CANCELLED";
        m = "script cancelled";
    } else if (q->stop_reason == PO_STOP_TIME) {
        c = "POLYORCH_TASK_SCRIPT_LIMIT_EXCEEDED";
        m = "script time limit exceeded";
    } else if (q->stop_reason == PO_STOP_TICKS) {
        c = "POLYORCH_TASK_SCRIPT_LIMIT_EXCEEDED";
        m = "script interrupt tick limit exceeded";
    }
    if (c) {
        free(*code);
        *code = po_strdup(c);
        free(*msg);
        *msg = po_strdup(m);
    } else if (*msg && (strstr(*msg, "out of memory") ||
                        strstr(*msg, "stack overflow") ||
                        strstr(*msg, "stack size"))) {
        free(*code);
        *code = po_strdup("POLYORCH_TASK_SCRIPT_LIMIT_EXCEEDED");
    }
    if (!*msg)
        *msg = po_strdup("JavaScript task failed");
    if (!*stack)
        *stack = po_strdup(*msg);
    if (!*code)
        *code = po_strdup("");
}

static int po_interrupt_handler(JSRuntime *rt, void *opaque) {
    PoQjs *q = (PoQjs *)opaque;
    (void)rt;
    if (!q || !q->running)
        return 0;
    q->ticks++;
    if (q->interrupt_ticks > 0 && q->ticks >= q->interrupt_ticks) {
        if (q->stop_reason == PO_STOP_NONE)
            q->stop_reason = PO_STOP_TICKS;
        return 1;
    }
    if (q->is_cancelled && q->is_cancelled(q->cancel_opaque)) {
        if (q->stop_reason == PO_STOP_NONE)
            q->stop_reason = PO_STOP_CANCEL;
        return 1;
    }
    if (q->time_ms > 0 && po_now_ms() - q->start_ms >= (int64_t)q->time_ms) {
        if (q->stop_reason == PO_STOP_NONE)
            q->stop_reason = PO_STOP_TIME;
        return 1;
    }
    return 0;
}

static void po_clear_unhandled(PoQjs *q) {
    free(q->unhandled_code);
    free(q->unhandled_msg);
    free(q->unhandled_stack);
    q->unhandled_code = NULL;
    q->unhandled_msg = NULL;
    q->unhandled_stack = NULL;
    q->unhandled_pending = 0;
}

static void po_rejection_tracker(JSContext *ctx, JSValueConst promise,
                                 JSValueConst reason, JS_BOOL is_handled,
                                 void *opaque) {
    PoQjs *q = (PoQjs *)opaque;
    (void)promise;
    if (is_handled) {
        if (q->unhandled_pending)
            po_clear_unhandled(q);
        return;
    }
    if (q->unhandled_pending)
        return;
    po_capture_value(ctx, reason, &q->unhandled_code, &q->unhandled_msg,
                     &q->unhandled_stack);
    q->unhandled_pending = 1;
}

void po_qjs_set_host(PoQjs *q, const PoHost *host) {
    if (!q)
        return;
    if (host) {
        q->host = *host;
        q->has_host = 1;
    } else {
        memset(&q->host, 0, sizeof(q->host));
        q->has_host = 0;
    }
}

void po_qjs_set_module_loader(PoQjs *q, JSModuleNormalizeFunc *norm,
                              JSModuleLoaderFunc *load, void *opaque) {
    if (!q)
        return;
    JS_SetModuleLoaderFunc(q->rt, norm, load, opaque);
}

void po_qjs_configure(PoQjs *q, uint64_t time_ms, uint64_t interrupt_ticks,
                      uint64_t seed, uint64_t fixed_clock,
                      int (*is_cancelled)(void *), void *cancel_opaque) {
    if (!q)
        return;
    q->time_ms = time_ms;
    q->interrupt_ticks = interrupt_ticks;
    q->seed = seed;
    q->rng_state = seed;
    q->fixed_clock = fixed_clock;
    q->is_cancelled = is_cancelled;
    q->cancel_opaque = cancel_opaque;
    q->ticks = 0;
    q->stop_reason = PO_STOP_NONE;
    q->running = 0;
    JS_SetInterruptHandler(q->rt, po_interrupt_handler, q);
    JS_SetHostPromiseRejectionTracker(q->rt, po_rejection_tracker, q);
}

static uint64_t po_rng_next(PoQjs *q) {
    uint64_t z = (q->rng_state += 0x9e3779b97f4a7c15ULL);
    z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ULL;
    z = (z ^ (z >> 27)) * 0x94d049bb133111ebULL;
    return z ^ (z >> 31);
}

static JSValue js_host_log(JSContext *ctx, JSValueConst this_val, int argc,
                           JSValueConst *argv) {
    PoQjs *q = (PoQjs *)JS_GetContextOpaque(ctx);
    const char *s;
    size_t len = 0;
    int rc;
    (void)this_val;
    if (!q || !q->has_host || !q->host.log || argc < 1)
        return JS_UNDEFINED;
    s = JS_ToCStringLen(ctx, &len, argv[0]);
    if (!s)
        return JS_EXCEPTION;
    rc = q->host.log(q->host.opaque, s, len);
    JS_FreeCString(ctx, s);
    if (rc != 0)
        return po_throw_code_uncatchable(ctx,
                                         "POLYORCH_TASK_LOG_LIMIT_EXCEEDED",
                                         "task log buffer limit exceeded");
    return JS_UNDEFINED;
}

static JSValue js_host_fail(JSContext *ctx, JSValueConst this_val, int argc,
                            JSValueConst *argv) {
    const char *s = "script failed";
    const char *owned = NULL;
    JSValue ret;
    (void)this_val;
    if (argc >= 1) {
        owned = JS_ToCString(ctx, argv[0]);
        if (!owned)
            return JS_EXCEPTION;
        s = owned;
    }
    ret = po_throw_code_uncatchable(ctx, "POLYORCH_TASK_SCRIPT_FAILED", s);
    if (owned)
        JS_FreeCString(ctx, owned);
    return ret;
}

static JSValue js_host_clock(JSContext *ctx, JSValueConst this_val, int argc,
                             JSValueConst *argv) {
    PoQjs *q = (PoQjs *)JS_GetContextOpaque(ctx);
    (void)this_val;
    (void)argc;
    (void)argv;
    if (!q)
        return JS_NewInt64(ctx, 0);
    return JS_NewInt64(ctx, (int64_t)q->fixed_clock);
}

static JSValue js_host_random(JSContext *ctx, JSValueConst this_val, int argc,
                              JSValueConst *argv) {
    PoQjs *q = (PoQjs *)JS_GetContextOpaque(ctx);
    uint64_t r;
    (void)this_val;
    (void)argc;
    (void)argv;
    if (!q)
        return JS_NewFloat64(ctx, 0.0);
    r = po_rng_next(q);
    return JS_NewFloat64(ctx, (double)(r >> 11) * (1.0 / 9007199254740992.0));
}

static JSValue js_host_fs(JSContext *ctx, JSValueConst this_val, int argc,
                          JSValueConst *argv) {
    PoQjs *q = (PoQjs *)JS_GetContextOpaque(ctx);
    const char *op = NULL, *p1 = NULL, *p2 = "";
    size_t op_len = 0, p1_len = 0, p2_len = 0;
    const char *data = NULL;
    size_t data_len = 0;
    int data_is_bytes = 0;
    int32_t flags = 0;
    char *out = NULL, *ec = NULL, *em = NULL;
    size_t out_len = 0;
    int out_kind = 0;
    int rc;
    JSValue result;
    JSValue ab = JS_UNDEFINED;
    const char *dstr = NULL;
    (void)this_val;
    if (!q || !q->has_host || !q->host.fs_op)
        return JS_ThrowInternalError(ctx, "host filesystem unavailable");
    if (argc < 2)
        return JS_ThrowTypeError(ctx, "fs call requires operation and path");
    op = JS_ToCStringLen(ctx, &op_len, argv[0]);
    if (!op)
        return JS_EXCEPTION;
    p1 = JS_ToCStringLen(ctx, &p1_len, argv[1]);
    if (!p1) {
        JS_FreeCString(ctx, op);
        return JS_EXCEPTION;
    }
    if (argc >= 3 && JS_IsString(argv[2])) {
        p2 = JS_ToCStringLen(ctx, &p2_len, argv[2]);
        if (!p2) {
            JS_FreeCString(ctx, op);
            JS_FreeCString(ctx, p1);
            return JS_EXCEPTION;
        }
    }
    if (argc >= 5) {
        if (JS_ToInt32(ctx, &flags, argv[4])) {
            if (JS_IsString(argv[2]) && p2)
                JS_FreeCString(ctx, p2);
            JS_FreeCString(ctx, op);
            JS_FreeCString(ctx, p1);
            return JS_EXCEPTION;
        }
    }
    if (argc >= 4 && !JS_IsUndefined(argv[3]) && !JS_IsNull(argv[3])) {
        if (JS_IsString(argv[3])) {
            dstr = JS_ToCStringLen(ctx, &data_len, argv[3]);
            if (!dstr) {
                if (argc >= 3 && JS_IsString(argv[2]) && p2)
                    JS_FreeCString(ctx, p2);
                JS_FreeCString(ctx, op);
                JS_FreeCString(ctx, p1);
                return JS_EXCEPTION;
            }
            data = dstr;
            data_is_bytes = 0;
        } else if (JS_IsObject(argv[3])) {
            size_t offset = 0, tlen = 0, bpe = 1, absize = 0;
            uint8_t *raw;
            ab = JS_GetTypedArrayBuffer(ctx, argv[3], &offset, &tlen, &bpe);
            if (JS_IsException(ab)) {
                if (argc >= 3 && JS_IsString(argv[2]) && p2)
                    JS_FreeCString(ctx, p2);
                JS_FreeCString(ctx, op);
                JS_FreeCString(ctx, p1);
                return JS_EXCEPTION;
            }
            raw = JS_GetArrayBuffer(ctx, &absize, ab);
            if (!raw) {
                JS_FreeValue(ctx, ab);
                if (argc >= 3 && JS_IsString(argv[2]) && p2)
                    JS_FreeCString(ctx, p2);
                JS_FreeCString(ctx, op);
                JS_FreeCString(ctx, p1);
                return JS_EXCEPTION;
            }
            (void)bpe;
            if (offset + tlen > absize) {
                JS_FreeValue(ctx, ab);
                if (argc >= 3 && JS_IsString(argv[2]) && p2)
                    JS_FreeCString(ctx, p2);
                JS_FreeCString(ctx, op);
                JS_FreeCString(ctx, p1);
                return JS_ThrowRangeError(ctx, "data view out of range");
            }
            data = (const char *)(raw + offset);
            data_len = tlen;
            data_is_bytes = 1;
        } else {
            if (argc >= 3 && JS_IsString(argv[2]) && p2)
                JS_FreeCString(ctx, p2);
            JS_FreeCString(ctx, op);
            JS_FreeCString(ctx, p1);
            return JS_ThrowTypeError(ctx, "data must be a string or Uint8Array");
        }
    }
    rc = q->host.fs_op(q->host.opaque, op, op_len, p1, p1_len, p2, p2_len,
                       data, data_len, data_is_bytes, (int)flags, &out,
                       &out_len, &out_kind, &ec, &em);
    if (dstr)
        JS_FreeCString(ctx, dstr);
    if (argc >= 3 && JS_IsString(argv[2]) && p2)
        JS_FreeCString(ctx, p2);
    JS_FreeCString(ctx, op);
    JS_FreeCString(ctx, p1);
    if (!JS_IsUndefined(ab))
        JS_FreeValue(ctx, ab);
    if (rc != 0) {
        result = po_throw_code(ctx,
                               ec ? ec : "POLYORCH_TASK_SCRIPT_FAILED",
                               em ? em : "host filesystem operation failed");
        free(out);
        free(ec);
        free(em);
        return result;
    }
    if (out_kind == 1) {
        JSValue nbuf;
        JSValue args[3];
        nbuf = JS_NewArrayBufferCopy(ctx, (const uint8_t *)out, out_len);
        if (JS_IsException(nbuf)) {
            free(out);
            free(ec);
            free(em);
            return JS_EXCEPTION;
        }
        args[0] = nbuf;
        args[1] = JS_NewInt32(ctx, 0);
        args[2] = JS_UNDEFINED;
        result = JS_NewTypedArray(ctx, 3, args, JS_TYPED_ARRAY_UINT8);
        JS_FreeValue(ctx, args[1]);
        JS_FreeValue(ctx, nbuf);
    } else if (out_kind == 2) {
        result = JS_ParseJSON(ctx, out ? out : "null", out_len,
                              "<polyorch-host>");
    } else if (out_kind == 3) {
        result = JS_UNDEFINED;
    } else {
        result = JS_NewStringLen(ctx, out ? out : "", out_len);
    }
    free(out);
    free(ec);
    free(em);
    return result;
}

static JSValue js_host_process(JSContext *ctx, JSValueConst this_val, int argc,
                               JSValueConst *argv) {
    PoQjs *q = (PoQjs *)JS_GetContextOpaque(ctx);
    const char *req = NULL;
    size_t req_len = 0;
    char *out = NULL, *ec = NULL, *em = NULL;
    size_t out_len = 0;
    int rc;
    JSValue result;
    (void)this_val;
    if (!q || !q->has_host || !q->host.process_run)
        return po_throw_code(ctx, "POLYORCH_TASK_PROCESS_FORBIDDEN",
                             "host process capability unavailable");
    if (argc < 1)
        return JS_ThrowTypeError(ctx, "polyorch.process.run requires a request object");
    req = JS_ToCStringLen(ctx, &req_len, argv[0]);
    if (!req)
        return JS_EXCEPTION;
    rc = q->host.process_run(q->host.opaque, req, req_len, &out, &out_len,
                             &ec, &em);
    JS_FreeCString(ctx, req);
    if (rc != 0) {
        result = po_throw_code(ctx,
                               ec ? ec : "POLYORCH_TASK_PROCESS_FAILED",
                               em ? em : "host process execution failed");
        free(out);
        free(ec);
        free(em);
        return result;
    }
    result = JS_ParseJSON(ctx, out ? out : "null", out_len,
                          "<polyorch-process>");
    free(out);
    free(ec);
    free(em);
    return result;
}

/* Module normalization/loading callbacks call back into Rust through PoHost
 * when configured. Dynamic import is rejected by refusing module resolution
 * while pending jobs run. */
static char *po_module_normalize_impl(JSContext *ctx, const char *base,
                                      const char *name, void *opaque);

static char *po_module_normalize(JSContext *ctx, const char *base,
                                 const char *name, void *opaque) {
    return po_module_normalize_impl(ctx, base, name, opaque);
}

static JSModuleDef *po_module_load(JSContext *ctx, const char *module_name,
                                   void *opaque);

static char *po_module_normalize_impl(JSContext *ctx, const char *base,
                                      const char *name, void *opaque) {
    PoQjs *q = (PoQjs *)opaque;
    char *canon = NULL, *ec = NULL, *em = NULL;
    char *out;
    size_t n;
    int rc;
    if (!q) {
        po_throw_code(ctx, "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN",
                      "module loader unavailable");
        return NULL;
    }
    if (q->in_job) {
        po_throw_code(ctx, "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN",
                      "dynamic import is not allowed");
        return NULL;
    }
    if (!q->has_host || !q->host.module_check) {
        po_throw_code(ctx, "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN",
                      "module loader unavailable");
        return NULL;
    }
    rc = q->host.module_check(q->host.opaque, base ? base : 0,
                              base ? strlen(base) : 0, name ? name : 0,
                              name ? strlen(name) : 0, &canon, &ec, &em);
    if (rc != 0 || !canon) {
        po_throw_code(ctx, ec ? ec : "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN",
                      em ? em : "module specifier is not allowed");
        free(canon);
        free(ec);
        free(em);
        return NULL;
    }
    n = strlen(canon);
    out = (char *)js_malloc(ctx, n + 1);
    if (!out) {
        free(canon);
        po_throw_code(ctx, "POLYORCH_TASK_SCRIPT_LIMIT_EXCEEDED",
                      "out of memory");
        return NULL;
    }
    memcpy(out, canon, n + 1);
    free(canon);
    free(ec);
    free(em);
    return out;
}

static JSModuleDef *po_module_load(JSContext *ctx, const char *module_name,
                                   void *opaque) {
    PoQjs *q = (PoQjs *)opaque;
    char *src = NULL, *ec = NULL, *em = NULL;
    char *buf;
    size_t len = 0;
    int rc;
    JSValue v;
    JSModuleDef *m = NULL;
    if (!q) {
        po_throw_code(ctx, "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN",
                      "module loader unavailable");
        return NULL;
    }
    if (q->in_job) {
        po_throw_code(ctx, "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN",
                      "dynamic import is not allowed");
        return NULL;
    }
    if (!q->has_host || !q->host.module_load) {
        po_throw_code(ctx, "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN",
                      "module loader unavailable");
        return NULL;
    }
    rc = q->host.module_load(q->host.opaque, module_name ? module_name : "",
                             module_name ? strlen(module_name) : 0, &src, &len,
                             &ec, &em);
    if (rc != 0 || !src) {
        po_throw_code(ctx, ec ? ec : "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN",
                      em ? em : "module could not be loaded");
        free(src);
        free(ec);
        free(em);
        return NULL;
    }
    buf = (char *)malloc(len + 1);
    if (!buf) {
        free(src);
        free(ec);
        free(em);
        po_throw_code(ctx, "POLYORCH_TASK_SCRIPT_LIMIT_EXCEEDED",
                      "out of memory");
        return NULL;
    }
    memcpy(buf, src, len);
    buf[len] = '\0';
    free(src);
    free(ec);
    free(em);
    v = JS_Eval(ctx, buf, len, module_name ? module_name : "<module>",
                JS_EVAL_TYPE_MODULE | JS_EVAL_FLAG_COMPILE_ONLY);
    free(buf);
    if (JS_IsException(v))
        return NULL;
    if (JS_VALUE_GET_TAG(v) == JS_TAG_MODULE)
        m = (JSModuleDef *)JS_VALUE_GET_PTR(v);
    JS_FreeValue(ctx, v);
    if (!m) {
        po_throw_code(ctx, "POLYORCH_TASK_SCRIPT_MODULE_FORBIDDEN",
                      "module could not be compiled");
        return NULL;
    }
    return m;
}

void po_qjs_configure_loader(PoQjs *q) {
    if (!q)
        return;
    JS_SetModuleLoaderFunc(q->rt, po_module_normalize, po_module_load, q);
}

static const char *PO_PRELUDE =
    "(function(){\n"
    "  'use strict';\n"
    "  const g = globalThis;\n"
    "  const hostLog = g.__po_host_log;\n"
    "  const hostFail = g.__po_host_fail;\n"
    "  const hostFs = g.__po_host_fs;\n"
    "  const hostClock = g.__po_host_clock;\n"
    "  const hostRandom = g.__po_host_random;\n"
    "  const hostProcess = g.__po_host_process;\n"
    "  const fmt = (v) => {\n"
    "    if (typeof v === 'string') return v;\n"
    "    if (v === undefined) return 'undefined';\n"
    "    if (v === null) return 'null';\n"
    "    if (typeof v === 'number' || typeof v === 'boolean' || typeof v === 'bigint') return String(v);\n"
    "    if (typeof v === 'symbol') return String(v);\n"
    "    if (typeof v === 'function') return String(v);\n"
    "    if (typeof v === 'object') {\n"
    "      try { const s = JSON.stringify(v); if (typeof s === 'string') return s; } catch (e) {}\n"
    "      try { return String(v); } catch (e) {}\n"
    "    }\n"
    "    return String(v);\n"
    "  };\n"
    "  const log = (...args) => { hostLog(args.map(fmt).join(' ')); };\n"
    "  const fail = (msg) => { hostFail(msg === undefined ? 'script failed' : String(msg)); };\n"
    "  const normData = (data) => {\n"
    "    if (typeof data === 'string') return data;\n"
    "    if (data instanceof Uint8Array) return data;\n"
    "    if (data instanceof ArrayBuffer) return new Uint8Array(data);\n"
    "    if (ArrayBuffer.isView(data)) return new Uint8Array(data.buffer, data.byteOffset, data.byteLength);\n"
    "    throw new TypeError('data must be a string or Uint8Array');\n"
    "  };\n"
    "  const fs = {};\n"
    "  fs.readFile = (path, options) => {\n"
    "    let flags = 0;\n"
    "    if (options === true || options === 'binary' || options === 'bytes') flags = 1;\n"
    "    else if (options && typeof options === 'object' && (options.binary === true || options.encoding === 'binary' || options.encoding === 'bytes')) flags = 1;\n"
    "    return hostFs('readFile', String(path), '', undefined, flags);\n"
    "  };\n"
    "  fs.writeFile = (path, data) => { hostFs('writeFile', String(path), '', normData(data), 0); };\n"
    "  fs.mkdir = (path, options) => {\n"
    "    let flags = 2;\n"
    "    if (options === false || (options && options.recursive === false)) flags = 0;\n"
    "    hostFs('mkdir', String(path), '', undefined, flags);\n"
    "  };\n"
    "  fs.readDir = (path) => hostFs('readDir', String(path), '', undefined, 0);\n"
    "  fs.stat = (path) => hostFs('stat', String(path), '', undefined, 0);\n"
    "  fs.remove = (path, options) => {\n"
    "    let flags = 0;\n"
    "    if (options === true || (options && options.recursive === true)) flags = 2;\n"
    "    hostFs('remove', String(path), '', undefined, flags);\n"
    "  };\n"
    "  fs.rename = (from, to, options) => {\n"
    "    let flags = 1;\n"
    "    if (options === false || (options && typeof options === 'object' && options.replace === false)) flags = 0;\n"
    "    hostFs('rename', String(from), String(to), undefined, flags);\n"
    "  };\n"
    "  fs.copy = (from, to, options) => {\n"
    "    let flags = 0;\n"
    "    if (options === true || (options && typeof options === 'object' && options.replace === true)) flags = 1;\n"
    "    hostFs('copy', String(from), String(to), undefined, flags);\n"
    "  };\n"
    "  fs.link = (from, to, options) => {\n"
    "    let flags = 0;\n"
    "    if (options === 'symlink' || (options && typeof options === 'object' && options.mode === 'symlink')) flags |= 4;\n"
    "    if (options === true || (options && typeof options === 'object' && options.replace === true)) flags |= 1;\n"
    "    hostFs('link', String(from), String(to), undefined, flags);\n"
    "  };\n"
    "  Object.freeze(fs);\n"
    "  const deepFreeze = (o) => {\n"
    "    if (o && typeof o === 'object') {\n"
    "      for (const k of Object.keys(o)) deepFreeze(o[k]);\n"
    "      Object.freeze(o);\n"
    "    }\n"
    "    return o;\n"
    "  };\n"
    "  const task = deepFreeze(JSON.parse(g.__po_task_json));\n"
    "  const poly = {};\n"
    "  Object.defineProperty(poly, 'task', { value: task, enumerable: true });\n"
    "  Object.defineProperty(poly, 'fs', { value: fs, enumerable: true });\n"
    "  Object.defineProperty(poly, 'log', { value: log, enumerable: true });\n"
    "  Object.defineProperty(poly, 'fail', { value: fail, enumerable: true });\n"
    "  Object.defineProperty(poly, 'clockNow', { value: () => hostClock(), enumerable: true });\n"
    "  Object.defineProperty(poly, 'random', { value: () => hostRandom(), enumerable: true });\n"
    "  const processObj = {\n"
    "    run: (request) => {\n"
    "      if (!request || typeof request !== 'object' || typeof request.program !== 'string' || request.program.length === 0) throw new TypeError('process.run requires { program: string, args?: string[] }');\n"
    "      if (request.args !== undefined && !Array.isArray(request.args)) throw new TypeError('process.run args must be an array');\n"
    "      return hostProcess(JSON.stringify(request));\n"
    "    }\n"
    "  };\n"
    "  Object.freeze(processObj);\n"
    "  Object.defineProperty(poly, 'process', { value: processObj, enumerable: true });\n"
    "  Object.freeze(poly);\n"
    "  const consoleObj = { log, info: log, warn: log, error: log, debug: log };\n"
    "  Object.freeze(consoleObj);\n"
    "  try { Object.defineProperty(g, 'console', { value: consoleObj, writable: false, configurable: false, enumerable: false }); } catch (e) {}\n"
    "  try { Object.defineProperty(g, 'polyorch', { value: poly, writable: false, configurable: false, enumerable: true }); } catch (e) {}\n"
    "  const OrigDate = g.Date;\n"
    "  function FixedDate(...args) {\n"
    "    if (!new.target) return new OrigDate(hostClock()).toString();\n"
    "    if (args.length === 0) return new OrigDate(hostClock());\n"
    "    return new OrigDate(...args);\n"
    "  }\n"
    "  FixedDate.prototype = OrigDate.prototype;\n"
    "  Object.defineProperty(FixedDate, 'now', { value: () => hostClock(), writable: false, configurable: false });\n"
    "  Object.defineProperty(FixedDate, 'parse', { value: OrigDate.parse, writable: false, configurable: false });\n"
    "  Object.defineProperty(FixedDate, 'UTC', { value: OrigDate.UTC, writable: false, configurable: false });\n"
    "  Object.defineProperty(FixedDate, 'name', { value: 'Date', configurable: true });\n"
    "  try { Object.defineProperty(g, 'Date', { value: FixedDate, writable: true, configurable: true }); } catch (e) {}\n"
    "  try { delete g.__po_task_json; delete g.__po_host_log; delete g.__po_host_fs; delete g.__po_host_fail; delete g.__po_host_clock; delete g.__po_host_random; delete g.__po_host_process; } catch (e) {}\n"
    "})();\n";

int po_qjs_install_api(PoQjs *q, const char *task_json, char **err_code,
                       char **err_msg, char **err_stack) {
    JSContext *ctx;
    JSValue global, v;
    if (err_code)
        *err_code = NULL;
    if (err_msg)
        *err_msg = NULL;
    if (err_stack)
        *err_stack = NULL;
    if (!q || !q->ctx)
        return 1;
    ctx = q->ctx;
    global = JS_GetGlobalObject(ctx);
    if (JS_IsException(global)) {
        po_capture_exception(ctx, err_code, err_msg, err_stack);
        return 1;
    }
    JS_SetPropertyStr(ctx, global, "__po_task_json",
                      JS_NewString(ctx, task_json ? task_json : "{}"));
    JS_SetPropertyStr(ctx, global, "__po_host_log",
                      JS_NewCFunction(ctx, js_host_log, "__po_host_log", 1));
    JS_SetPropertyStr(ctx, global, "__po_host_fail",
                      JS_NewCFunction(ctx, js_host_fail, "__po_host_fail", 1));
    JS_SetPropertyStr(ctx, global, "__po_host_fs",
                      JS_NewCFunction(ctx, js_host_fs, "__po_host_fs", 5));
    JS_SetPropertyStr(ctx, global, "__po_host_clock",
                      JS_NewCFunction(ctx, js_host_clock, "__po_host_clock", 0));
    JS_SetPropertyStr(ctx, global, "__po_host_random",
                      JS_NewCFunction(ctx, js_host_random, "__po_host_random", 0));
    JS_SetPropertyStr(ctx, global, "__po_host_process",
                      JS_NewCFunction(ctx, js_host_process, "__po_host_process", 1));
    JS_FreeValue(ctx, global);
    v = JS_Eval(ctx, PO_PRELUDE, strlen(PO_PRELUDE), "<polyorch-prelude>",
                JS_EVAL_TYPE_GLOBAL);
    if (JS_IsException(v)) {
        po_capture_exception(ctx, err_code, err_msg, err_stack);
        JS_FreeValue(ctx, v);
        return 1;
    }
    JS_FreeValue(ctx, v);
    return 0;
}

int po_qjs_run_module(PoQjs *q, const char *source, size_t len,
                      const char *filename, char **err_code, char **err_msg,
                      char **err_stack) {
    char *ec = NULL, *em = NULL, *es = NULL;
    char *buf;
    JSValue v;
    int failed = 0;
    if (err_code)
        *err_code = NULL;
    if (err_msg)
        *err_msg = NULL;
    if (err_stack)
        *err_stack = NULL;
    if (!q || !q->ctx) {
        if (err_code)
            *err_code = po_strdup("POLYORCH_TASK_SCRIPT_FAILED");
        if (err_msg)
            *err_msg = po_strdup("runtime unavailable");
        if (err_stack)
            *err_stack = po_strdup("runtime unavailable");
        return 1;
    }
    q->running = 1;
    q->stop_reason = PO_STOP_NONE;
    q->ticks = 0;
    q->start_ms = po_now_ms();
    q->in_job = 0;
    po_clear_unhandled(q);
    buf = (char *)malloc(len + 1);
    if (!buf) {
        q->running = 0;
        if (err_code)
            *err_code = po_strdup("POLYORCH_TASK_SCRIPT_LIMIT_EXCEEDED");
        if (err_msg)
            *err_msg = po_strdup("out of memory");
        if (err_stack)
            *err_stack = po_strdup("out of memory");
        return 1;
    }
    memcpy(buf, source, len);
    buf[len] = '\0';
    v = JS_Eval(q->ctx, buf, len, filename ? filename : "<script>",
                JS_EVAL_TYPE_MODULE);
    free(buf);
    if (JS_IsException(v)) {
        po_capture_exception(q->ctx, &ec, &em, &es);
        failed = 1;
    } else if (JS_IsObject(v)) {
        for (;;) {
            JSContext *jctx = NULL;
            int r;
            q->in_job = 1;
            r = JS_ExecutePendingJob(q->rt, &jctx);
            q->in_job = 0;
            if (r == 0)
                break;
            if (r < 0) {
                po_capture_exception(jctx ? jctx : q->ctx, &ec, &em, &es);
                failed = 1;
                break;
            }
            if (q->is_cancelled && q->is_cancelled(q->cancel_opaque)) {
                q->stop_reason = PO_STOP_CANCEL;
                failed = 1;
                break;
            }
            if (q->time_ms > 0 &&
                po_now_ms() - q->start_ms >= (int64_t)q->time_ms) {
                q->stop_reason = PO_STOP_TIME;
                failed = 1;
                break;
            }
        }
        if (!failed) {
            JSPromiseStateEnum st = JS_PromiseState(q->ctx, v);
            if (st == JS_PROMISE_REJECTED) {
                JSValue reason = JS_PromiseResult(q->ctx, v);
                po_capture_value(q->ctx, reason, &ec, &em, &es);
                JS_FreeValue(q->ctx, reason);
                failed = 1;
            } else if (st == JS_PROMISE_PENDING) {
                if (q->stop_reason == PO_STOP_NONE)
                    q->stop_reason = PO_STOP_TIME;
                failed = 1;
            }
        }
    }
    JS_FreeValue(q->ctx, v);
    q->running = 0;
    if (!failed && q->unhandled_pending) {
        ec = q->unhandled_code;
        em = q->unhandled_msg;
        es = q->unhandled_stack;
        q->unhandled_code = NULL;
        q->unhandled_msg = NULL;
        q->unhandled_stack = NULL;
        q->unhandled_pending = 0;
        failed = 1;
    } else if (q->unhandled_pending) {
        po_clear_unhandled(q);
    }
    if (!failed)
        return 0;
    po_override_error(q, &ec, &em, &es);
    if (err_code)
        *err_code = ec;
    else
        free(ec);
    if (err_msg)
        *err_msg = em;
    else
        free(em);
    if (err_stack)
        *err_stack = es;
    else
        free(es);
    return 1;
}

void po_qjs_free_str(char *p) {
    free(p);
}

/* Phase 0a host bridge stub used by the security/fuzz target. */
static JSValue js_polyorch_log(JSContext *ctx, JSValueConst this_val, int argc,
                               JSValueConst *argv) {
    (void)ctx;
    (void)this_val;
    (void)argc;
    (void)argv;
    return JS_UNDEFINED;
}

static int po_install_bridge(PoQjs *q) {
    JSValue global = JS_GetGlobalObject(q->ctx);
    JSValue poly = JS_NewObject(q->ctx);
    JSValue task = JS_NewObject(q->ctx);
    JSValue logfn = JS_NewCFunction(q->ctx, js_polyorch_log, "log", 1);
    if (JS_IsException(global) || JS_IsException(poly) || JS_IsException(task) ||
        JS_IsException(logfn)) {
        JS_FreeValue(q->ctx, global);
        JS_FreeValue(q->ctx, poly);
        JS_FreeValue(q->ctx, task);
        JS_FreeValue(q->ctx, logfn);
        return -1;
    }
    JS_SetPropertyStr(q->ctx, task, "id", JS_NewString(q->ctx, "fuzz"));
    JS_SetPropertyStr(q->ctx, poly, "task", task);
    JS_SetPropertyStr(q->ctx, poly, "log", logfn);
    JS_SetPropertyStr(q->ctx, global, "polyorch", poly);
    JS_FreeValue(q->ctx, global);
    return 0;
}

static int po_eval_internal(PoQjs *q, const char *src, size_t len,
                            const char *filename, int eval_flags, char **out,
                            char **err, int install_bridge) {
    JSValue v;
    if (out)
        *out = NULL;
    if (err)
        *err = NULL;
    if (install_bridge && po_install_bridge(q) != 0) {
        if (err)
            *err = po_take_exception(q->ctx);
        return 1;
    }
    v = JS_Eval(q->ctx, src, len, filename ? filename : "<input>",
                eval_flags);
    if (JS_IsException(v)) {
        if (err)
            *err = po_take_exception(q->ctx);
        JS_FreeValue(q->ctx, v);
        return 1;
    }
    if (out) {
        const char *s = JS_ToCString(q->ctx, v);
        *out = po_strdup(s ? s : "");
        if (s)
            JS_FreeCString(q->ctx, s);
    }
    JS_FreeValue(q->ctx, v);
    return 0;
}

int po_qjs_eval(PoQjs *q, const char *src, size_t len, const char *filename,
                char **out, char **err) {
    return po_eval_internal(q, src, len, filename, JS_EVAL_TYPE_GLOBAL, out,
                            err, 0);
}

int po_qjs_eval_bridge(PoQjs *q, const char *src, size_t len,
                       const char *filename, char **out, char **err) {
    return po_eval_internal(q, src, len, filename, JS_EVAL_TYPE_GLOBAL, out,
                            err, 1);
}
