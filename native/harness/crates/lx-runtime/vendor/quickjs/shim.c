/* The calls the Rust side uses. Values cross as UTF-8 text or bytes, never as script objects. */
#include <stdlib.h>
#include <string.h>
#include "quickjs.h"

enum { LX_TEXT = 0, LX_BYTES = 1, LX_ERROR = 2 };

typedef struct lx_out {
    JSContext *cx;
    JSValue value;
} lx_out;
typedef void (*lx_host)(void *user, int op, const char *text, size_t text_len, const uint8_t *bytes, size_t bytes_len, lx_out *out);
typedef int (*lx_stop)(void *user);
typedef void (*lx_text)(void *to, const char *text, size_t len);

typedef struct lx_js {
    JSRuntime *rt;
    JSContext *cx;
    JSValue deliver;
    lx_host host;
    lx_stop stop;
    void *user;
} lx_js;

void lx_js_reply(lx_out *out, int kind, const uint8_t *data, size_t len) {
    JS_FreeValue(out->cx, out->value);
    if (kind == LX_BYTES)
        out->value = JS_NewArrayBufferCopy(out->cx, data, len);
    else if (kind == LX_TEXT)
        out->value = JS_NewStringLen(out->cx, (const char *)data, len);
    else
        out->value = JS_ThrowTypeError(out->cx, "%.*s", (int)(len > 400 ? 400 : len), (const char *)data);
}

/* host(op, text, Uint8Array?) */
static JSValue call_host(JSContext *cx, JSValueConst self, int argc, JSValueConst *argv) {
    lx_js *js = JS_GetContextOpaque(cx);
    int32_t op = 0;
    size_t text_len = 0, bytes_len = 0;
    const char *text;
    const uint8_t *bytes = NULL;
    lx_out out = { cx, JS_UNDEFINED };
    (void)self;
    if (argc < 2 || JS_ToInt32(cx, &op, argv[0]))
        return JS_ThrowTypeError(cx, "bad call");
    text = JS_ToCStringLen(cx, &text_len, argv[1]);
    if (!text)
        return JS_EXCEPTION;
    if (argc > 2 && !JS_IsUndefined(argv[2])) {
        bytes = JS_GetUint8Array(cx, &bytes_len, argv[2]);
        if (!bytes && JS_HasException(cx)) {
            JS_FreeCString(cx, text);
            return JS_EXCEPTION;
        }
    }
    js->host(js->user, op, text, text_len, bytes, bytes_len, &out);
    JS_FreeCString(cx, text);
    return out.value;
}

static int on_interrupt(JSContext *cx, void *opaque) {
    lx_js *js = opaque;
    (void)cx;
    return js->stop(js->user);
}

static void put_error(lx_js *js, lx_text put, void *to) {
    JSValue error = JS_GetException(js->cx);
    JSValue message = JS_IsObject(error) ? JS_GetPropertyStr(js->cx, error, "message") : JS_UNDEFINED;
    size_t len = 0;
    const char *text = NULL;
    if (JS_IsString(message))
        text = JS_ToCStringLen(js->cx, &len, message);
    if (!text) {
        JS_FreeValue(js->cx, JS_GetException(js->cx));
        text = JS_ToCStringLen(js->cx, &len, error);
    }
    if (text) {
        put(to, text, len);
        JS_FreeCString(js->cx, text);
    } else {
        JS_FreeValue(js->cx, JS_GetException(js->cx));
        put(to, "error", 5);
    }
    JS_FreeValue(js->cx, message);
    JS_FreeValue(js->cx, error);
}

void lx_js_free(lx_js *js) {
    if (!js)
        return;
    if (js->cx) {
        JS_FreeValue(js->cx, js->deliver);
        JS_FreeContext(js->cx);
    }
    if (js->rt)
        JS_FreeRuntime(js->rt);
    free(js);
}

/* `prelude` is a function expression taking the host function and `about`, and giving back the function
   that receives events. Neither is reachable from other scripts. */
lx_js *lx_js_new(lx_host host, lx_stop stop, void *user, size_t memory, size_t stack, const char *prelude, size_t prelude_len,
                 const char *about, size_t about_len, lx_text put, void *to) {
    lx_js *js = calloc(1, sizeof(*js));
    JSValue make, args[2], made;
    if (!js)
        return NULL;
    js->host = host;
    js->stop = stop;
    js->user = user;
    js->deliver = JS_UNDEFINED;
    js->rt = JS_NewRuntime();
    if (js->rt) {
        JS_SetMemoryLimit(js->rt, memory);
        JS_SetMaxStackSize(js->rt, stack);
        JS_SetInterruptHandler(js->rt, on_interrupt, js);
        js->cx = JS_NewContext(js->rt);
    }
    if (!js->cx) {
        lx_js_free(js);
        return NULL;
    }
    JS_SetContextOpaque(js->cx, js);
    make = JS_Eval(js->cx, prelude, prelude_len, "prelude.js", JS_EVAL_TYPE_GLOBAL);
    args[0] = JS_NewCFunction(js->cx, call_host, "host", 3);
    args[1] = JS_NewStringLen(js->cx, about, about_len);
    made = JS_IsException(make) ? JS_EXCEPTION : JS_Call(js->cx, make, JS_UNDEFINED, 2, (JSValueConst *)args);
    JS_FreeValue(js->cx, args[0]);
    JS_FreeValue(js->cx, args[1]);
    JS_FreeValue(js->cx, make);
    if (JS_IsException(made)) {
        put_error(js, put, to);
        lx_js_free(js);
        return NULL;
    }
    js->deliver = made;
    return js;
}

/* 0 when the script ran, otherwise its error went to `put`. */
int lx_js_eval(lx_js *js, const char *code, size_t len, const char *name, lx_text put, void *to) {
    JSValue value = JS_Eval(js->cx, code, len, name, JS_EVAL_TYPE_GLOBAL);
    if (JS_IsException(value)) {
        put_error(js, put, to);
        return 1;
    }
    JS_FreeValue(js->cx, value);
    return 0;
}

int lx_js_deliver(lx_js *js, const char *kind, const char *text, size_t text_len, const uint8_t *bytes, size_t bytes_len, lx_text put, void *to) {
    JSValue args[3], value;
    int bad;
    args[0] = JS_NewString(js->cx, kind);
    args[1] = JS_NewStringLen(js->cx, text, text_len);
    args[2] = bytes ? JS_NewArrayBufferCopy(js->cx, bytes, bytes_len) : JS_UNDEFINED;
    value = JS_Call(js->cx, js->deliver, JS_UNDEFINED, 3, (JSValueConst *)args);
    bad = JS_IsException(value);
    if (bad)
        put_error(js, put, to);
    JS_FreeValue(js->cx, value);
    JS_FreeValue(js->cx, args[0]);
    JS_FreeValue(js->cx, args[1]);
    JS_FreeValue(js->cx, args[2]);
    return bad;
}

/* Runs one waiting promise callback: 1 done, 0 nothing left, -1 it failed. */
int lx_js_job(lx_js *js, lx_text put, void *to) {
    JSContext *cx;
    int ran = JS_ExecutePendingJob(js->rt, &cx);
    if (ran < 0)
        put_error(js, put, to);
    return ran;
}

size_t lx_js_memory(lx_js *js) {
    JSMemoryUsage usage;
    JS_ComputeMemoryUsage(js->rt, &usage);
    return (size_t)usage.malloc_size;
}
