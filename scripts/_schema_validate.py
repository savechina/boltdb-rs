#!/usr/bin/env python3
"""Minimal stdlib JSON Schema (draft 2020-12 subset) validator.

The evidence schemas under `verify/evidence/schemas/` use a bounded keyword
subset (type, enum, const, required, properties, additionalProperties, items,
minItems, maxItems, minLength, pattern, minimum, maximum, format: date,
allOf/if/then, $ref). This module validates documents against that subset with
the standard library only, so the evidence contract stays fail-closed on any
host without third-party packages. Unsupported keywords are rejected rather
than silently ignored, so a schema upgrade cannot silently bypass validation.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import Any

SUPPORTED_KEYWORDS = {
    "$schema",
    "$id",
    "title",
    "description",
    "type",
    "enum",
    "const",
    "required",
    "properties",
    "additionalProperties",
    "items",
    "minItems",
    "maxItems",
    "uniqueItems",
    "minLength",
    "pattern",
    "minimum",
    "maximum",
    "format",
    "allOf",
    "if",
    "then",
    "else",
    "not",
    "$ref",
}

TYPES = {
    "object": dict,
    "array": list,
    "string": str,
    "number": (int, float),
    "integer": int,
    "boolean": bool,
    "null": type(None),
}


class SchemaError(Exception):
    pass


class ValidationError(Exception):
    pass


def _type_matches(value: Any, expected: Any) -> bool:
    kinds = expected if isinstance(expected, list) else [expected]
    for kind in kinds:
        if kind not in TYPES:
            raise SchemaError(f"unsupported type {kind!r}")
        python_type = TYPES[kind]
        # bool is a subclass of int: exclude it from the integer/number match.
        if kind in {"number", "integer"} and isinstance(value, bool):
            continue
        if kind == "integer" and isinstance(value, float):
            continue
        if isinstance(value, python_type):
            return True
    return False


def _resolve_ref(ref: str, schema_dir: Path) -> dict[str, Any]:
    if ref.startswith("#/"):
        raise SchemaError(f"unsupported local-pointer $ref: {ref}")
    name = ref.rsplit("/", 1)[-1]
    path = schema_dir / name
    if not path.is_file():
        raise SchemaError(f"$ref target missing: {ref}")
    import json

    return json.loads(path.read_text())


def validate(value: Any, schema: dict[str, Any], label: str, schema_dir: Path) -> None:
    unsupported = set(schema) - SUPPORTED_KEYWORDS
    if unsupported:
        raise SchemaError(f"{label}: unsupported schema keywords {sorted(unsupported)}")

    if "$ref" in schema:
        validate(value, _resolve_ref(schema["$ref"], schema_dir), label, schema_dir)
        return

    if "type" in schema and not _type_matches(value, schema["type"]):
        raise ValidationError(f"{label}: expected type {schema['type']!r}, got {type(value).__name__}")

    if "const" in schema and value != schema["const"]:
        raise ValidationError(f"{label}: expected const {schema['const']!r}, got {value!r}")

    if "enum" in schema and value not in schema["enum"]:
        raise ValidationError(f"{label}: {value!r} not in enum {schema['enum']!r}")

    if isinstance(value, str):
        if "minLength" in schema and len(value) < schema["minLength"]:
            raise ValidationError(f"{label}: shorter than minLength {schema['minLength']}")
        if "pattern" in schema and not re.search(schema["pattern"], value):
            raise ValidationError(f"{label}: {value!r} does not match pattern {schema['pattern']!r}")
        if schema.get("format") == "date" and not re.match(r"^\d{4}-\d{2}-\d{2}$", value):
            raise ValidationError(f"{label}: {value!r} is not an ISO date")

    if isinstance(value, (int, float)) and not isinstance(value, bool):
        if "minimum" in schema and value < schema["minimum"]:
            raise ValidationError(f"{label}: {value} below minimum {schema['minimum']}")
        if "maximum" in schema and value > schema["maximum"]:
            raise ValidationError(f"{label}: {value} above maximum {schema['maximum']}")

    if isinstance(value, list):
        if "minItems" in schema and len(value) < schema["minItems"]:
            raise ValidationError(f"{label}: {len(value)} items below minItems {schema['minItems']}")
        if "maxItems" in schema and len(value) > schema["maxItems"]:
            raise ValidationError(f"{label}: {len(value)} items above maxItems {schema['maxItems']}")
        if schema.get("uniqueItems") and len({repr(item) for item in value}) != len(value):
            raise ValidationError(f"{label}: items are not unique")
        if "items" in schema:
            for index, item in enumerate(value):
                validate(item, schema["items"], f"{label}[{index}]", schema_dir)

    if isinstance(value, dict):
        properties = schema.get("properties", {})
        for required in schema.get("required", []):
            if required not in value:
                raise ValidationError(f"{label}: missing required property {required!r}")
        additional = schema.get("additionalProperties", True)
        if additional is False:
            extra = sorted(set(value) - set(properties))
            if extra:
                raise ValidationError(f"{label}: unexpected properties {extra}")
        for name, subschema in properties.items():
            if name in value:
                validate(value[name], subschema, f"{label}.{name}", schema_dir)

    for clause in schema.get("allOf", []):
        validate(value, clause, f"{label} (allOf)", schema_dir)

    def _condition_holds(condition: dict[str, Any]) -> bool:
        if not isinstance(value, dict):
            return False
        if "not" in condition:
            try:
                validate(value, condition["not"], f"{label} (not)", schema_dir)
            except ValidationError:
                return True
            return False
        probe = condition.get("properties", {})
        for name, subschema in probe.items():
            if name not in value:
                return False
            try:
                validate(value[name], subschema, f"{label}.{name} (if)", schema_dir)
            except ValidationError:
                return False
        return True

    if isinstance(value, dict):
        if "if" in schema:
            branch = "then" if _condition_holds(schema["if"]) else "else"
            if branch in schema:
                validate(value, schema[branch], f"{label} ({branch})", schema_dir)


def validate_file(document_path: Path, schema_path: Path, label: str) -> None:
    import json

    document = json.loads(document_path.read_text())
    schema = json.loads(schema_path.read_text())
    validate(document, schema, label, schema_path.parent)
