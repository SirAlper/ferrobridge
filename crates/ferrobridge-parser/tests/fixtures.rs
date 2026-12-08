//! Reads the `tests/fixtures/<name>/input.h` files and compares the IR as JSON snapshots.
//!
//! The snapshots are under `tests/snapshots/`. Review changes with `cargo insta review`.

// This file is test code only; the test exception in `clippy.toml` does not cover helper
// functions, so it is allowed explicitly here.
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;

use ferrobridge_ir::{Item, Type};
use ferrobridge_parser::{ParseOptions, ParserError, parse_header, parse_headers};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
        .join("input.h")
}

/// Platform-dependent details do not enter the snapshot: the underlying name of fixed-width integers
/// (`uint64_t` is `unsigned long` in glibc, `unsigned long long` on macOS) and the layout of classes
/// containing a standard library type (`std::string` is 32 bytes in libstdc++, 24 in libc++). The
/// generated code looks at neither: analysis uses the fixed-width size and signedness, and such
/// classes stay opaque.
fn portable(module: &ferrobridge_ir::Module) -> serde_json::Value {
    fn walk(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                if map.get("kind").and_then(|k| k.as_str()) == Some("integer")
                    && map.get("fixed_width") == Some(&serde_json::Value::Bool(true))
                {
                    map.insert("builtin".to_owned(), "(platform-dependent)".into());
                }
                let has_std_field =
                    map.get("fields")
                        .and_then(|f| f.as_array())
                        .is_some_and(|fields| {
                            fields.iter().any(|f| {
                                let text = f.to_string();
                                ["\"string\"", "\"vector\"", "\"unique_ptr\""]
                                    .iter()
                                    .any(|kind| text.contains(&format!("\"kind\":{kind}")))
                            })
                        });
                if has_std_field {
                    map.insert("layout".to_owned(), "(platform-dependent)".into());
                    if let Some(serde_json::Value::Array(fields)) = map.get_mut("fields") {
                        for field in fields {
                            if let serde_json::Value::Object(f) = field {
                                f.insert("offset_bits".to_owned(), "(platform-dependent)".into());
                            }
                        }
                    }
                }
                for child in map.values_mut() {
                    walk(child);
                }
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(walk),
            _ => {}
        }
    }
    let mut value = serde_json::to_value(module).unwrap();
    walk(&mut value);
    value
}

fn snapshot(name: &str) {
    let module = parse_header(&fixture(name), &ParseOptions::default()).unwrap();
    insta::assert_json_snapshot!(name, portable(&module));
}

#[test]
fn free_functions() {
    snapshot("free_functions");
}

#[test]
fn function_templates() {
    snapshot("function_templates");
}

/// An explicit specialization of a function template is reached through the template's
/// instantiation (`[function_templates]`), not bound as a function of its own.
#[test]
fn explicit_specializations_of_function_templates_are_not_bound() {
    let module = parse_header(&fixture("function_templates"), &ParseOptions::default()).unwrap();
    let functions: Vec<&str> = module
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(f) => Some(f.name.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(functions, ["plain"]);
    let specializations: Vec<_> = module
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Unsupported(u) if u.construct == "function_template_specialization" => Some(u),
            _ => None,
        })
        .collect();
    assert_eq!(specializations.len(), 2, "{specializations:?}");
    assert_eq!(specializations[1].name, "m::checked");
    let specialization = specializations[0];
    assert_eq!(specialization.name, "m::neg");
    assert_eq!(specialization.location.line, 12);
    assert!(
        specialization.reason.contains("[function_templates]"),
        "{}",
        specialization.reason
    );
}

/// Which classes get an implicit constructor, as the compiler says.
#[test]
fn implicit_constructors() {
    let options = ParseOptions {
        instantiate: vec![("LastF64".to_owned(), "imp::Last<double>".to_owned())],
        ..ParseOptions::default()
    };
    let module = parse_header(&fixture("implicit_constructors"), &options).unwrap();
    let mut found: Vec<(String, bool)> = Vec::new();
    for item in &module.items {
        let ferrobridge_ir::Item::Class(class) = item else {
            continue;
        };
        for constructor in &class.constructors {
            if constructor.implicit {
                assert!(constructor.params.is_empty());
                assert_eq!(constructor.location, class.location);
                found.push((class.name.clone(), constructor.noexcept));
            }
        }
    }
    found.sort();
    let names: Vec<&str> = found.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["LastF64", "Mean", "Named", "Point", "Zeroed"]);
    let noexcept = |name: &str| found.iter().find(|(n, _)| n == name).unwrap().1;
    assert!(noexcept("Mean"));
    assert!(noexcept("LastF64"));
}

#[test]
fn definitions_outside_their_class_or_namespace_belong_to_it() {
    let module = parse_header(&fixture("out_of_line"), &ParseOptions::default()).unwrap();
    let mut items: Vec<String> = module
        .items
        .iter()
        .map(|item| match item {
            Item::Class(c) => format!("class {}::{}", c.namespace.join("::"), c.name),
            Item::Enum(e) => format!("enum {}::{}", e.namespace.join("::"), e.name),
            Item::Function(f) => format!("function {}::{}", f.namespace.join("::"), f.name),
            Item::Constant(c) => format!("constant {}", c.name),
            Item::Unsupported(u) => format!("unsupported {}", u.name),
        })
        .collect();
    items.sort_unstable();
    assert_eq!(
        items,
        [
            "class ool::Later",
            "class ool::Outer",
            "enum ool::Level",
            "function ool::make_later",
            "function ool::twice",
        ]
    );
    // The members are reported once, where they are declared; the private one is no API.
    let outer = module
        .items
        .iter()
        .find_map(|item| match item {
            Item::Class(class) if class.name == "Outer" => Some(class),
            _ => None,
        })
        .unwrap();
    let mut members: Vec<&str> = outer
        .unsupported_members
        .iter()
        .map(|u| u.name.as_str())
        .collect();
    members.sort_unstable();
    assert_eq!(
        members,
        [
            "ool::Outer::Arg",
            "ool::Outer::Either",
            "ool::Outer::New",
            "ool::Outer::Old",
            "ool::Outer::Plain",
            "ool::Outer::Templated",
            "ool::Outer::as",
            "ool::Outer::count",
        ]
    );
    assert_eq!(outer.methods.len(), 1);
    // Types name the class, not a nested or global one.
    let make = module
        .items
        .iter()
        .find_map(|item| match item {
            Item::Function(f) if f.name == "make_later" => Some(f),
            _ => None,
        })
        .unwrap();
    assert!(matches!(
        &make.return_type.ty,
        Type::Record { name, namespace, declared_in: None } if name == "Later" && namespace == &["ool"]
    ));
}

#[test]
fn primitive_types() {
    snapshot("primitive_types");
}

#[test]
fn namespaces() {
    snapshot("namespaces");
}

#[test]
fn unsupported() {
    snapshot("unsupported");
}

#[test]
fn classes() {
    snapshot("classes");
}

#[test]
fn enums() {
    snapshot("enums");
}

#[test]
fn strings() {
    snapshot("strings");
}

#[test]
fn vectors() {
    snapshot("vectors");
}

#[test]
fn destructors() {
    snapshot("destructors");
}

#[test]
fn self_including_header_is_read_once() {
    // Had the header been given as the main file, `#pragma once` would not work and `Counter` would be defined twice.
    snapshot("self_include");
}

#[test]
fn prelude_is_included_before_the_header_but_not_lowered() {
    let dir = fixture("prelude").parent().unwrap().to_path_buf();
    let options = ParseOptions {
        prelude: vec![dir.join("prelude.h").to_str().unwrap().to_owned()],
        ..ParseOptions::default()
    };
    let module = parse_header(&fixture("prelude"), &options).unwrap();
    insta::assert_json_snapshot!("prelude", portable(&module));
}

#[test]
fn header_without_its_prelude_fails_to_parse() {
    let error = parse_header(&fixture("prelude"), &ParseOptions::default()).unwrap_err();
    let ParserError::ParseFailed { diagnostics } = &error else {
        panic!("ParseFailed was expected, got: {error:?}");
    };
    assert!(
        diagnostics.iter().all(|d| d.file.ends_with("input.h")),
        "the diagnostics should point at the header: {diagnostics:?}"
    );
}

#[test]
fn inline_functions_and_constants() {
    snapshot("inline_and_constants");
}

#[test]
fn one_bridge_reads_several_headers_and_knows_where_outside_types_live() {
    let dir = fixture("multi_header").parent().unwrap().to_path_buf();
    let module = parse_headers(
        &[dir.join("geometry.h"), dir.join("input.h")],
        &ParseOptions::default(),
    )
    .unwrap();
    insta::assert_json_snapshot!("multi_header", portable(&module));
}

fn instantiate(entries: &[(&str, &str)]) -> ParseOptions {
    ParseOptions {
        instantiate: entries
            .iter()
            .map(|(rust, cpp)| ((*rust).to_owned(), (*cpp).to_owned()))
            .collect(),
        ..ParseOptions::default()
    }
}

#[test]
fn class_templates_are_instantiated_from_their_pattern() {
    let options = instantiate(&[
        ("Vec3f", "geo::Vec3<float>"),
        ("Vec2f", "geo::Vec2<float>"),
        ("Fixed3", "geo::Fixed<float, 3>"),
    ]);
    let module = parse_header(&fixture("templates"), &options).unwrap();
    insta::assert_json_snapshot!("templates", portable(&module));
}

#[test]
fn an_instantiation_that_does_not_compile_names_its_entry() {
    let error = parse_header(
        &fixture("templates"),
        &instantiate(&[("Nope", "geo::Missing<int>")]),
    )
    .unwrap_err();
    let ParserError::ParseFailed { diagnostics } = &error else {
        panic!("ParseFailed was expected: {error:?}");
    };
    let first = diagnostics[0].to_string();
    assert!(
        first.starts_with("`[templates]` Nope = \"geo::Missing<int>\": "),
        "{first}"
    );
}

#[test]
fn an_instantiation_spelling_cannot_inject_code() {
    let error = parse_header(
        &fixture("templates"),
        &instantiate(&[("X", "int; void evil()")]),
    )
    .unwrap_err();
    assert!(
        matches!(error, ParserError::InvalidArgument(_)),
        "{error:?}"
    );
}

fn instantiate_functions(entries: &[(&str, &str)]) -> ParseOptions {
    ParseOptions {
        instantiate: vec![("PairF".to_owned(), "m::Pair<float>".to_owned())],
        instantiate_functions: entries
            .iter()
            .map(|(name, args)| ((*name).to_owned(), (*args).to_owned()))
            .collect(),
        ..ParseOptions::default()
    }
}

/// A short form of a type for the assertions below.
fn short(ty: &ferrobridge_ir::QualType) -> String {
    let inner = match &ty.ty {
        Type::Void => "void".to_owned(),
        Type::Integer { spelling, .. } | Type::Float { spelling, .. } => spelling.clone(),
        Type::Pointer { pointee } => format!("{}*", short(pointee)),
        Type::LValueRef { referent } => format!("{}&", short(referent)),
        Type::Record { name, .. } => name.clone(),
        Type::Unsupported { .. } => "unsupported".to_owned(),
        other => format!("{other:?}"),
    };
    if ty.is_const {
        format!("const {inner}")
    } else {
        inner
    }
}

/// `[function_templates]`: every requested argument list instantiates every namespace-scope
/// template of that name, lowered from the pattern with the parameters substituted.
#[test]
fn function_templates_are_instantiated_from_their_pattern() {
    let options = instantiate_functions(&[
        ("m::neg", "short"),
        ("m::neg", "float"),
        ("m::twice", "float"),
        ("m::convert", "int, double"),
        ("m::convert", "int"),
        ("m::clamp", "float"),
        ("m::sum", "float"),
        ("m::sum", "double"),
        ("m::square", "int"),
        ("m::first", "float"),
        ("m::half", "int"),
        ("m::count", "int"),
        ("m::scale", "int"),
        ("m::missing", "int"),
        ("m::Widget::get", "int"),
    ]);
    let module = parse_header(&fixture("function_templates"), &options).unwrap();
    insta::assert_json_snapshot!("function_template_instances", portable(&module));

    let functions: Vec<String> = module
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Function(f) => Some(format!(
                "{}::{}<{}>({}) -> {} noexcept={}",
                f.namespace.join("::"),
                f.name,
                f.instance_of.as_ref().map_or("-", |i| i.spelling.as_str()),
                f.params
                    .iter()
                    .map(|p| short(&p.ty))
                    .collect::<Vec<_>>()
                    .join(", "),
                short(&f.return_type),
                f.noexcept,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        functions,
        [
            "m::neg<short>(short) -> short noexcept=false",
            "m::neg<float>(float) -> float noexcept=false",
            "m::plain<->(int) -> int noexcept=false",
            "m::twice<float>(float) -> float noexcept=false",
            "m::twice<float>(float*) -> float* noexcept=false",
            "m::convert<int, double>(double) -> int noexcept=false",
            // The pattern says `noexcept`, but an instantiation may reach a specialization that
            // throws (ADR-0015).
            "m::clamp<float>(float, const float&, const float&) -> float noexcept=false",
            "m::sum<float>(const PairF&) -> float noexcept=false",
            "m::sum<double>(const unsupported&) -> double noexcept=false",
            "m::square<int>(int) -> int noexcept=false",
            "m::first<float>(const float&) -> unsupported noexcept=false",
            "m::half<int>(int) -> unsupported noexcept=false",
        ]
    );
    let Some(Item::Function(sum)) = module
        .items
        .iter()
        .find(|item| matches!(item, Item::Function(f) if f.name == "sum"))
    else {
        panic!("sum<float> was expected");
    };
    let instance = sum.instance_of.as_ref().unwrap();
    assert_eq!(instance.args.len(), 1);
    assert_eq!(short(&instance.args[0]), "float");
    // The template's location.
    assert_eq!(sum.location.line, 38);

    let unsupported: Vec<(String, String)> = module
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Unsupported(u) if u.construct.starts_with("function_template") => {
                Some((u.construct.clone(), u.name.clone()))
            }
            _ => None,
        })
        .collect();
    let pairs: Vec<(&str, &str)> = unsupported
        .iter()
        .map(|(c, n)| (c.as_str(), n.as_str()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("function_template_specialization", "m::neg"),
            ("function_template_instance", "m::convert<int>"),
            ("function_template_instance", "m::count<int>"),
            ("function_template_instance", "m::scale<int>"),
            // Not instantiated in this test.
            ("function_template", "m::pick"),
            ("function_template", "m::pick"),
            ("function_template", "m::checked"),
            ("function_template_specialization", "m::checked"),
            ("function_template", "m::damp"),
            ("function_template", "m::cube"),
            ("function_template_instance", "m::missing<int>"),
            ("function_template_instance", "m::Widget::get<int>"),
        ]
    );
    // Every reason says what is wrong.
    let reason = |name: &str| {
        module
            .items
            .iter()
            .find_map(|item| match item {
                Item::Unsupported(u) if u.name == name => Some(u.reason.clone()),
                _ => None,
            })
            .unwrap()
    };
    assert!(
        reason("m::convert<int>").contains("2 template parameters"),
        "{}",
        reason("m::convert<int>")
    );
    assert!(
        reason("m::count<int>").contains("pack"),
        "{}",
        reason("m::count<int>")
    );
    assert!(
        reason("m::scale<int>").contains("non-type"),
        "{}",
        reason("m::scale<int>")
    );
    assert!(
        reason("m::missing<int>").contains("no namespace-scope function template"),
        "{}",
        reason("m::missing<int>")
    );
}

/// Without a `[function_templates]` entry, a function template is listed with how to bind it.
#[test]
fn function_templates_without_an_instantiation_say_how_to_bind_them() {
    let module = parse_header(&fixture("function_templates"), &ParseOptions::default()).unwrap();
    let neg = module
        .items
        .iter()
        .find_map(|item| match item {
            Item::Unsupported(u) if u.construct == "function_template" && u.name == "m::neg" => {
                Some(u)
            }
            _ => None,
        })
        .unwrap();
    assert!(
        neg.reason.contains("[function_templates]"),
        "{}",
        neg.reason
    );
    // `square` is declared twice and listed once.
    let squares = module
        .items
        .iter()
        .filter(|item| matches!(item, Item::Unsupported(u) if u.name == "m::square"))
        .count();
    assert_eq!(squares, 1);
}

#[test]
fn a_function_template_argument_that_is_not_a_type_names_its_entry() {
    let error = parse_header(
        &fixture("function_templates"),
        &instantiate_functions(&[("m::scale", "3")]),
    )
    .unwrap_err();
    let ParserError::ParseFailed { diagnostics } = &error else {
        panic!("ParseFailed was expected: {error:?}");
    };
    let first = diagnostics[0].to_string();
    assert!(
        first.starts_with("`[function_templates]` \"m::scale\" = \"3\": "),
        "{first}"
    );
}

#[test]
fn function_template_arguments_cannot_inject_code() {
    for args in ["float>(); void evil(); x<int", "float> {}", "float\n"] {
        let error = parse_header(
            &fixture("function_templates"),
            &instantiate_functions(&[("m::neg", args)]),
        )
        .unwrap_err();
        assert!(
            matches!(error, ParserError::InvalidArgument(_)),
            "{args:?}: {error:?}"
        );
    }
}

#[test]
fn syntax_error_reports_diagnostics_with_line_numbers() {
    let error = parse_header(&fixture("syntax_error"), &ParseOptions::default()).unwrap_err();
    let ParserError::ParseFailed { diagnostics } = &error else {
        panic!("ParseFailed was expected, got: {error:?}");
    };
    assert!(!diagnostics.is_empty());
    let first = diagnostics[0].to_string();
    assert!(first.contains("input.h:"), "no location: {first}");
    assert_eq!(diagnostics[0].line, 4, "diagnostic: {first}");
}

#[test]
fn missing_file_is_reported() {
    let path = fixture("does_not_exist");
    let error = parse_header(&path, &ParseOptions::default()).unwrap_err();
    assert!(
        matches!(&error, ParserError::FileNotFound(p) if p == &path),
        "unexpected error: {error:?}"
    );
}

/// Writes a temporary header and reads it.
fn parse_text(name: &str, text: &str) -> ferrobridge_ir::Module {
    let dir =
        std::env::temp_dir().join(format!("ferrobridge-parser-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let header = dir.join("input.h");
    std::fs::write(&header, text).unwrap();
    let module = parse_header(&header, &ParseOptions::default()).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    module
}

#[test]
fn chained_constants_are_checked_in_linear_time() {
    // Every constant depends on the previous one twice: if the initializers were walked again on
    // every reference, 2^60 steps would be needed.
    let mut text = String::from("#pragma once\nconstexpr unsigned long long A0 = 1;\n");
    for i in 1..=60 {
        text.push_str(&format!(
            "constexpr unsigned long long A{i} = A{} + A{};\n",
            i - 1,
            i - 1
        ));
    }
    let module = parse_text("chain", &text);
    let last = module.items.last().unwrap();
    let ferrobridge_ir::Item::Constant(last) = last else {
        panic!("a constant was expected: {last:?}");
    };
    assert_eq!(last.value, ferrobridge_ir::ConstantValue::Unsigned(1 << 60));
}

#[test]
fn platform_dependent_constants_are_rejected() {
    let module = parse_text(
        "sizeof",
        "#pragma once\n#include <cstddef>\nstruct S { int a; double b; };\n\
         constexpr int PTR = sizeof(void*);\nconstexpr int ALIGN = alignof(double);\n\
         constexpr int OFF = offsetof(S, b);\nconstexpr int PLAIN = 4 * 2;\n",
    );
    let kinds: Vec<(String, &str)> = module
        .items
        .iter()
        .filter_map(|item| match item {
            ferrobridge_ir::Item::Constant(c) => Some((c.name.clone(), "constant")),
            ferrobridge_ir::Item::Unsupported(u) if u.construct == "constant" => Some((
                u.name.clone(),
                if u.reason.contains("platform") {
                    "platform"
                } else {
                    "other"
                },
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        kinds,
        [
            ("PTR".to_owned(), "platform"),
            ("ALIGN".to_owned(), "platform"),
            ("OFF".to_owned(), "platform"),
            ("PLAIN".to_owned(), "constant"),
        ]
    );
}
