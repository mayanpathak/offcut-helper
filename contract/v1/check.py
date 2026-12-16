"""Checks the contract's examples against contract/v1/schema.json.

Needs only Python's standard library: it understands the part of JSON
Schema that schema.json uses, and stops on any keyword it does not know,
so the schema can't quietly outgrow it.

Each file in examples/ is {"def": "<name in $defs>", "value": <payload>}.
A file named *.invalid.json must FAIL; every other file must pass.

Run: python check.py        (from any folder)
     python check.py --answers <folder>
                            checks real answers the helper's tests saved
                            (CONTRACT_ANSWERS=<folder>), each of which must pass.
"""
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
KNOWN = {
    "$ref", "type", "enum", "const", "required", "properties", "items", "prefixItems",
    "minItems", "maxItems", "uniqueItems", "minimum", "exclusiveMinimum", "minLength",
    "maxLength", "pattern", "anyOf", "not", "description", "title",
}
TYPES = {
    "object": lambda v: isinstance(v, dict),
    "array": lambda v: isinstance(v, list),
    "string": lambda v: isinstance(v, str),
    "boolean": lambda v: isinstance(v, bool),
    "null": lambda v: v is None,
    "integer": lambda v: isinstance(v, int) and not isinstance(v, bool),
    "number": lambda v: isinstance(v, (int, float)) and not isinstance(v, bool),
}


def problems(schema, value, root, where="value"):
    unknown = set(schema) - KNOWN
    if unknown:
        raise SystemExit(f"check.py does not know the schema keyword(s) {sorted(unknown)} at {where}")
    out = []
    if "$ref" in schema:
        target = root
        for part in schema["$ref"].lstrip("#/").split("/"):
            target = target[part]
        out += problems(target, value, root, where)
    if "type" in schema:
        kinds = schema["type"] if isinstance(schema["type"], list) else [schema["type"]]
        if not any(TYPES[k](value) for k in kinds):
            return out + [f"{where}: not of type {kinds}"]
    if "enum" in schema and value not in schema["enum"]:
        out.append(f"{where}: {value!r} is not one of the allowed values")
    if "const" in schema and value != schema["const"]:
        out.append(f"{where}: must be {schema['const']!r}")
    if isinstance(value, (int, float)) and not isinstance(value, bool):
        if "minimum" in schema and value < schema["minimum"]:
            out.append(f"{where}: below {schema['minimum']}")
        if "exclusiveMinimum" in schema and value <= schema["exclusiveMinimum"]:
            out.append(f"{where}: not above {schema['exclusiveMinimum']}")
    if isinstance(value, str):
        if "minLength" in schema and len(value) < schema["minLength"]:
            out.append(f"{where}: too short")
        if "maxLength" in schema and len(value) > schema["maxLength"]:
            out.append(f"{where}: too long")
        if "pattern" in schema and not re.search(schema["pattern"], value):
            out.append(f"{where}: does not match {schema['pattern']}")
    if isinstance(value, dict):
        for name in schema.get("required", []):
            if name not in value:
                out.append(f"{where}: '{name}' is missing")
        for name, sub in schema.get("properties", {}).items():
            if name in value:
                out += problems(sub, value[name], root, f"{where}.{name}")
    if isinstance(value, list):
        if "minItems" in schema and len(value) < schema["minItems"]:
            out.append(f"{where}: too few items")
        if "maxItems" in schema and len(value) > schema["maxItems"]:
            out.append(f"{where}: too many items")
        if schema.get("uniqueItems") and len({json.dumps(v, sort_keys=True) for v in value}) != len(value):
            out.append(f"{where}: items repeat")
        prefix = schema.get("prefixItems", [])
        for i, item in enumerate(value):
            if i < len(prefix):
                out += problems(prefix[i], item, root, f"{where}[{i}]")
            elif "items" in schema:
                out += problems(schema["items"], item, root, f"{where}[{i}]")
    if "anyOf" in schema and all(problems(sub, value, root, where) for sub in schema["anyOf"]):
        out.append(f"{where}: fits none of the allowed shapes")
    if "not" in schema and not problems(schema["not"], value, root, where):
        out.append(f"{where}: fits a shape that is not allowed")
    return out


def answers(root, folder):
    names = sorted(n for n in os.listdir(folder) if n.endswith(".json"))
    bad = 0
    for name in names:
        with open(os.path.join(folder, name), encoding="utf-8") as fh:
            answer = json.load(fh)
        found = problems(root["$defs"][answer["def"]], answer["value"], root)
        if found:
            bad += 1
            print("FAIL " + name)
            for line in found:
                print("       " + line)
    print(f"{len(names) - bad} of {len(names)} saved answers fit the contract")
    sys.exit(1 if bad or not names else 0)


def main():
    with open(os.path.join(HERE, "schema.json"), encoding="utf-8") as fh:
        root = json.load(fh)
    if len(sys.argv) == 3 and sys.argv[1] == "--answers":
        answers(root, sys.argv[2])
        return
    folder = os.path.join(HERE, "examples")
    bad = 0
    names = sorted(os.listdir(folder))
    for name in names:
        with open(os.path.join(folder, name), encoding="utf-8") as fh:
            example = json.load(fh)
        found = problems(root["$defs"][example["def"]], example["value"], root)
        must_fail = name.endswith(".invalid.json")
        ok = bool(found) if must_fail else not found
        bad += not ok
        print(("ok   " if ok else "FAIL ") + name + ("  (refused, as it must be)" if must_fail and ok else ""))
        if not ok:
            for line in found or ["it passed, but it must be refused"]:
                print("       " + line)
    print(f"{len(names) - bad} of {len(names)} examples behave as the contract says")
    sys.exit(1 if bad else 0)


main()
