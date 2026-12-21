/* Minimal C shim over the vendored QuickJS engine.
 * No bytecode reader/writer is exposed or called anywhere in this shim. */
#include "quickjs.h"
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct PoQjs {
    JSRuntime *rt;
    JSContext *ctx;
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
    return q;
}

void po_qjs_free(PoQjs *q) {
    if (!q)
        return;
    if (q->ctx)
        JS_FreeContext(q->ctx);
    if (q->rt)
        JS_FreeRuntime(q->rt);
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

static int po_eval_internal(PoQjs *q, const char *src, size_t len, const char *filename,
                            int eval_flags, char **out, char **err, int install_bridge);

int po_qjs_eval(PoQjs *q, const char *src, size_t len, const char *filename,
                char **out, char **err) {
    return po_eval_internal(q, src, len, filename, JS_EVAL_TYPE_GLOBAL, out, err, 0);
}

int po_qjs_eval_bridge(PoQjs *q, const char *src, size_t len, const char *filename,
                       char **out, char **err) {
    return po_eval_internal(q, src, len, filename, JS_EVAL_TYPE_GLOBAL, out, err, 1);
}

void po_qjs_free_str(char *p) {
    free(p);
}

/* Host bridge stub used by the Phase 0a host-bridge fuzz target; extended by T1A-5. */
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

static int po_eval_internal(PoQjs *q, const char *src, size_t len, const char *filename,
                            int eval_flags, char **out, char **err, int install_bridge) {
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
    v = JS_Eval(q->ctx, src, len, filename ? filename : "<input>", eval_flags);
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
