//! `ferrobridge.toml`: the user's ownership annotations.
//!
//! A C++ header does not say who owns a pointer or how long it lives. Every annotation in this
//! file is a **promise** the user makes about the C++ library ("this pointer is not kept",
//! "deleting the returned object is up to me"). A wrong promise can mean undefined behavior; so
//! the format is strict: unknown keys and values are rejected with a line number.
//!
//! ```toml
//! [functions."geo::make_widget"]
//! returns = "owned"
//!
//! [functions."geo::Widget::attach".params]
//! target = "borrowed"
//!
//! [functions."crc_crc8".params]
//! p = { slice = "len" }   # p, an array of len elements
//!
//! [functions."geo::Filter::response"]
//! skip = true             # not bound (e.g. declared but never defined)
//! ```

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use toml::Spanned;

/// The ownership of a return value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReturnAnnotation {
    /// The returned pointer was allocated with `new`; ownership (the responsibility to delete) passes to the caller.
    Owned,
    /// The returned pointer points inside the object; valid while the object lives, not deleted.
    Borrowed,
}

/// The ownership of a parameter.
///
/// In TOML, `"borrowed"` or `{ slice = "<length parameter>" }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParamAnnotation {
    /// The pointer/reference is used only during the call, not kept, and not null.
    Borrowed,
    /// The pointer points to an array with as many elements as the `len` parameter of the same
    /// function, and is used only during the call. In Rust the pointer and the length become a single slice.
    Slice {
        /// The name of the parameter carrying the number of elements.
        len: String,
    },
}

const PARAM_EXPECTED: &str = "`\"borrowed\"` or `{ slice = \"<length parameter>\" }`";

impl<'de> Deserialize<'de> for ParamAnnotation {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = ParamAnnotation;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(PARAM_EXPECTED)
            }

            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                match value {
                    "borrowed" => Ok(ParamAnnotation::Borrowed),
                    other => Err(E::custom(format!(
                        "unknown parameter annotation `{other}`; expected: {PARAM_EXPECTED}"
                    ))),
                }
            }

            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Self::Value, A::Error> {
                use serde::de::Error as _;
                let mut len: Option<String> = None;
                while let Some(key) = map.next_key::<String>()? {
                    if key != "slice" {
                        return Err(A::Error::custom(format!(
                            "unknown key `{key}`; expected: {PARAM_EXPECTED}"
                        )));
                    }
                    if len.is_some() {
                        return Err(A::Error::duplicate_field("slice"));
                    }
                    let value: String = map.next_value().map_err(|_| {
                        A::Error::custom(format!(
                            "`slice` must be the name of the length parameter (text); expected: \
                             {PARAM_EXPECTED}"
                        ))
                    })?;
                    len = Some(value);
                }
                match len {
                    None => Err(A::Error::custom(format!(
                        "the `slice` key is missing; expected: {PARAM_EXPECTED}"
                    ))),
                    Some(len) if len.trim().is_empty() => Err(A::Error::custom(
                        "the name of the `slice` length parameter cannot be empty",
                    )),
                    Some(len) => Ok(ParamAnnotation::Slice { len }),
                }
            }
        }

        deserializer.deserialize_any(Visitor)
    }
}

/// A value together with its line number in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located<T> {
    /// The value.
    pub value: T,
    /// The line the value is written on (starting at 1).
    pub line: usize,
}

/// Annotations for a function, method or constructor. The key is the full C++ name
/// (`geo::Widget::attach`; `geo::Widget::Widget` for a constructor) and applies to all
/// overloads with that name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionAnnotation {
    /// The line where the table's header (the key) is written.
    pub line: usize,
    /// The return annotation.
    pub returns: Option<Located<ReturnAnnotation>>,
    /// Parameter name → annotation. Unnamed parameters are referred to as `arg0`, `arg1`...
    pub params: BTreeMap<String, Located<ParamAnnotation>>,
    /// `skip = true`, by line: the function is left out on purpose. Not a promise about C++.
    pub skip: Option<usize>,
}

/// Annotations for a class.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassAnnotation {
    /// The line where the table's header (the key) is written.
    pub line: usize,
    /// `keeps_references = false`, by line: the promise that its objects keep no reference they are
    /// given.
    pub keeps_no_references: Option<usize>,
}

/// An entry of the `[templates]` section: `Vector3f = "Vector3<float>"`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateEntry {
    /// The Rust name of the instantiation.
    pub rust_name: String,
    /// The C++ spelling (resolved in the global scope after the headers are included).
    pub spelling: String,
    /// The entry's line.
    pub line: usize,
}

/// An entry of the `[function_templates]` section: `"math::constrain" = ["float", "double"]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FunctionTemplateEntry {
    /// The function template's full C++ name (e.g. `math::constrain`).
    pub name: String,
    /// The template argument lists, one per instantiation, as written (e.g. `float`, `float, int`).
    pub args: Vec<String>,
    /// The entry's line.
    pub line: usize,
}

/// All annotations read from `ferrobridge.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Annotations {
    /// The file name to show in error messages.
    pub source_name: String,
    /// Full C++ name → annotations.
    pub functions: BTreeMap<String, FunctionAnnotation>,
    /// Class templates to instantiate, in file order.
    pub templates: Vec<TemplateEntry>,
    /// Function templates to instantiate, in file order.
    pub function_templates: Vec<FunctionTemplateEntry>,
    /// `[classes]`: full C++ name (or the Rust name of a template instantiation) → annotations.
    pub classes: BTreeMap<String, ClassAnnotation>,
    /// `[library] exceptions = false`: the promise "this library does not throw exceptions" and its line.
    pub no_exceptions: Option<usize>,
}

/// The annotation file could not be read or is invalid.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
    #[error("could not read {}: {message}", path.display())]
    Read {
        /// The file path.
        path: PathBuf,
        /// The operating system's error message.
        message: String,
    },
    /// The file is not a valid annotation file.
    #[error("{source_name}:{line}: {message}")]
    Invalid {
        /// The file name.
        source_name: String,
        /// The line of the error (starting at 1).
        line: usize,
        /// What is wrong and how to fix it.
        message: String,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    #[serde(default)]
    functions: BTreeMap<Spanned<String>, RawFunction>,
    #[serde(default)]
    templates: BTreeMap<Spanned<String>, Spanned<String>>,
    #[serde(default)]
    function_templates: BTreeMap<Spanned<String>, Vec<Spanned<String>>>,
    #[serde(default)]
    classes: BTreeMap<Spanned<String>, RawClass>,
    library: Option<RawLibrary>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawClass {
    keeps_references: Option<Spanned<bool>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLibrary {
    exceptions: Option<Spanned<bool>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFunction {
    returns: Option<Spanned<ReturnAnnotation>>,
    #[serde(default)]
    params: BTreeMap<Spanned<String>, Spanned<ParamAnnotation>>,
    skip: Option<Spanned<bool>>,
}

impl Annotations {
    /// Reads the annotation file.
    pub fn from_file(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|e| ConfigError::Read {
            path: path.to_owned(),
            message: e.to_string(),
        })?;
        Self::from_toml_str(&text, &path.display().to_string())
    }

    /// Reads from TOML text. `source_name` appears as the file name in error messages.
    pub fn from_toml_str(text: &str, source_name: &str) -> Result<Self, ConfigError> {
        let raw: RawFile = toml::from_str(text).map_err(|e| ConfigError::Invalid {
            source_name: source_name.to_owned(),
            line: e.span().map_or(1, |span| line_of(text, span.start)),
            message: e.message().trim_end().to_owned(),
        })?;
        let mut functions = BTreeMap::new();
        for (name, function) in raw.functions {
            let line = line_of(text, name.span().start);
            let name = name.into_inner();
            if name.trim().is_empty() {
                return Err(ConfigError::Invalid {
                    source_name: source_name.to_owned(),
                    line,
                    message: "the function name cannot be empty".to_owned(),
                });
            }
            let returns = function.returns.map(|r| located(text, r));
            let params: BTreeMap<_, _> = function
                .params
                .into_iter()
                .map(|(param, annotation)| (param.into_inner(), located(text, annotation)))
                .collect();
            let skip = function
                .skip
                .filter(|skip| *skip.get_ref())
                .map(|skip| line_of(text, skip.span().start));
            if let Some(line) = skip {
                if returns.is_some() || !params.is_empty() {
                    return Err(ConfigError::Invalid {
                        source_name: source_name.to_owned(),
                        line,
                        message: format!(
                            "`skip = true` leaves `{name}` out; it cannot be combined with \
                             `returns` or `params`"
                        ),
                    });
                }
            }
            functions.insert(
                name,
                FunctionAnnotation {
                    line,
                    returns,
                    params,
                    skip,
                },
            );
        }
        let mut templates = Vec::new();
        for (name, spelling) in raw.templates {
            let line = line_of(text, name.span().start);
            let rust_name = name.into_inner();
            let mut chars = rust_name.chars();
            let identifier = chars
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_');
            if !identifier {
                return Err(ConfigError::Invalid {
                    source_name: source_name.to_owned(),
                    line,
                    message: format!(
                        "the `[templates]` key `{rust_name}` must be a Rust type name (e.g. `Vector3f`)"
                    ),
                });
            }
            let spelling = spelling.into_inner();
            if spelling.trim().is_empty() {
                return Err(ConfigError::Invalid {
                    source_name: source_name.to_owned(),
                    line,
                    message: format!(
                        "`[templates]` `{rust_name}` cannot be empty; give a C++ spelling (e.g. \
                         `\"Vector3<float>\"`)"
                    ),
                });
            }
            templates.push(TemplateEntry {
                rust_name,
                spelling,
                line,
            });
        }
        templates.sort_by_key(|t| t.line);
        let mut function_templates = Vec::new();
        for (name, lists) in raw.function_templates {
            let line = line_of(text, name.span().start);
            let name = name.into_inner();
            let invalid = |line, message| ConfigError::Invalid {
                source_name: source_name.to_owned(),
                line,
                message,
            };
            if !is_cpp_qualified_name(&name) {
                return Err(invalid(
                    line,
                    format!(
                        "the `[function_templates]` key `{name}` must be a function template's \
                         full C++ name without template arguments (e.g. `\"math::constrain\"`)"
                    ),
                ));
            }
            if lists.is_empty() {
                return Err(invalid(
                    line,
                    format!(
                        "the `[function_templates]` entry `{name}` lists no instantiation; give at \
                         least one template argument list (e.g. `[\"float\"]`)"
                    ),
                ));
            }
            let mut args: Vec<String> = Vec::with_capacity(lists.len());
            for list in lists {
                let list_line = line_of(text, list.span().start);
                let list = list.into_inner().trim().to_owned();
                if list.is_empty() {
                    return Err(invalid(
                        list_line,
                        format!(
                            "the `[function_templates]` entry `{name}` has an empty template \
                             argument list; write the arguments (e.g. `\"float\"`)"
                        ),
                    ));
                }
                if args.contains(&list) {
                    return Err(invalid(
                        list_line,
                        format!("the `[function_templates]` entry `{name}` lists `{list}` twice"),
                    ));
                }
                args.push(list);
            }
            function_templates.push(FunctionTemplateEntry { name, args, line });
        }
        function_templates.sort_by_key(|t| t.line);
        let mut classes = BTreeMap::new();
        for (name, class) in raw.classes {
            let line = line_of(text, name.span().start);
            let name = name.into_inner();
            let keeps_no_references = match class.keeps_references {
                Some(keeps) if *keeps.get_ref() => {
                    return Err(ConfigError::Invalid {
                        source_name: source_name.to_owned(),
                        line: line_of(text, keeps.span().start),
                        message: format!(
                            "`keeps_references = true` says nothing about `{name}` (it is what is \
                             assumed anyway); remove it, or use `false` as a promise"
                        ),
                    });
                }
                Some(keeps) => Some(line_of(text, keeps.span().start)),
                None => None,
            };
            classes.insert(
                name,
                ClassAnnotation {
                    line,
                    keeps_no_references,
                },
            );
        }
        let no_exceptions = raw
            .library
            .and_then(|library| library.exceptions)
            .filter(|exceptions| !*exceptions.get_ref())
            .map(|exceptions| line_of(text, exceptions.span().start));
        Ok(Annotations {
            source_name: source_name.to_owned(),
            functions,
            templates,
            function_templates,
            classes,
            no_exceptions,
        })
    }

    /// Are there no annotations at all?
    pub fn is_empty(&self) -> bool {
        self.functions.is_empty()
            && self.templates.is_empty()
            && self.function_templates.is_empty()
            && self.classes.is_empty()
            && self.no_exceptions.is_none()
    }

    /// The instantiations to give to the parser: (Rust name, C++ spelling).
    pub fn instantiations(&self) -> Vec<(String, String)> {
        self.templates
            .iter()
            .map(|t| (t.rust_name.clone(), t.spelling.clone()))
            .collect()
    }

    /// The function template instantiations to give to the parser: (full C++ name, template
    /// arguments), one pair per instantiation, in file and list order.
    pub fn function_instantiations(&self) -> Vec<(String, String)> {
        self.function_templates
            .iter()
            .flat_map(|t| t.args.iter().map(|args| (t.name.clone(), args.clone())))
            .collect()
    }
}

/// Is `name` a full C++ name: identifiers separated by `::`, without a leading `::` or template
/// arguments?
fn is_cpp_qualified_name(name: &str) -> bool {
    name.split("::").all(|part| {
        let mut chars = part.chars();
        chars
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

fn located<T>(text: &str, spanned: Spanned<T>) -> Located<T> {
    let line = line_of(text, spanned.span().start);
    Located {
        value: spanned.into_inner(),
        line,
    }
}

/// The line number of a byte position (starting at 1).
fn line_of(text: &str, offset: usize) -> usize {
    let end = offset.min(text.len());
    text.as_bytes()[..end]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

impl fmt::Display for ReturnAnnotation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Owned => "owned",
            Self::Borrowed => "borrowed",
        })
    }
}

impl fmt::Display for ParamAnnotation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Borrowed => f.write_str("borrowed"),
            Self::Slice { len } => write!(f, "{{ slice = \"{len}\" }}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Annotations, ConfigError> {
        Annotations::from_toml_str(text, "ferrobridge.toml")
    }

    fn invalid_line(text: &str) -> (usize, String) {
        match parse(text) {
            Err(ConfigError::Invalid { line, message, .. }) => (line, message),
            other => panic!("should have been invalid: {other:?}"),
        }
    }

    #[test]
    fn reads_return_and_param_annotations_with_lines() {
        let text = r#"# annotations
[functions."geo::make_widget"]
returns = "owned"

[functions."geo::Widget::buffer"]
returns = "borrowed"

[functions."geo::Widget::attach".params]
target = "borrowed"
arg1 = "borrowed"
"#;
        let annotations = parse(text).unwrap();
        assert_eq!(annotations.functions.len(), 3);
        let make = &annotations.functions["geo::make_widget"];
        assert_eq!(make.line, 2);
        assert_eq!(
            make.returns,
            Some(Located {
                value: ReturnAnnotation::Owned,
                line: 3
            })
        );
        assert!(make.params.is_empty());
        assert_eq!(
            annotations.functions["geo::Widget::buffer"]
                .returns
                .as_ref()
                .unwrap()
                .value,
            ReturnAnnotation::Borrowed
        );
        let attach = &annotations.functions["geo::Widget::attach"];
        assert_eq!(attach.returns, None);
        assert_eq!(
            attach.params["target"],
            Located {
                value: ParamAnnotation::Borrowed,
                line: 9
            }
        );
        assert_eq!(attach.params["arg1"].line, 10);
    }

    #[test]
    fn empty_file_has_no_annotations() {
        assert!(parse("").unwrap().is_empty());
        assert!(parse("# only a comment\n").unwrap().is_empty());
    }

    #[test]
    fn misspelled_value_is_rejected_with_its_line() {
        let (line, message) = invalid_line("[functions.\"f\"]\n\nreturns = \"owend\"\n");
        assert_eq!(line, 3);
        assert!(message.contains("owend"), "{message}");
        assert!(message.contains("owned"), "{message}");
    }

    #[test]
    fn misspelled_keys_are_rejected() {
        let (line, message) = invalid_line("[functions.\"f\"]\nreturn = \"owned\"\n");
        assert_eq!(line, 2);
        assert!(message.contains("return"), "{message}");
        let (line, _) = invalid_line("[function.\"f\"]\nreturns = \"owned\"\n");
        assert_eq!(line, 1);
    }

    #[test]
    fn params_only_accept_borrowed() {
        let (line, message) = invalid_line("[functions.\"f\".params]\nout = \"owned\"\n");
        assert_eq!(line, 2);
        assert!(message.contains("borrowed"), "{message}");
    }

    #[test]
    fn slice_annotation_names_the_length_parameter() {
        let text = "[functions.\"crc8\".params]\np = { slice = \"len\" }\n";
        let annotations = parse(text).unwrap();
        assert_eq!(
            annotations.functions["crc8"].params["p"],
            Located {
                value: ParamAnnotation::Slice {
                    len: "len".to_owned()
                },
                line: 2
            }
        );
        assert_eq!(
            annotations.functions["crc8"].params["p"].value.to_string(),
            "{ slice = \"len\" }"
        );
    }

    #[test]
    fn malformed_slice_annotations_are_rejected() {
        for (text, needle) in [
            (
                "[functions.\"f\".params]\np = { slise = \"len\" }\n",
                "slise",
            ),
            ("[functions.\"f\".params]\np = { }\n", "slice"),
            ("[functions.\"f\".params]\np = { slice = \" \" }\n", "empty"),
            ("[functions.\"f\".params]\np = { slice = 3 }\n", "slice"),
            ("[functions.\"f\".params]\np = \"slice\"\n", "slice = "),
        ] {
            let (line, message) = invalid_line(text);
            assert_eq!(line, 2, "{text}");
            assert!(message.contains(needle), "{text}: {message}");
        }
    }

    #[test]
    fn templates_are_read_in_file_order() {
        let text =
            "[templates]\nVector3f = \"Vector3<float>\"\nQuaternion = \"QuaternionT<float>\"\n";
        let annotations = parse(text).unwrap();
        assert_eq!(
            annotations.instantiations(),
            [
                ("Vector3f".to_owned(), "Vector3<float>".to_owned()),
                ("Quaternion".to_owned(), "QuaternionT<float>".to_owned()),
            ]
        );
        assert_eq!(annotations.templates[1].line, 3);
        assert!(!annotations.is_empty());
    }

    #[test]
    fn template_names_must_be_rust_type_names() {
        let (line, message) =
            invalid_line("[templates]\n\"Vector3<float>\" = \"Vector3<float>\"\n");
        assert_eq!(line, 2);
        assert!(message.contains("Rust type name"), "{message}");
        let (line, _) = invalid_line("[templates]\nV = \" \"\n");
        assert_eq!(line, 2);
    }

    #[test]
    fn function_templates_are_read_in_file_order() {
        let text = "[function_templates]\n\"math::constrain\" = [\"float\", \" double \"]\n\
                    \"lerp\" = [\"float, int\"]\n";
        let annotations = parse(text).unwrap();
        assert_eq!(
            annotations.function_instantiations(),
            [
                ("math::constrain".to_owned(), "float".to_owned()),
                ("math::constrain".to_owned(), "double".to_owned()),
                ("lerp".to_owned(), "float, int".to_owned()),
            ]
        );
        assert_eq!(annotations.function_templates[0].line, 2);
        assert_eq!(annotations.function_templates[1].line, 3);
        assert!(!annotations.is_empty());

        // Without the section nothing changes.
        let annotations = parse("").unwrap();
        assert!(annotations.function_templates.is_empty());
        assert!(annotations.is_empty());

        // Next to `[templates]`, both are read and neither changes the other.
        let annotations = parse(
            "[templates]\nVector3f = \"Vector3<float>\"\n\n[function_templates]\n\"m::f\" = [\"float\"]\n",
        )
        .unwrap();
        assert_eq!(
            annotations.instantiations(),
            [("Vector3f".to_owned(), "Vector3<float>".to_owned())]
        );
        assert_eq!(
            annotations.function_templates,
            [FunctionTemplateEntry {
                name: "m::f".to_owned(),
                args: vec!["float".to_owned()],
                line: 5,
            }]
        );
    }

    #[test]
    fn function_template_names_must_be_full_cpp_names() {
        for key in [
            "\"math::constrain<float>\"",
            "\"::math::f\"",
            "\"math::\"",
            "\"\"",
            "\"a b\"",
        ] {
            let (line, message) =
                invalid_line(&format!("[function_templates]\n{key} = [\"float\"]\n"));
            assert_eq!(line, 2, "{key}");
            assert!(message.contains("full C++ name"), "{key}: {message}");
        }
    }

    #[test]
    fn function_template_lists_cannot_be_empty() {
        let (line, message) = invalid_line("[function_templates]\nf = []\n");
        assert_eq!(line, 2);
        assert!(message.contains("at least one"), "{message}");
    }

    #[test]
    fn function_template_arguments_cannot_be_blank() {
        let (line, message) =
            invalid_line("[function_templates]\nf = [\n  \"float\",\n  \" \",\n]\n");
        assert_eq!(line, 4);
        assert!(
            message.contains("empty template argument list"),
            "{message}"
        );
    }

    #[test]
    fn function_template_arguments_are_listed_once() {
        let (line, message) =
            invalid_line("[function_templates]\nf = [\n  \"float\",\n  \" float\",\n]\n");
        assert_eq!(line, 4);
        assert!(message.contains("`float` twice"), "{message}");
    }

    #[test]
    fn function_template_values_must_be_lists_of_strings() {
        for value in ["\"float\"", "[1]"] {
            let (line, _) = invalid_line(&format!("[function_templates]\nf = {value}\n"));
            assert_eq!(line, 2, "{value}");
        }
    }

    #[test]
    fn library_without_exceptions_is_a_promise_with_a_line() {
        let annotations = parse("# library\n[library]\nexceptions = false\n").unwrap();
        assert_eq!(annotations.no_exceptions, Some(3));
        assert_eq!(
            parse("[library]\nexceptions = true\n")
                .unwrap()
                .no_exceptions,
            None
        );
        let (line, message) = invalid_line("[library]\nexception = false\n");
        assert_eq!(line, 2);
        assert!(message.contains("exception"), "{message}");
    }

    #[test]
    fn skip_is_read_with_its_line() {
        let annotations = parse("[functions.\"f\"]\nskip = true\n").unwrap();
        assert_eq!(annotations.functions["f"].skip, Some(2));
        let annotations = parse("[functions.\"f\"]\nskip = false\nreturns = \"owned\"\n").unwrap();
        assert_eq!(annotations.functions["f"].skip, None);
    }

    #[test]
    fn skip_cannot_be_combined_with_promises() {
        for rest in ["returns = \"owned\"", "params.p = \"borrowed\""] {
            let (line, message) =
                invalid_line(&format!("[functions.\"f\"]\n{rest}\nskip = true\n"));
            assert_eq!(line, 3, "{rest}");
            assert!(message.contains("skip"), "{message}");
        }
        let (line, _) = invalid_line("[functions.\"f\"]\nskip = \"yes\"\n");
        assert_eq!(line, 2);
    }

    #[test]
    fn empty_function_name_is_rejected() {
        let (line, _) = invalid_line("[functions.\"\"]\nreturns = \"owned\"\n");
        assert_eq!(line, 1);
    }

    #[test]
    fn syntax_errors_carry_a_line() {
        let (line, _) = invalid_line("[functions.\"f\"]\nreturns = \n");
        assert_eq!(line, 2);
    }

    #[test]
    fn missing_file_is_a_read_error() {
        let error = Annotations::from_file(Path::new("/missing/ferrobridge.toml")).unwrap_err();
        assert!(matches!(error, ConfigError::Read { .. }));
        assert!(error.to_string().contains("/missing/ferrobridge.toml"));
    }

    #[test]
    fn invalid_error_message_shows_file_and_line() {
        let error = parse("[functions.\"f\"]\nreturns = \"x\"\n").unwrap_err();
        assert!(
            error.to_string().starts_with("ferrobridge.toml:2: "),
            "{error}"
        );
    }

    #[test]
    fn reads_class_promises_with_lines() {
        let annotations =
            parse("[classes.\"geo::Buffer\"]\nkeeps_references = false\n\n[classes.Vec]\n\nkeeps_references = false\n")
                .unwrap();
        assert!(!annotations.is_empty());
        let classes: Vec<_> = annotations
            .classes
            .iter()
            .map(|(name, class)| (name.as_str(), class.line, class.keeps_no_references))
            .collect();
        assert_eq!(classes, [("Vec", 4, Some(6)), ("geo::Buffer", 1, Some(2))]);
        // A draft whose value is still a comment.
        let empty = parse("[classes.\"geo::Buffer\"]\n# keeps_references = false\n").unwrap();
        assert_eq!(empty.classes["geo::Buffer"].keeps_no_references, None);
    }

    #[test]
    fn class_promises_that_say_nothing_are_errors() {
        let (line, message) = invalid_line("[classes.\"geo::Buffer\"]\nkeeps_references = true\n");
        assert_eq!(line, 2);
        assert!(message.contains("says nothing"), "{message}");
        let (line, message) = invalid_line("[classes.\"geo::Buffer\"]\nkeeps = false\n");
        assert_eq!(line, 2);
        assert!(message.contains("unknown field"), "{message}");
    }
}
