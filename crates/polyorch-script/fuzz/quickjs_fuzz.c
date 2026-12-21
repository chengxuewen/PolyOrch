/* Named QuickJS fuzz/regression target for T0A-4 (parser/module_loader/host_bridge).
 * Compiled with ASan/UBSan by scripts/ci/run-quickjs-security.sh. */
#include "quickjs.h"
#include <dirent.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

typedef struct PoQjs PoQjs;
extern const char *po_qjs_version(void);
extern PoQjs *po_qjs_new(size_t memory_limit, size_t stack_limit);
extern void po_qjs_free(PoQjs *q);
extern int po_qjs_eval(PoQjs *q, const char *src, size_t len, const char *filename,
                       char **out, char **err);
extern int po_qjs_eval_bridge(PoQjs *q, const char *src, size_t len, const char *filename,
                              char **out, char **err);
extern void po_qjs_free_str(char *p);

static uint64_t rng_state = 0x9e3779b97f4a7c15ULL;

static uint32_t rnd(void) {
    rng_state ^= rng_state << 13;
    rng_state ^= rng_state >> 7;
    rng_state ^= rng_state << 17;
    return (uint32_t)(rng_state >> 32);
}

static double now_sec(void) {
    struct timespec ts;
    if (clock_gettime(CLOCK_MONOTONIC, &ts) != 0)
        return 0.0;
    return (double)ts.tv_sec + (double)ts.tv_nsec / 1e9;
}

static void gen_source(char *dst, size_t cap, int target) {
    static const char *parser_tpl[] = {
        "var a = [1,2,3]; a.map(x => x * 2).filter(x => x > 2).join(',');",
        "function f(x) { if (x > 1) return f(x - 1) + 1; return 0; } f(3);",
        "let s = `t${1 + 2}`; s + /a(b|c)*/g.test('ab');",
        "const o = { a: 1, b: [2, 3], c() { return this.a; } }; JSON.stringify(o);",
        "for (let i = 0; i < 5; i++) { this['x' + i] = i; }",
    };
    static const char *module_tpl[] = {
        "import { value } from 'dep.mjs'; export default value + 1;",
        "import data from 'missing.mjs';",
        "export const a = 1; export function f() { return a; }",
        "import('dynamic.mjs').catch(() => 0);",
    };
    static const char *bridge_tpl[] = {
        "polyorch.log('hello'); polyorch.task.id;",
        "polyorch.log({ a: [1,2,3], b: 'text' });",
        "polyorch.task.id.length + polyorch.task.id.charCodeAt(0);",
        "polyorch.log(1,2,3,4); 'ok';",
    };
    const char *base = "var x = 1; x + 2;";
    int extra = 0;
    if (target == 0) {
        base = parser_tpl[rnd() % (sizeof(parser_tpl) / sizeof(parser_tpl[0]))];
        extra = (int)(rnd() % 5);
    } else if (target == 1) {
        base = module_tpl[rnd() % (sizeof(module_tpl) / sizeof(module_tpl[0]))];
        extra = (int)(rnd() % 3);
    } else {
        base = bridge_tpl[rnd() % (sizeof(bridge_tpl) / sizeof(bridge_tpl[0]))];
        extra = (int)(rnd() % 3);
    }
    size_t len = strlen(base);
    if (len >= cap)
        len = cap - 1;
    memcpy(dst, base, len);
    dst[len] = '\0';
    /* Mutate a few printable/structural bytes deterministically. */
    for (int i = 0; i < extra && len + 8 < cap; i++) {
        static const char alphabet[] = "(){}[]'\"`$/*+\\-;,.:<>=\n\t";
        char c = alphabet[rnd() % (sizeof(alphabet) - 1)];
        size_t pos = len ? (rnd() % len) : 0;
        memmove(dst + pos + 1, dst + pos, len - pos + 1);
        dst[pos] = c;
        len++;
    }
}

static void run_parser(const char *src, size_t len) {
    PoQjs *q = po_qjs_new(256 * 1024, 128 * 1024);
    if (!q) {
        fprintf(stderr, "fuzz: cannot create runtime\n");
        exit(2);
    }
    char *out = NULL, *err = NULL;
    (void)po_qjs_eval(q, src, len, "fuzz.js", &out, &err);
    if (out)
        po_qjs_free_str(out);
    if (err)
        po_qjs_free_str(err);
    po_qjs_free(q);
}

static JSModuleDef *fuzz_loader(JSContext *ctx, const char *module_name, void *opaque) {
    const char *src = "export const value = 1;\n";
    (void)opaque;
    if (!module_name || strstr(module_name, "missing") || strstr(module_name, "dynamic"))
        return NULL;
    JSValue v = JS_Eval(ctx, src, strlen(src), module_name,
                        JS_EVAL_TYPE_MODULE | JS_EVAL_FLAG_COMPILE_ONLY);
    if (JS_IsException(v))
        return NULL;
    JSModuleDef *m = (JSModuleDef *)JS_VALUE_GET_PTR(v);
    JS_FreeValue(ctx, v);
    return m;
}

static char *fuzz_normalize(JSContext *ctx, const char *base, const char *name, void *opaque) {
    (void)base;
    (void)opaque;
    if (!name || strstr(name, "..") || name[0] == '/')
        return NULL;
    return js_strdup(ctx, name);
}

static void run_module(const char *src, size_t len) {
    JSRuntime *rt = JS_NewRuntime();
    if (!rt)
        exit(2);
    JS_SetMemoryLimit(rt, 256 * 1024);
    JS_SetMaxStackSize(rt, 128 * 1024);
    JS_SetModuleLoaderFunc(rt, fuzz_normalize, fuzz_loader, NULL);
    JSContext *ctx = JS_NewContext(rt);
    if (!ctx) {
        JS_FreeRuntime(rt);
        exit(2);
    }
    JSValue v = JS_Eval(ctx, src, len, "fuzz.mjs", JS_EVAL_TYPE_MODULE);
    int exc = JS_IsException(v);
    JS_FreeValue(ctx, v);
    if (exc) {
        JSValue ex = JS_GetException(ctx);
        JS_FreeValue(ctx, ex);
    }
    JS_FreeContext(ctx);
    JS_FreeRuntime(rt);
}

static void run_bridge(const char *src, size_t len) {
    PoQjs *q = po_qjs_new(256 * 1024, 128 * 1024);
    if (!q) {
        fprintf(stderr, "fuzz: cannot create runtime\n");
        exit(2);
    }
    char *out = NULL, *err = NULL;
    (void)po_qjs_eval_bridge(q, src, len, "bridge.js", &out, &err);
    if (out)
        po_qjs_free_str(out);
    if (err)
        po_qjs_free_str(err);
    po_qjs_free(q);
}

static char *read_file(const char *path, size_t *len_out) {
    FILE *f = fopen(path, "rb");
    if (!f)
        return NULL;
    if (fseek(f, 0, SEEK_END) != 0) {
        fclose(f);
        return NULL;
    }
    long n = ftell(f);
    if (n < 0) {
        fclose(f);
        return NULL;
    }
    rewind(f);
    char *buf = (char *)malloc((size_t)n + 1);
    if (!buf) {
        fclose(f);
        return NULL;
    }
    size_t got = fread(buf, 1, (size_t)n, f);
    fclose(f);
    buf[got] = '\0';
    *len_out = got;
    return buf;
}

static int run_corpus(const char *dir, int target, int *count_out) {
    DIR *d = opendir(dir);
    if (!d) {
        fprintf(stderr, "quickjs_fuzz: corpus directory missing: %s\n", dir);
        return -1;
    }
    struct dirent *ent;
    int count = 0;
    while ((ent = readdir(d)) != NULL) {
        if (ent->d_name[0] == '.')
            continue;
        char path[4096];
        snprintf(path, sizeof(path), "%s/%s", dir, ent->d_name);
        size_t len = 0;
        char *buf = read_file(path, &len);
        if (!buf)
            continue;
        if (len == 0) {
            free(buf);
            continue;
        }
        if (target == 0)
            run_parser(buf, len);
        else if (target == 1)
            run_module(buf, len);
        else
            run_bridge(buf, len);
        free(buf);
        count++;
    }
    closedir(d);
    *count_out += count;
    return 0;
}

int main(int argc, char **argv) {
    if (argc < 5) {
        fprintf(stderr,
                "usage: quickjs_fuzz <parser|module_loader|host_bridge|all> <seconds> "
                "<corpus_dir> <out_dir> [cve_seed]\n");
        return 2;
    }
    const char *which = argv[1];
    double seconds = atof(argv[2]);
    if (seconds < 0)
        seconds = 0;
    const char *corpus = argv[3];
    const char *outdir = argv[4];
    const char *cve_seed = argc > 5 ? argv[5] : NULL;
    int targets[3] = {0, 0, 0};
    if (strcmp(which, "all") == 0) {
        targets[0] = targets[1] = targets[2] = 1;
    } else if (strcmp(which, "parser") == 0) {
        targets[0] = 1;
    } else if (strcmp(which, "module_loader") == 0) {
        targets[1] = 1;
    } else if (strcmp(which, "host_bridge") == 0) {
        targets[2] = 1;
    } else {
        fprintf(stderr, "quickjs_fuzz: unknown target %s\n", which);
        return 2;
    }
    const char *names[3] = {"parser", "module_loader", "host_bridge"};
    int corpus_counts[3] = {0, 0, 0};
    for (int t = 0; t < 3; t++) {
        if (!targets[t])
            continue;
        char dir[4096];
        snprintf(dir, sizeof(dir), "%s/%s", corpus, names[t]);
        if (run_corpus(dir, t, &corpus_counts[t]) != 0)
            return 2;
        if (corpus_counts[t] <= 0) {
            fprintf(stderr, "quickjs_fuzz: empty corpus for target %s\n", names[t]);
            return 2;
        }
    }
    int seed_loaded = 0;
    if (cve_seed && targets[0]) {
        size_t len = 0;
        char *buf = read_file(cve_seed, &len);
        if (!buf || len == 0) {
            free(buf);
            fprintf(stderr, "quickjs_fuzz: cannot read non-empty CVE seed: %s\n", cve_seed);
            return 2;
        }
        run_parser(buf, len);
        free(buf);
        corpus_counts[0]++;
        seed_loaded = 1;
    } else if (cve_seed && !targets[0]) {
        fprintf(stderr, "quickjs_fuzz: CVE seed requires parser target\n");
        return 2;
    }
    double start = now_sec();
    long iterations = 0;
    char src[4096];
    while (now_sec() - start < seconds) {
        int t;
        if (which[0] == 'a')
            t = (int)(rnd() % 3);
        else if (targets[0])
            t = 0;
        else if (targets[1])
            t = 1;
        else
            t = 2;
        gen_source(src, sizeof(src), t);
        if (t == 0)
            run_parser(src, strlen(src));
        else if (t == 1)
            run_module(src, strlen(src));
        else
            run_bridge(src, strlen(src));
        iterations++;
        if (iterations > 2000000)
            break;
    }
    char report_path[4096];
    snprintf(report_path, sizeof(report_path), "%s/report.json", outdir);
    FILE *rf = fopen(report_path, "w");
    if (!rf) {
        fprintf(stderr, "quickjs_fuzz: cannot write report %s\n", report_path);
        return 2;
    }
    fprintf(rf,
            "{\"schemaVersion\":0,\"engineVersion\":\"%s\",\"seconds\":%.3f,"
            "\"iterations\":%ld,\"corpus\":{\"parser\":%d,\"module_loader\":%d,"
            "\"host_bridge\":%d},\"cveSeed\":%s}\n",
            po_qjs_version(), seconds, iterations, corpus_counts[0], corpus_counts[1],
            corpus_counts[2], seed_loaded ? "true" : "false");
    fclose(rf);
    return 0;
}
