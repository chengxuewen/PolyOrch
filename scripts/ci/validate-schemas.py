#!/usr/bin/env python3
"""JSON-Schema subset validator + schema lint for PolyOrch machine contracts.

Layout:
  schemas/<stem>.schema.json           schema document (draft 2020-12 subset)
  tests/fixtures/schema/<stem>/valid/*.json
  tests/fixtures/schema/<stem>/invalid/*.json

The validator is stdlib-only (Phase 0a has no Python dependency on jsonschema).
"""
import argparse
import json
import pathlib
import re
import sys
import tempfile

ROOT = pathlib.Path(__file__).resolve().parent.parent.parent


class SchemaError(Exception):
    pass


def _resolve_ref(ref, root):
    if not ref.startswith("#"):
        raise SchemaError("unsupported external $ref: %s" % ref)
    node = root
    for part in ref[2:].split("/") if len(ref) > 1 else []:
        part = part.replace("~1", "/").replace("~0", "~")
        if isinstance(node, dict) and part in node:
            node = node[part]
        else:
            raise SchemaError("unresolved $ref: %s" % ref)
    return node


def validate(instance, schema, root=None, path="$"):
    if root is None:
        root = schema
    errs = []
    if schema is True:
        return errs
    if schema is False:
        return ["%s: schema rejects all values" % path]
    if not isinstance(schema, dict):
        raise SchemaError("schema node must be object/bool at %s" % path)
    if "$ref" in schema:
        target = _resolve_ref(schema["$ref"], root)
        return validate(instance, target, root, path)
    if "type" in schema:
        types = schema["type"] if isinstance(schema["type"], list) else [schema["type"]]
        ok = False
        for t in types:
            if t == "object" and isinstance(instance, dict):
                ok = True
            elif t == "array" and isinstance(instance, list):
                ok = True
            elif t == "string" and isinstance(instance, str):
                ok = True
            elif t == "integer" and isinstance(instance, int) and not isinstance(instance, bool):
                ok = True
            elif t == "number" and isinstance(instance, (int, float)) and not isinstance(instance, bool):
                ok = True
            elif t == "boolean" and isinstance(instance, bool):
                ok = True
            elif t == "null" and instance is None:
                ok = True
        if not ok:
            return ["%s: expected type %s, got %s" % (path, types, type(instance).__name__)]
    if "const" in schema and instance != schema["const"]:
        errs.append("%s: expected const %r" % (path, schema["const"]))
    if "enum" in schema and instance not in schema["enum"]:
        errs.append("%s: value %r not in enum" % (path, instance))
    if isinstance(instance, str):
        if "pattern" in schema and not re.search(schema["pattern"], instance):
            errs.append("%s: %r does not match pattern %s" % (path, instance, schema["pattern"]))
        if "minLength" in schema and len(instance) < schema["minLength"]:
            errs.append("%s: shorter than minLength" % path)
        if "maxLength" in schema and len(instance) > schema["maxLength"]:
            errs.append("%s: longer than maxLength" % path)
    if isinstance(instance, (int, float)) and not isinstance(instance, bool):
        if "minimum" in schema and instance < schema["minimum"]:
            errs.append("%s: below minimum" % path)
        if "maximum" in schema and instance > schema["maximum"]:
            errs.append("%s: above maximum" % path)
    if isinstance(instance, list):
        if "minItems" in schema and len(instance) < schema["minItems"]:
            errs.append("%s: fewer than minItems" % path)
        if "maxItems" in schema and len(instance) > schema["maxItems"]:
            errs.append("%s: more than maxItems" % path)
        if isinstance(schema.get("items"), dict):
            for i, item in enumerate(instance):
                errs.extend(validate(item, schema["items"], root, "%s[%d]" % (path, i)))
    if isinstance(instance, dict):
        for req in schema.get("required", []):
            if req not in instance:
                errs.append("%s: missing required key %s" % (path, req))
        props = schema.get("properties", {})
        if "propertyNames" in schema:
            for key in instance:
                errs.extend(validate(key, schema["propertyNames"], root, "%s.<key:%s>" % (path, key)))
        pp = schema.get("patternProperties", {})
        for key, val in instance.items():
            matched = False
            for pat, sub in pp.items():
                if re.search(pat, key):
                    matched = True
                    errs.extend(validate(val, sub, root, "%s.%s" % (path, key)))
            if key in props:
                errs.extend(validate(val, props[key], root, "%s.%s" % (path, key)))
            elif not matched:
                ap = schema.get("additionalProperties", True)
                if ap is False:
                    errs.append("%s: unknown property %s" % (path, key))
                elif isinstance(ap, dict):
                    errs.extend(validate(val, ap, root, "%s.%s" % (path, key)))
    if "allOf" in schema:
        for sub in schema["allOf"]:
            errs.extend(validate(instance, sub, root, path))
    if "anyOf" in schema:
        if not any(not validate(instance, sub, root, path) for sub in schema["anyOf"]):
            errs.append("%s: no anyOf branch matched" % path)
    if "not" in schema:
        if not validate(instance, schema["not"], root, path):
            errs.append("%s: forbidden by not constraint" % path)
    if "if" in schema:
        if not validate(instance, schema["if"], root, path):
            if "then" in schema:
                errs.extend(validate(instance, schema["then"], root, path))
        elif "else" in schema:
            errs.extend(validate(instance, schema["else"], root, path))
    if "oneOf" in schema:
        branch_errs = []
        matches = 0
        for sub in schema["oneOf"]:
            sub_errs = validate(instance, sub, root, path)
            if not sub_errs:
                matches += 1
            else:
                branch_errs.append(sub_errs[0])
        if matches != 1:
            detail = ""
            if branch_errs:
                uniq = []
                for e in branch_errs:
                    if e not in uniq:
                        uniq.append(e)
                detail = "; branches: " + " | ".join(uniq[:12])
            errs.append("%s: expected exactly one oneOf branch, got %d%s" % (path, matches, detail))
    return errs


PLACEHOLDER = re.compile(r"(?i)^(todo|tbd|placeholder|fixme|xxx)$")


SUPPORTED_KEYWORDS = {
    "$schema", "$id", "title", "description", "type", "properties", "required",
    "additionalProperties", "items", "enum", "const", "pattern", "minLength", "maxLength",
    "minimum", "maximum", "minItems", "maxItems", "anyOf", "oneOf", "allOf", "not",
    "if", "then", "else", "$defs", "$ref", "propertyNames", "patternProperties",
}


def lint_schema(schema, name):
    bad = []
    if not isinstance(schema, dict):
        return ["%s: schema root must be an object" % name]
    if "$schema" not in schema:
        bad.append("%s: missing $schema" % name)
    if "type" not in schema and "oneOf" not in schema and "anyOf" not in schema:
        bad.append("%s: missing type" % name)
    if "$id" not in schema and "title" not in schema:
        bad.append("%s: missing $id/title" % name)

    def kw_walk(node, where):
        if isinstance(node, dict):
            for key in node:
                if key not in SUPPORTED_KEYWORDS and not where.endswith("properties") and key not in node.get("properties", {}):
                    # properties maps contain arbitrary field names; only flag keyword positions
                    if not re.search(r"properties", where):
                        bad.append("%s: unsupported schema keyword %r at %s" % (name, key, where))
            for key, sub in node.get("properties", {}).items():
                kw_walk(sub, where + ".properties." + key)
            for key, sub in node.get("$defs", {}).items():
                kw_walk(sub, where + ".$defs." + key)
            for key in ("items", "additionalProperties", "propertyNames", "not", "if", "then", "else"):
                if isinstance(node.get(key), dict):
                    kw_walk(node[key], where + "." + key)
            for key in ("anyOf", "oneOf", "allOf"):
                for i, sub in enumerate(node.get(key, [])):
                    kw_walk(sub, "%s.%s[%d]" % (where, key, i))
            for pat, sub in node.get("patternProperties", {}).items():
                kw_walk(sub, where + ".patternProperties." + pat)
    kw_walk(schema, "$")
    def walk(node, where):
        if isinstance(node, dict):
            for key, sub in node.get("properties", {}).items():
                if PLACEHOLDER.match(key):
                    bad.append("%s: placeholder property name %s at %s" % (name, key, where))
                walk(sub, where + "." + key)
            for key, sub in node.get("$defs", {}).items():
                walk(sub, where + ".$defs." + key)
            for key in ("items", "additionalProperties", "propertyNames"):
                if isinstance(node.get(key), dict):
                    walk(node[key], where + "." + key)
            for key in ("anyOf", "oneOf", "allOf"):
                for i, sub in enumerate(node.get(key, [])):
                    walk(sub, "%s.%s[%d]" % (where, key, i))
        elif isinstance(node, list):
            for i, sub in enumerate(node):
                walk(sub, "%s[%d]" % (where, i))
    walk(schema, "$")
    return bad


def run(root):
    schemas_dir = root / "schemas"
    findings = []
    schemas = {}
    if not schemas_dir.is_dir():
        return ["schemas/ directory missing"]
    for p in sorted(schemas_dir.glob("*.schema.json")):
        try:
            doc = json.loads(p.read_text(encoding="utf-8"))
        except ValueError as exc:
            findings.append("%s: invalid JSON: %s" % (p.name, exc))
            continue
        findings.extend(lint_schema(doc, p.name))
        schemas[p.name[: -len(".schema.json")]] = doc
    fixture_root = root / "tests/fixtures/schema"
    checked = 0
    for stem, schema in schemas.items():
        base = fixture_root / stem
        if not base.is_dir():
            findings.append("missing fixture directory tests/fixtures/schema/%s" % stem)
            continue
        for kind in ("valid", "invalid"):
            if not list((base / kind).glob("*.json")):
                findings.append("missing %s fixture for schema %s" % (kind, stem))
        for kind, want_valid in (("valid", True), ("invalid", False)):
            for f in sorted((base / kind).glob("*.json")):
                if not f.is_file():
                    continue
                checked += 1
                try:
                    inst = json.loads(f.read_text(encoding="utf-8"))
                except ValueError as exc:
                    findings.append("%s: invalid JSON: %s" % (f.relative_to(root), exc))
                    continue
                errs = validate(inst, schema)
                if want_valid and errs:
                    findings.append("%s: expected valid, got: %s" % (f.relative_to(root), errs[0]))
                if not want_valid and not errs:
                    findings.append("%s: expected invalid but validated" % f.relative_to(root))
    if "diagnostics" in schemas and (schemas_dir / "diagnostics.json").is_file():
        try:
            reg = json.loads((schemas_dir / "diagnostics.json").read_text(encoding="utf-8"))
        except ValueError as exc:
            findings.append("diagnostics.json: invalid JSON: %s" % exc)
        else:
            for e in validate(reg, {"$ref": "#/$defs/registry"}, schemas["diagnostics"]):
                findings.append("diagnostics.json: " + e)
    if findings:
        return findings
    print("validate-schemas: ok (%d schema file(s), %d fixture(s), %d json file(s))" % (
        len(schemas), checked, len(list(schemas_dir.glob("*.json")))))
    return []


def self_test():
    with tempfile.TemporaryDirectory(prefix="polyorch-schema-") as tmp:
        t = pathlib.Path(tmp)
        (t / "schemas").mkdir()
        schema = {
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": "https://example.invalid/test.schema.json",
            "title": "test",
            "type": "object",
            "required": ["a"],
            "properties": {"a": {"type": "integer", "minimum": 1}},
            "additionalProperties": False,
        }
        (t / "schemas/test.schema.json").write_text(json.dumps(schema), encoding="utf-8")
        vdir = t / "tests/fixtures/schema/test/valid"
        idir = t / "tests/fixtures/schema/test/invalid"
        vdir.mkdir(parents=True)
        idir.mkdir(parents=True)
        (vdir / "ok.json").write_text('{"a": 2}', encoding="utf-8")
        (idir / "bad.json").write_text('{"a": 0}', encoding="utf-8")
        if run(t):
            print("validate-schemas self-test FAIL: clean fixture failed: %s" % run(t))
            return 1
        # invalid fixture that actually validates must turn the validator red
        (idir / "bad.json").write_text('{"a": 2}', encoding="utf-8")
        if not run(t):
            print("validate-schemas self-test FAIL: planted valid-in-invalid not caught")
            return 1
        (idir / "bad.json").write_text('{"a": 2, "extra": true}', encoding="utf-8")
        if run(t):
            print("validate-schemas self-test FAIL: true invalid rejected? %s" % run(t))
            return 1
        # propertyNames + recursive placeholder lint + fail-closed fixtures
        schema2 = {
            "$schema": "https://json-schema.org/draft/2020-12/schema",
            "$id": "https://example.invalid/test.schema.json", "title": "t", "type": "object",
            "properties": {"m": {"type": "object", "propertyNames": {"pattern": "^[a-z]+$"},
                                  "additionalProperties": {"type": "integer"}}},
            "additionalProperties": False,
        }
        (t / "schemas/test.schema.json").write_text(json.dumps(schema2), encoding="utf-8")
        (vdir / "ok.json").write_text('{"m": {"ok": 1}}', encoding="utf-8")
        (idir / "bad.json").write_text('{"m": {"Bad": 1}}', encoding="utf-8")
        if run(t):
            print("validate-schemas self-test FAIL: propertyNames fixture failed: %s" % run(t))
            return 1
        (idir / "bad.json").write_text('{"m": {"ok": "x"}}', encoding="utf-8")
        if run(t):
            print("validate-schemas self-test FAIL: propertyNames negative rejected?")
            return 1
        schema2["$defs"] = {"x": {"type": "object", "properties": {"TODO": {"type": "string"}}}}
        (t / "schemas/test.schema.json").write_text(json.dumps(schema2), encoding="utf-8")
        if not run(t):
            print("validate-schemas self-test FAIL: recursive placeholder not caught")
            return 1
        schema2.pop("$defs")
        (t / "schemas/test.schema.json").write_text(json.dumps(schema2), encoding="utf-8")
        (idir / "bad.json").write_text('{"m": {"Bad": 1}}', encoding="utf-8")
        import shutil
        (idir / "bad.json").write_text('{bad json', encoding="utf-8")
        if not run(t):
            print("validate-schemas self-test FAIL: malformed invalid fixture not caught")
            return 1
        shutil.rmtree(idir)
        if not run(t):
            print("validate-schemas self-test FAIL: missing fixture dir not caught")
            return 1
        # not + if/then support self-test
        (vdir / "ok.json").write_text('{"x": 1}', encoding="utf-8")
        idir.mkdir()
        (idir / "bad.json").write_text('{"x": 1, "y": 2}', encoding="utf-8")
        schema3={"$schema":"https://json-schema.org/draft/2020-12/schema","$id":"x","title":"x","type":"object",
                 "properties":{"x":{"type":"integer"},"y":{"type":"integer"}},"not":{"required":["x","y"]}}
        (t/"schemas/test.schema.json").write_text(json.dumps(schema3))
        if run(t):
            print("validate-schemas self-test FAIL: not constraint broken: %s" % run(t))
            return 1
        (vdir / "ok.json").write_text('{"x": 1, "y": 2}', encoding="utf-8")
        if not run(t):
            print("validate-schemas self-test FAIL: not constraint violation not caught")
            return 1
        print("validate-schemas self-test ok: valid green, invalid/not/propertyNames/placeholder/malformed/fixture red")
        return 0


def main(argv):
    ap = argparse.ArgumentParser()
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return self_test()
    bad = run(ROOT)
    if bad:
        print("validate-schemas: %d finding(s)" % len(bad))
        for b in bad[:80]:
            print("  " + b)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
