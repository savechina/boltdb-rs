#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

python3 - "$@" <<'PY'
from __future__ import annotations

import bisect
import re
import sys
from dataclasses import dataclass
from pathlib import Path
from typing import Optional


EXCLUDED_FILES = {"src/testing.rs", "src/formal_pin.rs"}


@dataclass
class Tok:
    kind: str
    text: str
    value: Optional[str]
    line: int


@dataclass
class RequiredItem:
    path: str
    line: int
    kind: str
    name: str
    documented: bool
    order: int


def line_lookup(source: str):
    newlines = [index for index, char in enumerate(source) if char == "\n"]

    def line_at(position: int) -> int:
        return bisect.bisect_right(newlines, position) + 1

    return line_at


def decode_rust_string(raw: str) -> str:
    """Decode enough of a Rust string literal to test whether doc text is non-empty."""
    if raw.startswith(("b\"", "c\"")):
        raw = raw[1:]
    if raw.startswith("r"):
        start = 1
        while start < len(raw) and raw[start] == "#":
            start += 1
        if start < len(raw) and raw[start] == '"':
            terminator = '"' + "#" * (start - 1)
            body = raw[start + 1 : -len(terminator)] if raw.endswith(terminator) else raw[start + 1 :]
            return body
    if raw.startswith('"') and raw.endswith('"'):
        raw = raw[1:-1]
    result = []
    index = 0
    while index < len(raw):
        char = raw[index]
        if char != "\\":
            result.append(char)
            index += 1
            continue
        index += 1
        if index >= len(raw):
            break
        escaped = raw[index]
        index += 1
        simple = {
            "\\": "\\",
            '"': '"',
            "'": "'",
            "n": "\n",
            "r": "\r",
            "t": "\t",
            "0": "\0",
        }
        if escaped in simple:
            result.append(simple[escaped])
        elif escaped == "x" and index + 2 <= len(raw):
            try:
                result.append(chr(int(raw[index : index + 2], 16)))
            except ValueError:
                result.append("x")
            index += 2
        elif escaped == "u" and index < len(raw) and raw[index] == "{":
            end = raw.find("}", index + 1)
            if end != -1:
                try:
                    result.append(chr(int(raw[index + 1 : end], 16)))
                except (ValueError, OverflowError):
                    result.append("u")
                index = end + 1
            else:
                result.append("u")
        elif escaped == "\n":
            while index < len(raw) and raw[index] in " \t\r\n":
                index += 1
        elif escaped in " \t\r":
            while index < len(raw) and raw[index] in " \t\r\n":
                index += 1
        else:
            result.append(escaped)
    return "".join(result)


def scan_normal_string(source: str, start: int, quote: int) -> tuple[int, str]:
    index = quote + 1
    while index < len(source):
        char = source[index]
        if char == "\\":
            index += 2
            continue
        if char == '"':
            end = index + 1
            return end, decode_rust_string(source[start:end])
        index += 1
    return len(source), decode_rust_string(source[start:])


def scan_raw_string(source: str, start: int, prefix_len: int, hashes_from: int) -> Optional[tuple[int, str]]:
    index = hashes_from
    hashes = 0
    while index < len(source) and source[index] == "#":
        hashes += 1
        index += 1
    if index >= len(source) or source[index] != '"':
        return None
    index += 1
    terminator = '"' + "#" * hashes
    end = source.find(terminator, index)
    if end == -1:
        return len(source), decode_rust_string(source[start:])
    end += len(terminator)
    return end, decode_rust_string(source[start:end])


def tokenize(source: str) -> list[Tok]:
    line_at = line_lookup(source)
    tokens: list[Tok] = []
    length = len(source)
    index = 0

    def push(kind: str, start: int, end: int, value: Optional[str] = None) -> None:
        tokens.append(Tok(kind, source[start:end], value, line_at(start)))

    while index < length:
        char = source[index]

        if char.isspace():
            index += 1
            continue

        if source.startswith("//", index):
            end = source.find("\n", index)
            if end == -1:
                end = length
            raw = source[index:end]
            if raw.startswith("///") and not raw.startswith("////"):
                content = raw[3:]
                if content.startswith(" "):
                    content = content[1:]
                push("outer_doc", index, end, content)
            elif raw.startswith("//!"):
                content = raw[3:]
                if content.startswith(" "):
                    content = content[1:]
                push("inner_doc", index, end, content)
            index = end
            continue

        if source.startswith("/*", index):
            is_outer_doc = source.startswith("/**", index) and not source.startswith("/***", index)
            is_inner_doc = source.startswith("/*!", index)
            content_start = index + 3 if (is_outer_doc or is_inner_doc) else index + 2
            depth = 1
            cursor = index + 2
            while cursor < length and depth:
                if source.startswith("/*", cursor):
                    depth += 1
                    cursor += 2
                elif source.startswith("*/", cursor):
                    depth -= 1
                    cursor += 2
                else:
                    cursor += 1
            end = cursor
            if is_outer_doc:
                content_end = max(content_start, end - 2)
                content = source[content_start:content_end]
                cleaned_lines = []
                for line in content.splitlines():
                    stripped = line.strip()
                    if stripped.startswith("*"):
                        stripped = stripped[1:].strip()
                    cleaned_lines.append(stripped)
                push("outer_doc", index, end, "\n".join(cleaned_lines))
            elif is_inner_doc:
                content_end = max(content_start, end - 2)
                push("inner_doc", index, end, source[content_start:content_end])
            index = end
            continue

        # Raw and prefixed string literals.
        if char in "rbc":
            if source.startswith("br", index) or source.startswith("cr", index):
                raw = scan_raw_string(source, index, 2, index + 2)
                if raw is not None:
                    end, value = raw
                    push("string", index, end, value)
                    index = end
                    continue
            if char == "r":
                raw = scan_raw_string(source, index, 1, index + 1)
                if raw is not None:
                    end, value = raw
                    push("string", index, end, value)
                    index = end
                    continue
            if index + 1 < length and source[index + 1] == '"':
                if char in "bc":
                    end, value = scan_normal_string(source, index, index + 1)
                    push("string", index, end, value)
                    index = end
                    continue

        if char == '"':
            end, value = scan_normal_string(source, index, index)
            push("string", index, end, value)
            index = end
            continue

        if char == "'":
            # Character literal if there is a closing quote; otherwise a lifetime token.
            cursor = index + 1
            if cursor < length and source[cursor] == "\\":
                cursor += 1
                if cursor < length:
                    cursor += 1
                while cursor < length:
                    if source[cursor] == "\\":
                        cursor += 2
                        continue
                    if source[cursor] == "'":
                        cursor += 1
                        break
                    cursor += 1
                push("char", index, cursor)
                index = cursor
                continue
            if cursor + 1 < length and source[cursor + 1] == "'":
                push("char", index, index + 3)
                index += 3
                continue
            cursor = index + 1
            while cursor < length and (source[cursor].isalnum() or source[cursor] == "_"):
                cursor += 1
            push("lifetime", index, cursor)
            index = cursor
            continue

        if char.isalpha() or char == "_":
            cursor = index + 1
            while cursor < length and (source[cursor].isalnum() or source[cursor] == "_"):
                cursor += 1
            push("ident", index, cursor)
            index = cursor
            continue

        if char.isdigit():
            cursor = index + 1
            while cursor < length and (source[cursor].isalnum() or source[cursor] == "_"):
                cursor += 1
            push("number", index, cursor)
            index = cursor
            continue

        if char == "-" and index + 1 < length and source[index + 1] == ">":
            push("punct", index, index + 2)
            index += 2
            continue

        push("punct", index, index + 1)
        index += 1

    return tokens


def has_doc_text(text: Optional[str]) -> bool:
    return text is not None and text.strip() != ""


class RustDocScanner:
    def __init__(
        self,
        root: Path,
        exported_names: set[str],
        public_module_files: set[str],
        module_inner_docs: dict[str, bool],
    ):
        self.root = root
        self.exported_names = exported_names
        self.public_module_files = public_module_files
        self.module_inner_docs = module_inner_docs
        self.required: list[RequiredItem] = []
        self.order = 0
        self.path = ""
        self.files_scanned = 0
        # Visibility stack of enclosing module scopes. The crate root (src/lib.rs)
        # is public by definition; nested scopes push whether they are on the
        # public module surface (T410/FR-063).
        self.module_public: list[bool] = [False]
        # Public types declared in the current file while on the public module
        # surface; their impl blocks carry required public methods.
        self.public_types: set[str] = set()

    def in_public_module(self) -> bool:
        return self.module_public[-1]

    def is_exported_member(self, visibility: str, name: str) -> bool:
        """Whether a declaration is a required exported public API member.

        An item is exported when it is re-exported by `src/lib.rs` (matched by
        name from any module, as `tests/api_surface.rs` does) or when it is
        `pub` inside a public-module surface (`pub mod` chain, re-exported
        `pub mod` such as `open_flags`, or the crate root).
        """
        if visibility == "public" and self.in_public_module():
            return True
        return name in self.exported_names

    def record(self, line: int, kind: str, name: str, documented: bool) -> None:
        self.required.append(
            RequiredItem(self.path, line, kind, name, documented, self.order)
        )
        self.order += 1

    @staticmethod
    def match(tokens: list[Tok], index: int, end: int, opening: str, closing: str) -> int:
        depth = 0
        cursor = index
        while cursor < end:
            text = tokens[cursor].text
            if text == opening:
                depth += 1
            elif text == closing:
                depth -= 1
                if depth == 0:
                    return cursor
            cursor += 1
        return end - 1

    @staticmethod
    def skip_balanced(tokens: list[Tok], index: int, end: int, opening: str, closing: str) -> int:
        closing_index = RustDocScanner.match(tokens, index, end, opening, closing)
        return min(closing_index + 1, end)

    @staticmethod
    def skip_generics(tokens: list[Tok], index: int, end: int) -> int:
        if index >= end or tokens[index].text != "<":
            return index
        depth = 0
        cursor = index
        while cursor < end:
            text = tokens[cursor].text
            if text == "<":
                depth += 1
            elif text == ">":
                depth -= 1
                if depth == 0:
                    return cursor + 1
            cursor += 1
        return end

    def parse_visibility(self, tokens: list[Tok], index: int, end: int) -> tuple[int, str]:
        if index >= end or tokens[index].kind != "ident" or tokens[index].text != "pub":
            return index, "private"
        index += 1
        if index < end and tokens[index].text == "(":
            closing = self.match(tokens, index, end, "(", ")")
            return min(closing + 1, end), "restricted"
        return index, "public"

    @staticmethod
    def attribute_info(tokens: list[Tok]) -> tuple[bool, bool]:
        """Return (is_cfg_test, has_nonempty_doc_attribute)."""
        if len(tokens) == 4:
            if (
                tokens[0].kind == "ident"
                and tokens[0].text == "cfg"
                and tokens[1].text == "("
                and tokens[2].kind == "ident"
                and tokens[2].text == "test"
                and tokens[3].text == ")"
            ):
                return True, False
        if (
            len(tokens) == 3
            and tokens[0].kind == "ident"
            and tokens[0].text == "doc"
            and tokens[1].text == "="
            and tokens[2].kind == "string"
        ):
            return False, has_doc_text(tokens[2].value)
        return False, False

    def parse_prefix(self, tokens: list[Tok], index: int, end: int) -> tuple[int, bool, bool]:
        documented = False
        cfg_test = False
        while index < end:
            token = tokens[index]
            if token.kind == "outer_doc":
                if has_doc_text(token.value):
                    documented = True
                index += 1
                continue
            if token.text != "#" or index + 1 >= end:
                break
            if tokens[index + 1].text == "[":
                closing = self.match(tokens, index + 1, end, "[", "]")
                is_cfg_test, has_doc = self.attribute_info(tokens[index + 2 : closing])
                cfg_test = cfg_test or is_cfg_test
                documented = documented or has_doc
                index = min(closing + 1, end)
                continue
            if (
                tokens[index + 1].text == "!"
                and index + 2 < end
                and tokens[index + 2].text == "["
            ):
                closing = self.match(tokens, index + 2, end, "[", "]")
                index = min(closing + 1, end)
                continue
            break
        return index, documented, cfg_test

    @staticmethod
    def skip_to_top_level_delimiter(
        tokens: list[Tok],
        index: int,
        end: int,
        delimiters: set[str],
    ) -> tuple[int, int]:
        """Skip tokens until one of delimiters at bracket depth zero.

        Returns (delimiter_index_or_end, depth_after_skipping_before_delimiter).
        """
        depth = 0
        cursor = index
        while cursor < end:
            text = tokens[cursor].text
            if text in delimiters and depth == 0:
                return cursor, depth
            if text in "([{<":
                depth += 1
            elif text in ")]}>":
                if depth > 0:
                    depth -= 1
            cursor += 1
        return end, depth

    def scan_module(self, tokens: list[Tok], start: int, end: int) -> None:
        index = start
        while index < end:
            if tokens[index].text == ";":
                index += 1
                continue
            index, documented, cfg_test = self.parse_prefix(tokens, index, end)
            if index >= end:
                break
            index, visibility = self.parse_visibility(tokens, index, end)
            if index >= end:
                break

            # Macro invocation at module scope.
            if (
                tokens[index].kind == "ident"
                and index + 1 < end
                and tokens[index + 1].text == "!"
            ):
                macro_name = tokens[index].text
                if macro_name == "macro_rules":
                    brace = index + 2
                    while brace < end and tokens[brace].text not in "{([":
                        brace += 1
                    if brace < end:
                        index = self.skip_balanced(
                            tokens, brace, end, tokens[brace].text, {"{": "}", "(": ")", "[": "]"}[tokens[brace].text]
                        )
                    else:
                        index = end
                    continue
                delimiter = index + 2
                if delimiter < end and tokens[delimiter].text in "{([":
                    close = {"{": "}", "(": ")", "[": "]"}[tokens[delimiter].text]
                    if macro_name == "bitflags" and tokens[delimiter].text == "{":
                        closing = self.match(tokens, delimiter, end, "{", "}")
                        self.scan_module(tokens, delimiter + 1, closing)
                        index = closing + 1
                    else:
                        index = self.skip_balanced(tokens, delimiter, end, tokens[delimiter].text, close)
                    continue
                index += 1
                continue

            if tokens[index].kind != "ident":
                index += 1
                continue

            keyword = tokens[index].text

            if keyword == "mod":
                if index + 1 >= end:
                    index = end
                    continue
                mod_index = index
                index += 1
                name = None
                if tokens[index].kind == "ident":
                    name = tokens[index].text
                    index += 1
                while index < end and tokens[index].text not in "{;":
                    index += 1
                is_surface = (
                    name is not None
                    and not cfg_test
                    and visibility == "public"
                    and (self.in_public_module() or name in self.exported_names)
                )
                if is_surface:
                    module_documented = documented
                    if not module_documented and index < end and tokens[index].text == ";":
                        module_documented = self.file_module_has_inner_doc(name)
                    elif (
                        not module_documented
                        and index < end
                        and tokens[index].text == "{"
                    ):
                        closing = self.match(tokens, index, end, "{", "}")
                        module_documented = self.body_has_inner_doc(tokens, index + 1, closing)
                    self.record(
                        keyword_line(tokens, mod_index), "module", name, module_documented
                    )
                if index < end and tokens[index].text == "{":
                    closing = self.match(tokens, index, end, "{", "}")
                    if not cfg_test:
                        self.module_public.append(is_surface)
                        self.scan_module(tokens, index + 1, closing)
                        self.module_public.pop()
                    index = closing + 1
                else:
                    index = min(index + 1, end)
                continue

            if keyword in {"use", "extern"}:
                delimiter_index, _ = self.skip_to_top_level_delimiter(tokens, index + 1, end, {";", "{"})
                if delimiter_index < end and tokens[delimiter_index].text == "{":
                    index = self.skip_balanced(tokens, delimiter_index, end, "{", "}")
                else:
                    index = min(delimiter_index + 1, end)
                continue

            if keyword == "struct":
                index = self.scan_struct(tokens, index, end, documented, cfg_test, visibility)
                continue

            if keyword == "enum":
                index = self.scan_enum(tokens, index, end, documented, cfg_test, visibility)
                continue

            if keyword == "trait":
                index = self.scan_trait(tokens, index, end, documented, cfg_test, visibility)
                continue

            if keyword == "impl":
                index = self.scan_impl(tokens, index, end, documented, cfg_test)
                continue

            if keyword == "fn":
                index = self.scan_function(
                    tokens, index, end, documented, cfg_test, visibility, module_scope=True
                )
                continue

            if keyword == "const":
                if index + 1 < end and tokens[index + 1].text == "fn":
                    index = self.scan_function(
                        tokens, index + 1, end, documented, cfg_test, visibility, module_scope=True
                    )
                    continue
                if index + 1 < end and tokens[index + 1].kind == "ident":
                    name_token = tokens[index + 1]
                    if (
                        not cfg_test
                        and visibility == "public"
                        and self.is_exported_member(visibility, name_token.text)
                    ):
                        self.record(keyword_line(tokens, index), "constant", name_token.text, documented)
                delimiter_index, _ = self.skip_to_top_level_delimiter(tokens, index + 1, end, {";"})
                index = min(delimiter_index + 1, end)
                continue

            if keyword == "static":
                if index + 1 < end and tokens[index + 1].kind == "ident":
                    name_token = tokens[index + 1]
                    if (
                        not cfg_test
                        and visibility == "public"
                        and self.is_exported_member(visibility, name_token.text)
                    ):
                        self.record(keyword_line(tokens, index), "static", name_token.text, documented)
                delimiter_index, _ = self.skip_to_top_level_delimiter(tokens, index + 1, end, {";"})
                index = min(delimiter_index + 1, end)
                continue

            if keyword == "type":
                if index + 1 < end and tokens[index + 1].kind == "ident":
                    name_token = tokens[index + 1]
                    if (
                        not cfg_test
                        and visibility == "public"
                        and self.is_exported_member(visibility, name_token.text)
                    ):
                        self.record(keyword_line(tokens, index), "type alias", name_token.text, documented)
                delimiter_index, _ = self.skip_to_top_level_delimiter(tokens, index + 1, end, {";"})
                index = min(delimiter_index + 1, end)
                continue

            if keyword == "macro_rules":
                brace = index + 1
                while brace < end and tokens[brace].text not in "{([":
                    brace += 1
                if brace < end:
                    close = {"{": "}", "(": ")", "[": "]"}[tokens[brace].text]
                    index = self.skip_balanced(tokens, brace, end, tokens[brace].text, close)
                else:
                    index = end
                continue

            # Unknown item/macro prefix: consume one token and continue.
            index += 1

    def scan_struct(
        self,
        tokens: list[Tok],
        keyword_index: int,
        end: int,
        documented: bool,
        cfg_test: bool,
        visibility: str,
    ) -> int:
        cursor = keyword_index + 1
        if cursor >= end or tokens[cursor].kind != "ident":
            return min(keyword_index + 1, end)
        name = tokens[cursor].text
        if not cfg_test:
            if visibility == "public" and self.in_public_module():
                self.public_types.add(name)
            self.record(keyword_line(tokens, keyword_index), "struct", name, documented)
        cursor += 1
        if cursor < end and tokens[cursor].text == "<":
            cursor = self.skip_generics(tokens, cursor, end)
        if cursor < end and tokens[cursor].text == "where":
            while cursor < end and tokens[cursor].text not in "{;":
                cursor += 1
        if cursor < end and tokens[cursor].text == "(":
            closing = self.match(tokens, cursor, end, "(", ")")
            if not cfg_test:
                self.scan_tuple_fields(tokens, cursor + 1, closing)
            cursor = closing + 1
            while cursor < end and tokens[cursor].text not in "{;":
                cursor += 1
            if cursor < end and tokens[cursor].text == "{":
                closing = self.match(tokens, cursor, end, "{", "}")
                cursor = closing + 1
            elif cursor < end and tokens[cursor].text == ";":
                cursor += 1
            return min(cursor, end)
        if cursor < end and tokens[cursor].text == ";":
            return cursor + 1
        if cursor < end and tokens[cursor].text == "{":
            closing = self.match(tokens, cursor, end, "{", "}")
            if not cfg_test:
                self.scan_named_fields(tokens, cursor + 1, closing)
            return closing + 1
        return min(cursor + 1, end)

    def scan_named_fields(self, tokens: list[Tok], start: int, end: int) -> None:
        index = start
        while index < end:
            index, documented, cfg_test = self.parse_prefix(tokens, index, end)
            if index >= end:
                break
            if tokens[index].text in {";", ","}:
                index += 1
                continue
            index, _ = self.parse_visibility(tokens, index, end)
            if index >= end:
                break
            if (
                tokens[index].kind == "ident"
                and index + 1 < end
                and tokens[index + 1].text == ":"
            ):
                name_token = tokens[index]
                if not cfg_test:
                    self.record(name_token.line, "field", name_token.text, documented)
                delimiter, _ = self.skip_to_top_level_delimiter(tokens, index + 2, end, {",", "}"})
                index = min(delimiter + 1, end)
            else:
                delimiter, _ = self.skip_to_top_level_delimiter(tokens, index, end, {";", ","})
                index = min(delimiter + 1, end)

    def scan_tuple_fields(self, tokens: list[Tok], start: int, end: int) -> None:
        index = start
        field_index = 0
        while index < end:
            index, documented, cfg_test = self.parse_prefix(tokens, index, end)
            if index >= end:
                break
            if tokens[index].text == ",":
                index += 1
                continue
            index, _ = self.parse_visibility(tokens, index, end)
            if index >= end:
                break
            if tokens[index].text == ",":
                index += 1
                continue
            if not cfg_test:
                self.record(tokens[index].line, "field", str(field_index), documented)
            field_index += 1
            delimiter, _ = self.skip_to_top_level_delimiter(tokens, index, end, {","})
            index = min(delimiter + 1, end)

    def scan_enum(
        self,
        tokens: list[Tok],
        keyword_index: int,
        end: int,
        documented: bool,
        cfg_test: bool,
        visibility: str,
    ) -> int:
        cursor = keyword_index + 1
        if cursor >= end or tokens[cursor].kind != "ident":
            return min(keyword_index + 1, end)
        name = tokens[cursor].text
        is_exported = (not cfg_test) and visibility == "public" and self.is_exported_member(
            visibility, name
        )
        if is_exported:
            if self.in_public_module():
                self.public_types.add(name)
            self.record(keyword_line(tokens, keyword_index), "enum", name, documented)
        cursor += 1
        if cursor < end and tokens[cursor].text == "<":
            cursor = self.skip_generics(tokens, cursor, end)
        while cursor < end and tokens[cursor].text != "{":
            if tokens[cursor].text == ";":
                return cursor + 1
            cursor += 1
        if cursor >= end:
            return end
        closing = self.match(tokens, cursor, end, "{", "}")
        if is_exported:
            self.scan_variants(tokens, cursor + 1, closing)
        return closing + 1

    def scan_variants(self, tokens: list[Tok], start: int, end: int) -> None:
        index = start
        while index < end:
            index, documented, cfg_test = self.parse_prefix(tokens, index, end)
            if index >= end:
                break
            if tokens[index].text == ",":
                index += 1
                continue
            if tokens[index].kind != "ident":
                delimiter, _ = self.skip_to_top_level_delimiter(tokens, index, end, {","})
                index = min(delimiter + 1, end)
                continue
            name_token = tokens[index]
            if not cfg_test:
                self.record(name_token.line, "variant", name_token.text, documented)
            delimiter, _ = self.skip_to_top_level_delimiter(tokens, index + 1, end, {","})
            index = min(delimiter + 1, end)

    def scan_trait(
        self,
        tokens: list[Tok],
        keyword_index: int,
        end: int,
        documented: bool,
        cfg_test: bool,
        visibility: str,
    ) -> int:
        cursor = keyword_index + 1
        if cursor >= end or tokens[cursor].kind != "ident":
            return min(keyword_index + 1, end)
        name = tokens[cursor].text
        is_exported = (not cfg_test) and visibility == "public" and self.is_exported_member(
            visibility, name
        )
        if is_exported:
            if self.in_public_module():
                self.public_types.add(name)
            self.record(keyword_line(tokens, keyword_index), "trait", name, documented)
        cursor += 1
        while cursor < end and tokens[cursor].text not in "{;":
            cursor += 1
        if cursor >= end:
            return end
        if tokens[cursor].text == ";":
            return cursor + 1
        closing = self.match(tokens, cursor, end, "{", "}")
        if is_exported:
            self.scan_trait_members(tokens, cursor + 1, closing)
        return closing + 1

    def scan_trait_members(self, tokens: list[Tok], start: int, end: int) -> None:
        index = start
        while index < end:
            index, documented, cfg_test = self.parse_prefix(tokens, index, end)
            if index >= end:
                break
            if tokens[index].kind == "ident" and tokens[index].text == "fn":
                cursor = index + 1
                if cursor < end and tokens[cursor].kind == "ident":
                    if not cfg_test:
                        self.record(tokens[cursor].line, "method", tokens[cursor].text, documented)
                index = self.skip_function_tail(tokens, index, end)
                continue
            delimiter, _ = self.skip_to_top_level_delimiter(tokens, index, end, {";", ","})
            index = min(delimiter + 1, end)

    @staticmethod
    def skip_function_tail(tokens: list[Tok], fn_index: int, end: int) -> int:
        cursor = fn_index + 1
        while cursor < end:
            text = tokens[cursor].text
            if text == ";":
                return cursor + 1
            if text == "{":
                closing = RustDocScanner.match(tokens, cursor, end, "{", "}")
                return min(closing + 1, end)
            cursor += 1
        return end

    def scan_function(
        self,
        tokens: list[Tok],
        fn_index: int,
        end: int,
        documented: bool,
        cfg_test: bool,
        visibility: str,
        module_scope: bool,
    ) -> int:
        cursor = fn_index + 1
        if cursor < end and tokens[cursor].kind == "ident":
            name = tokens[cursor].text
            if (
                not cfg_test
                and visibility == "public"
                and self.is_exported_member(visibility, name)
            ):
                self.record(tokens[cursor].line, "function", name, documented)
        return self.skip_function_tail(tokens, fn_index, end)

    def scan_impl(
        self,
        tokens: list[Tok],
        keyword_index: int,
        end: int,
        documented: bool,
        cfg_test: bool,
    ) -> int:
        cursor = keyword_index + 1
        if cursor < end and tokens[cursor].text == "<":
            cursor = self.skip_generics(tokens, cursor, end)
        header_start = cursor
        header_end = cursor
        while header_end < end and tokens[header_end].text != "{":
            header_end += 1
        if header_end >= end:
            return end
        header = tokens[header_start:header_end]
        is_trait_impl = any(token.kind == "ident" and token.text == "for" for token in header)
        target = None
        if not is_trait_impl:
            for token in header:
                if token.kind == "ident" and token.text not in {"where", "mut", "const"}:
                    target = token.text
                    break
        closing = self.match(tokens, header_end, end, "{", "}")
        impl_target_exported = target is not None and (
            target in self.exported_names
            or (self.in_public_module() and target in self.public_types)
        )
        if not is_trait_impl and not cfg_test and impl_target_exported:
            self.scan_impl_members(tokens, header_end + 1, closing)
        return closing + 1

    def scan_impl_members(self, tokens: list[Tok], start: int, end: int) -> None:
        index = start
        while index < end:
            index, documented, cfg_test = self.parse_prefix(tokens, index, end)
            if index >= end:
                break
            if tokens[index].text in {";", ","}:
                index += 1
                continue
            index, visibility = self.parse_visibility(tokens, index, end)
            if index >= end:
                break
            modifier_cursor = index
            while (
                modifier_cursor < end
                and tokens[modifier_cursor].kind == "ident"
                and tokens[modifier_cursor].text in {"const", "async", "unsafe"}
            ):
                modifier_cursor += 1
            if (
                modifier_cursor < end
                and tokens[modifier_cursor].kind == "ident"
                and tokens[modifier_cursor].text == "fn"
            ):
                cursor = modifier_cursor + 1
                if cursor < end and tokens[cursor].kind == "ident":
                    if not cfg_test and visibility == "public":
                        self.record(tokens[cursor].line, "method", tokens[cursor].text, documented)
                index = self.skip_function_tail(tokens, modifier_cursor, end)
                continue
            if (
                index < end
                and tokens[index].kind == "ident"
                and tokens[index].text in {"const", "type", "static"}
            ):
                delimiter_index, _ = self.skip_to_top_level_delimiter(tokens, index + 1, end, {";"})
                index = min(delimiter_index + 1, end)
                continue
            index += 1

    def body_has_inner_doc(self, tokens: list[Tok], start: int, end: int) -> bool:
        for token in tokens[start:end]:
            if token.kind == "inner_doc":
                return has_doc_text(token.value)
            if token.kind not in {"punct"} or token.text not in {"#", "("}:
                return False
        return False

    def file_module_has_inner_doc(self, name: str) -> bool:
        base = Path(self.path).parent
        for candidate in (base / f"{name}.rs", base / name / "mod.rs"):
            relative = candidate.as_posix()
            if relative in self.module_inner_docs:
                return self.module_inner_docs[relative]
        return False

    def scan_file(self, path: Path) -> None:
        relative = path.relative_to(self.root).as_posix()
        if relative in EXCLUDED_FILES:
            return
        self.path = relative
        self.files_scanned += 1
        self.public_types = set()
        self.module_public = [relative in self.public_module_files]
        source = path.read_text(encoding="utf-8")
        tokens = tokenize(source)
        self.scan_module(tokens, 0, len(tokens))


def keyword_line(tokens: list[Tok], index: int) -> int:
    return tokens[index].line


PARSE_CLI_USAGE = """usage: scripts/check-doc-comments.sh [--root <dir>]

audit doc comments on required production items

options:
  --root <dir>    repository root to scan (default: current directory)
  -h, --help      show this help and exit
"""


def parse_cli(argv: list[str]) -> Path:
    root = Path.cwd()
    index = 0
    while index < len(argv):
        arg = argv[index]
        if arg in ("-h", "--help"):
            print(PARSE_CLI_USAGE, end="")
            raise SystemExit(0)
        if arg == "--root":
            if index + 1 >= len(argv):
                print("check-doc-comments: --root requires a path", file=sys.stderr)
                raise SystemExit(2)
            root = Path(argv[index + 1]).resolve()
            index += 2
            continue
        if arg.startswith("--root="):
            root = Path(arg.split("=", 1)[1]).resolve()
            index += 1
            continue
        print(f"check-doc-comments: error: unknown argument: {arg}", file=sys.stderr)
        print("run with --help for usage", file=sys.stderr)
        raise SystemExit(2)
    return root


def exported_names(root: Path) -> set[str]:
    lib = root / "src" / "lib.rs"
    if not lib.is_file():
        return set()
    source = lib.read_text(encoding="utf-8")
    names: set[str] = set()
    for match in re.finditer(r"\bpub\s+use\s+([^;]+);", source):
        expression = match.group(1).strip()
        if "{" in expression and "}" in expression:
            inner = expression[expression.find("{") + 1 : expression.rfind("}")]
            pieces = inner.split(",")
        else:
            pieces = [expression]
        for piece in pieces:
            piece = piece.strip()
            if not piece:
                continue
            if " as " in piece:
                piece = piece.split(" as ", 1)[1].strip()
            name = piece.split("::")[-1].strip()
            if name and name != "*":
                names.add(name)
    return names


def public_module_files(root: Path) -> set[str]:
    """Resolve `pub mod NAME;` declarations into module-file paths.

    Only the crate root (`src/lib.rs`) is walked: every current public module
    (`surgery`) is declared there. Resolution mirrors the Rust module rules:
    `src/NAME.rs` first, then `src/NAME/mod.rs`. `src/lib.rs` itself is always
    on the public surface.
    """
    files = {"src/lib.rs"}
    pending = ["src/lib.rs"]
    seen: set[str] = set()
    while pending:
        current = pending.pop()
        if current in seen:
            continue
        seen.add(current)
        path = root / current
        if not path.is_file():
            continue
        for match in re.finditer(
            r"(?m)^\s*pub\s+mod\s+([A-Za-z_][A-Za-z0-9_]*)\s*;",
            path.read_text(encoding="utf-8"),
        ):
            name = match.group(1)
            base = Path(current).parent
            for candidate in (base / f"{name}.rs", base / name / "mod.rs"):
                relative = candidate.as_posix()
                if relative not in files:
                    files.add(relative)
                    pending.append(relative)
    return files


def module_inner_docs(root: Path) -> dict[str, bool]:
    """Whether each production file opens with a non-empty inner doc (`//!`)."""
    docs: dict[str, bool] = {}
    src = root / "src"
    if not src.is_dir():
        return docs
    for path in sorted(src.rglob("*.rs")):
        relative = path.relative_to(root).as_posix()
        tokens = tokenize(path.read_text(encoding="utf-8"))
        docs[relative] = bool(tokens) and tokens[0].kind == "inner_doc" and has_doc_text(
            tokens[0].value
        )
    return docs


def main() -> int:
    root = parse_cli(sys.argv[1:])
    src = root / "src"
    if not src.is_dir():
        print(f"check-doc-comments: missing source root: {src}", file=sys.stderr)
        return 1
    exports = exported_names(root)
    scanner = RustDocScanner(
        root,
        exports,
        public_module_files(root),
        module_inner_docs(root),
    )
    for path in sorted(src.rglob("*.rs")):
        scanner.scan_file(path)
    missing = [item for item in scanner.required if not item.documented]
    missing.sort(key=lambda item: (item.path, item.line, item.order))
    if missing:
        for item in missing:
            print(
                f"{item.path}:{item.line}: missing documentation for {item.kind} {item.name}",
                file=sys.stderr,
            )
        print(
            f"documentation comment violations: {len(missing)} missing "
            f"out of {len(scanner.required)} required item(s) in {scanner.files_scanned} file(s)",
            file=sys.stderr,
        )
        return 1
    print(
        f"documentation comments ok: {len(scanner.required)} required item(s) audited "
        f"across {scanner.files_scanned} production file(s)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
PY
