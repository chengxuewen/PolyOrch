#include <node_api.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

extern uint32_t polyglot_core_abi_version(void);
extern uint32_t polyglot_core_score(const char* label, int32_t raw);

static napi_value AbiVersion(napi_env env, napi_callback_info info) {
  (void)info;
  napi_value result;
  napi_create_uint32(env, polyglot_core_abi_version(), &result);
  return result;
}

static napi_value Score(napi_env env, napi_callback_info info) {
  size_t argc = 2;
  napi_value argv[2];
  napi_get_cb_info(env, info, &argc, argv, NULL, NULL);
  if (argc < 2) {
    napi_throw_type_error(env, NULL, "score(label, raw) requires two arguments");
    return NULL;
  }
  napi_valuetype label_type;
  napi_typeof(env, argv[0], &label_type);
  napi_value label_value = argv[0];
  if (label_type == napi_null || label_type == napi_undefined) {
    napi_create_string_utf8(env, "", 0, &label_value);
  } else if (label_type != napi_string) {
    napi_throw_type_error(env, NULL, "label must be a string or null");
    return NULL;
  }
  napi_valuetype raw_type;
  napi_typeof(env, argv[1], &raw_type);
  if (raw_type != napi_number) {
    napi_throw_type_error(env, NULL, "raw must be an integer");
    return NULL;
  }
  double raw_double = 0;
  if (napi_get_value_double(env, argv[1], &raw_double) != napi_ok ||
      !(raw_double >= -2147483648.0 && raw_double <= 2147483647.0)) {
    napi_throw_type_error(env, NULL, "raw must be a 32-bit integer");
    return NULL;
  }
  int32_t raw = (int32_t)raw_double;
  if ((double)raw != raw_double) {
    napi_throw_type_error(env, NULL, "raw must be an integer");
    return NULL;
  }
  size_t len = 0;
  napi_get_value_string_utf8(env, label_value, NULL, 0, &len);
  char* label = (char*)malloc(len + 1);
  if (label == NULL) {
    napi_throw_error(env, NULL, "out of memory");
    return NULL;
  }
  napi_get_value_string_utf8(env, label_value, label, len + 1, &len);
  if (strlen(label) != len) {
    free(label);
    napi_throw_range_error(env, NULL, "label must not contain NUL");
    return NULL;
  }
  uint32_t score = polyglot_core_score(label, raw);
  free(label);
  napi_value result;
  napi_create_uint32(env, score, &result);
  return result;
}

NAPI_MODULE_INIT() {
  napi_value fn;
  napi_create_function(env, "abiVersion", NAPI_AUTO_LENGTH, AbiVersion, NULL, &fn);
  napi_set_named_property(env, exports, "abiVersion", fn);
  napi_create_function(env, "score", NAPI_AUTO_LENGTH, Score, NULL, &fn);
  napi_set_named_property(env, exports, "score", fn);
  return exports;
}
