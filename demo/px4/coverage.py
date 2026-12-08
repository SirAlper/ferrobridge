#!/usr/bin/env python3
"""How much of PX4's `geo` and `mathlib` the demo's bridge reaches.

Counts the public API items with libclang's Python bindings (the M8 definition, see
.claude/plans/m8-px4-measurement.md), runs `ferrobridge generate` with the demo's ferrobridge.toml and
PX4's own flags, and compares: an item counts as bound if safe Rust can call it in a program that links.
A function template counts as bound if every instantiation in the demo's `[function_templates]` is; an
explicit specialization counts as bound if the instantiation that calls it is.

    PX4_DIR=~/PX4-Autopilot python3 demo/px4/coverage.py [--list]

Needs a PX4 checkout with a configured `px4_sitl_default` build (compile_commands.json), the
`ferrobridge` command (FERROBRIDGE_EXECUTABLE or PATH) and libclang's Python bindings: a package
`clang`, or the one in LLVM_PREFIX (e.g. `brew --prefix llvm`).
"""

import argparse
import glob
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
from collections import Counter
from pathlib import Path

DEMO = Path(__file__).resolve().parent / "src/modules/ferrobridge_demo"
MATHLIB = [
    "Limits", "Functions", "SearchMin", "TrajMath", "Utilities", "WelfordMean", "WelfordMeanVector",
    "filter/AlphaFilter", "filter/FilteredDerivative", "filter/LowPassFilter2p",
    "filter/MedianFilter", "filter/NotchFilter", "filter/second_order_reference_model",
]
# Type-trait helpers, not API.
HELPERS = {"is_floating_point"}


def import_cindex():
    prefix = os.environ.get("LLVM_PREFIX")
    if prefix:
        sys.path[:0] = glob.glob(f"{prefix}/lib/python*/site-packages")
    try:
        from clang import cindex
    except ImportError:
        sys.exit("libclang's Python bindings were not found; set LLVM_PREFIX (e.g. `brew --prefix llvm`)")
    libclang = os.environ.get("LIBCLANG_PATH")
    if libclang:
        cindex.Config.set_library_path(libclang)
    return cindex


def compiler_args(database, source):
    """The arguments of `source` that matter for reading headers."""
    for entry in json.loads(database.read_text()):
        if Path(entry["file"]).resolve() == source:
            words = iter(shlex.split(entry["command"]))
            break
    else:
        sys.exit(f"{database} has no entry for {source}")
    args = []
    for word in words:
        if word in ("-include", "-isystem", "-isysroot", "-arch"):
            args += [word, next(words)]
        elif word.startswith(("-D", "-I", "-std=", "-isystem")):
            args.append(word)
    return args


def api_items(cindex, headers, args):
    """(library, kind, qualified name, file name, line, instance) of every public API item, once.

    `instance` is set for an explicit specialization of a function template: the C++ name of the
    instantiation that reaches it (`math::negate<short>`), with clang's canonical argument spelling.
    """
    K = cindex.CursorKind
    text = "#include <matrix/math.hpp>\n" + "".join(f'#include "{h}"\n' for h in headers)
    unit = cindex.Index.create().parse(
        "coverage.cc", ["-x", "c++"] + args, unsaved_files=[("coverage.cc", text)]
    )
    errors = [d for d in unit.diagnostics if d.severity >= cindex.Diagnostic.Error]
    if errors:
        sys.exit(f"libclang could not read the headers: {errors[0]}")
    files = {str(h): ("geo" if h.parent.name == "geo" else "mathlib") for h in headers}
    items, seen = [], set()

    def add(cursor, kind, scope, instance=None):
        usr = cursor.get_usr()
        if usr in seen:
            return
        seen.add(usr)
        path = Path(cursor.location.file.name)
        name = "::".join(scope + [cursor.spelling])
        items.append((files[str(path.resolve())], kind, name, path.name, cursor.location.line, instance))

    def specialized(cursor):
        template = cindex.conf.lib.clang_getSpecializedCursorTemplate(cursor)
        # No template: `None` in older bindings, a null cursor in newer ones.
        return template is not None and not cindex.conf.lib.clang_Cursor_isNull(template)

    def visit_class(cursor, scope):
        inner = scope + [cursor.spelling]
        for member in cursor.get_children():
            if member.access_specifier != cindex.AccessSpecifier.PUBLIC:
                continue
            if member.kind in (K.CONSTRUCTOR, K.CXX_METHOD, K.CONVERSION_FUNCTION, K.FUNCTION_TEMPLATE):
                if not member.is_deleted_method():
                    add(member, "member", inner)
            elif member.kind == K.FIELD_DECL:
                add(member, "field", inner)

    def visit(cursor, scope):
        for child in cursor.get_children():
            if child.location.file is None or str(Path(child.location.file.name).resolve()) not in files:
                continue
            kind = child.kind
            if kind == K.NAMESPACE:
                visit(child, scope + [child.spelling])
            elif kind in (K.UNEXPOSED_DECL, K.LINKAGE_SPEC):
                visit(child, scope)
            elif kind == K.FUNCTION_DECL and specialized(child):
                arguments = ", ".join(
                    child.get_template_argument_type(i).get_canonical().spelling
                    for i in range(child.get_num_template_arguments())
                )
                name = "::".join(scope + [child.spelling])
                add(child, "specialization", scope, f"{name}<{arguments}>")
            elif kind == K.FUNCTION_DECL:
                add(child, "function", scope)
            elif kind == K.FUNCTION_TEMPLATE:
                # Not the out-of-class definition of a member.
                if child.semantic_parent == child.lexical_parent:
                    add(child, "function template", scope)
            elif kind in (K.CLASS_DECL, K.STRUCT_DECL, K.CLASS_TEMPLATE):
                if child.is_definition() and child.spelling not in HELPERS and not specialized(child):
                    visit_class(child, scope)
            elif kind == K.ENUM_DECL:
                add(child, "enum", scope)
            elif kind == K.VAR_DECL:
                add(child, "constant", scope)

    visit(unit.cursor, [])
    return items


def unreachable(bridge):
    """From the generated file's own report: {(file, line): reason}, and classes without a constructor."""
    reasons, no_constructor, section = {}, set(), None
    for line in bridge.read_text().splitlines():
        if not line.startswith("//"):
            if reasons:
                break
            continue
        if line.startswith("// Items not bound"):
            section = "skipped"
        elif line.startswith("// Notes"):
            section = "notes"
        elif line.startswith("// Assumptions"):
            section = None
        match = re.match(r"//\s+- (.+) \(([^()]+):(\d+)\): (.*)", line)
        if match and section == "skipped":
            reasons[(match[2], int(match[3]))] = match[4]
        elif match and section == "notes" and "No usable public constructor" in match[4]:
            no_constructor.add((match[2], match[1].split("::")[-1]))
    return reasons, no_constructor


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--list", action="store_true", help="print every item")
    parser.add_argument("--min", type=int, default=0, help="fail below this number of bound items")
    options = parser.parse_args()
    px4 = Path(os.environ.get("PX4_DIR", "~/PX4-Autopilot")).expanduser().resolve()
    lib = px4 / "src/lib"
    build = Path(os.environ.get("PX4_BUILD", px4 / "build/px4_sitl_default"))
    headers = [lib / f"mathlib/math/{name}.hpp" for name in MATHLIB] + [lib / "geo/geo.h"]
    cindex = import_cindex()
    args = compiler_args(build / "compile_commands.json", lib / "geo/geo.cpp")
    items = api_items(cindex, headers, args)

    with tempfile.TemporaryDirectory() as out:
        command = [
            os.environ.get("FERROBRIDGE_EXECUTABLE", "ferrobridge"), "generate", *map(str, headers),
            "--out-dir", out, "--config", str(DEMO / "ferrobridge.toml"), "--prelude", "matrix/math.hpp",
            "--compile-commands", str(build), "--for", str(lib / "geo/geo.cpp"),
        ]
        result = subprocess.run(command, capture_output=True, text=True)
        if result.returncode != 0:
            sys.exit(result.stderr)
        reasons, no_constructor = unreachable(Path(out) / "bridge.rs")
        bridge = (Path(out) / "bridge.rs").read_text()

    # Class templates that are not instantiated: their members are not bound either.
    missing_classes = {
        name.split("::")[-1]
        for (name, reason) in re.findall(r"⚠ (\S+) \([^)]*\): (Class template: .*)", result.stderr)
    }
    total, bound, why = Counter(), Counter(), Counter()
    for library, kind, name, file, line, instance in items:
        owner = name.split("::")[-2] if "::" in name else ""
        reason = reasons.get((file, line))
        if kind == "specialization" and f"/// C++: `{instance}`" in bridge:
            reason = None  # reached through the instantiation, by C++ rules
        if owner in missing_classes:
            reason = "class template not instantiated"
        elif (file, owner) in no_constructor:
            reason = "its class cannot be created"
        total[library] += 1
        if reason is None:
            bound[library] += 1
        elif kind == "function template" and reason.startswith("Function template: cannot be bound"):
            why["function template not instantiated"] += 1
        else:
            why[reason if len(reason) < 60 else reason[:57] + "..."] += 1
        if options.list:
            mark, note = ("bound", "") if reason is None else ("-----", f": {reason}")
            print(f"{mark}  {library:8} {kind:18} {name} ({file}:{line}){note}")

    for library in ("geo", "mathlib"):
        print(f"{library:8} {bound[library]:3} of {total[library]:3}  {100 * bound[library] / total[library]:.0f}%")
    all_bound, all_items = sum(bound.values()), sum(total.values())
    print(f"{'total':8} {all_bound:3} of {all_items:3}  {100 * all_bound / all_items:.0f}%")
    for reason, count in why.most_common():
        print(f"  {count:3}  {reason}")
    if all_bound < options.min:
        sys.exit(f"fewer than {options.min} items are bound")


if __name__ == "__main__":
    main()
