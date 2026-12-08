//! Table tests for the bindability rules and naming.

use ferrobridge_ir::{
    AddressStorage, Class, Constructor, Destructor, Enum, EnumVariant, Function, FunctionInstance,
    Item, Method, Module, Param, QualType, SourceLocation, Type, Unsupported,
};

use super::*;

/// Analysis without annotations (M2 behavior).
fn check(module: &Module) -> BridgePlan {
    super::check(module, &Annotations::default()).unwrap()
}

/// Analysis with a `ferrobridge.toml` text.
fn check_with(module: &Module, toml: &str) -> Result<BridgePlan, Vec<AnnotationIssue>> {
    let annotations = Annotations::from_toml_str(toml, "/local/path/ferrobridge.toml").unwrap();
    super::check(module, &annotations)
}

// ---- IR builders ---------------------------------------------------------------------------

fn loc() -> SourceLocation {
    SourceLocation {
        file: "input.h".to_owned(),
        line: 1,
        column: 1,
    }
}

fn q(ty: Type) -> QualType {
    QualType {
        is_const: false,
        ty,
    }
}

fn konst(ty: Type) -> QualType {
    QualType { is_const: true, ty }
}

fn int(spelling: &str, builtin: &str, size: u64, signed: bool, fixed: bool) -> Type {
    Type::Integer {
        spelling: spelling.to_owned(),
        builtin: builtin.to_owned(),
        size_bytes: size,
        signed,
        fixed_width: fixed,
    }
}

fn i32_ty() -> Type {
    int("int", "int", 4, true, false)
}

fn f64_ty() -> Type {
    Type::Float {
        spelling: "double".to_owned(),
        size_bytes: 8,
    }
}

fn record(name: &str) -> Type {
    Type::Record {
        name: name.to_owned(),
        namespace: vec!["geo".to_owned()],
        declared_in: None,
    }
}

fn lref(inner: QualType) -> Type {
    Type::LValueRef {
        referent: Box::new(inner),
    }
}

fn param(name: &str, ty: QualType) -> Param {
    Param {
        name: Some(name.to_owned()),
        ty,
    }
}

fn function(ns: &[&str], name: &str, params: Vec<Param>, ret: QualType) -> Item {
    Item::Function(Function {
        name: name.to_owned(),
        namespace: ns.iter().map(|s| (*s).to_owned()).collect(),
        params,
        return_type: ret,
        noexcept: false,
        instance_of: None,
        location: loc(),
    })
}

fn method(name: &str, params: Vec<Param>, ret: QualType, is_const: bool) -> Method {
    Method {
        name: name.to_owned(),
        params,
        return_type: ret,
        is_const,
        is_static: false,
        is_virtual: false,
        noexcept: false,
        operator: None,
        location: loc(),
    }
}

fn class(name: &str, constructors: Vec<Constructor>, methods: Vec<Method>) -> Item {
    Item::Class(Class {
        name: name.to_owned(),
        namespace: vec!["geo".to_owned()],
        is_abstract: false,
        is_polymorphic: false,
        destructor: Destructor::Public { is_virtual: false },
        constructors,
        methods,
        unsupported_members: Vec::new(),
        fields: Vec::new(),
        layout: None,
        user_copy_or_move: false,
        storage: AddressStorage::None,
        may_be_subclass: false,
        instance_of: None,
        location: loc(),
    })
}

fn ctor(params: Vec<Param>) -> Constructor {
    Constructor {
        params,
        noexcept: false,
        implicit: false,
        location: loc(),
    }
}

fn module(items: Vec<Item>) -> Module {
    Module {
        items,
        ..Module::new()
    }
}

/// The plan of a free function with one parameter: the parameter type if bound, the reason if skipped.
fn single_param(ty: QualType) -> Result<BridgeType, String> {
    let plan = check(&module(vec![
        class("Point", Vec::new(), Vec::new()),
        function(&[], "f", vec![param("x", ty)], q(Type::Void)),
    ]));
    match plan.functions.as_slice() {
        [f] => Ok(f.params[0].ty.clone()),
        [] => Err(plan
            .skipped
            .iter()
            .find(|s| s.name == "f")
            .map(|s| s.reason.clone())
            .unwrap_or_default()),
        _ => panic!("unexpected plan: {plan:?}"),
    }
}

fn free_return(ret: QualType) -> Result<Returns, String> {
    let plan = check(&module(vec![
        class("Point", Vec::new(), Vec::new()),
        function(&[], "f", Vec::new(), ret),
    ]));
    match plan.functions.as_slice() {
        [f] => Ok(f.returns.clone()),
        _ => Err(plan.skipped.iter().map(|s| s.reason.clone()).collect()),
    }
}

fn point_ref() -> TypeRef {
    TypeRef {
        rust_name: "Point".to_owned(),
        cpp_path: "::geo::Point".to_owned(),
    }
}

// ---- Type rules ------------------------------------------------------------------------------

#[test]
fn portable_integers_map_to_rust_integers() {
    assert_eq!(single_param(q(i32_ty())), Ok(BridgeType::Int(IntType::I32)));
    assert_eq!(
        single_param(q(int("unsigned char", "unsigned char", 1, false, false))),
        Ok(BridgeType::Int(IntType::U8))
    );
    assert_eq!(
        single_param(q(int("std::int64_t", "long long", 8, true, true))),
        Ok(BridgeType::Int(IntType::I64))
    );
    assert_eq!(
        single_param(q(int("char", "char", 1, true, false))),
        Ok(BridgeType::Char)
    );
}

#[test]
fn platform_dependent_integers_are_rejected() {
    for (spelling, builtin) in [
        ("long", "long"),
        ("std::size_t", "unsigned long"),
        ("long long", "long long"),
    ] {
        let reason = single_param(q(int(spelling, builtin, 8, true, false))).unwrap_err();
        assert!(reason.contains("fixed-width"), "{spelling}: {reason}");
    }
}

#[test]
fn pointers_need_ownership_annotations() {
    let reason = single_param(q(Type::Pointer {
        pointee: Box::new(q(i32_ty())),
    }))
    .unwrap_err();
    assert!(reason.contains("borrowed"), "{reason}");
}

#[test]
fn references_follow_the_type_table() {
    // const T& → &T
    assert_eq!(
        single_param(q(lref(konst(f64_ty())))),
        Ok(BridgeType::Ref {
            mutable: false,
            inner: Box::new(BridgeType::F64)
        })
    );
    // primitive T& → needs an annotation
    let reason = single_param(q(lref(q(f64_ty())))).unwrap_err();
    assert!(reason.contains("borrowed"), "{reason}");
    // class T& → Pin<&mut T>
    assert_eq!(
        single_param(q(lref(q(record("Point"))))),
        Ok(BridgeType::Ref {
            mutable: true,
            inner: Box::new(BridgeType::Class(point_ref()))
        })
    );
    // std::string& → Pin<&mut CxxString>
    assert_eq!(
        single_param(q(lref(q(Type::String)))),
        Ok(BridgeType::Ref {
            mutable: true,
            inner: Box::new(BridgeType::String)
        })
    );
    // T&& → rejected
    assert!(
        single_param(q(Type::RValueRef {
            referent: Box::new(q(i32_ty()))
        }))
        .is_err()
    );
}

#[test]
fn classes_and_strings_by_value() {
    assert!(single_param(q(record("Point"))).is_err());
    assert!(single_param(q(Type::String)).is_err());
    assert_eq!(
        free_return(q(record("Point"))),
        Ok(Returns::BoxedClass(point_ref()))
    );
    assert_eq!(free_return(q(Type::String)), Ok(Returns::OwnedString));
    assert_eq!(free_return(q(Type::Void)), Ok(Returns::Unit));
}

#[test]
fn unknown_records_are_rejected() {
    let reason = single_param(q(lref(konst(record("Elsewhere"))))).unwrap_err();
    assert!(reason.contains("is not defined"), "{reason}");
}

#[test]
fn unique_ptr_of_known_class_is_allowed() {
    let boxed = q(Type::UniquePtr {
        pointee: Box::new(q(record("Point"))),
    });
    assert_eq!(
        free_return(boxed.clone()),
        Ok(Returns::Value(BridgeType::UniquePtr(Box::new(
            BridgeType::Class(point_ref())
        ))))
    );
    assert!(single_param(boxed).is_ok());
}

#[test]
fn reference_returns_are_only_allowed_from_methods() {
    let point_ref_ty = q(lref(konst(record("Point"))));
    assert!(free_return(point_ref_ty.clone()).is_err());

    let plan = check(&module(vec![class(
        "Point",
        Vec::new(),
        vec![method("home", Vec::new(), point_ref_ty, true)],
    )]));
    let home = &plan.classes[0].methods[0];
    assert_eq!(
        home.returns,
        Returns::Value(BridgeType::Ref {
            mutable: false,
            inner: Box::new(BridgeType::Class(point_ref()))
        })
    );
}

#[test]
fn a_single_unsupported_param_skips_the_whole_function() {
    let plan = check(&module(vec![function(
        &[],
        "mix",
        vec![
            param("ok", q(i32_ty())),
            param(
                "bad",
                q(Type::Pointer {
                    pointee: Box::new(q(i32_ty())),
                }),
            ),
        ],
        q(Type::Void),
    )]));
    assert!(plan.functions.is_empty());
    assert_eq!(plan.skipped.len(), 1);
    assert!(
        plan.skipped[0].reason.contains("`bad`"),
        "{:?}",
        plan.skipped
    );
}

// ---- Classes and enums ----------------------------------------------------------------------

#[test]
fn methods_get_receivers_and_constructors_become_factories() {
    let plan = check(&module(vec![class(
        "Vehicle",
        vec![ctor(vec![param("wheels", q(i32_ty()))])],
        vec![
            method("wheels", Vec::new(), q(i32_ty()), true),
            method(
                "drive",
                vec![param("km", q(f64_ty()))],
                q(Type::Void),
                false,
            ),
        ],
    )]));
    let vehicle = &plan.classes[0];
    assert_eq!(vehicle.type_ref.cpp_path, "::geo::Vehicle");
    assert_eq!(vehicle.constructors[0].rust_name, "Vehicle_new");
    assert!(vehicle.constructors[0].needs_shim());
    assert!(matches!(
        &vehicle.methods[0].callee,
        Callee::Method {
            receiver_mutable: false,
            ..
        }
    ));
    assert!(matches!(
        &vehicle.methods[1].callee,
        Callee::Method {
            receiver_mutable: true,
            ..
        }
    ));
    assert!(vehicle.methods[0].fallible);
}

#[test]
fn abstract_classes_get_no_factories() {
    let mut item = class("Shape", vec![ctor(Vec::new())], Vec::new());
    if let Item::Class(c) = &mut item {
        c.is_abstract = true;
    }
    let plan = check(&module(vec![item]));
    assert!(plan.classes[0].constructors.is_empty());
    assert!(plan.skipped.iter().any(|s| s.reason.contains("abstract")));
}

#[test]
fn classes_without_constructors_get_a_note() {
    let plan = check(&module(vec![class("Point", Vec::new(), Vec::new())]));
    assert_eq!(plan.classes.len(), 1);
    assert!(plan.notes.iter().any(|n| n.name == "geo::Point"));
}

#[test]
fn an_implicit_constructor_is_bound_except_for_value_types() {
    let implicit = || Constructor {
        implicit: true,
        ..ctor(Vec::new())
    };
    let plan = check(&module(vec![class("Point", vec![implicit()], Vec::new())]));
    assert_eq!(plan.classes[0].constructors.len(), 1);
    assert!(plan.notes.is_empty(), "{:?}", plan.notes);

    let mut value = pt();
    if let Item::Class(c) = &mut value {
        c.constructors = vec![implicit()];
    }
    let plan = check(&module(vec![value]));
    assert!(plan.classes[0].value.is_some());
    assert!(plan.classes[0].constructors.is_empty());
}

#[test]
fn enums_use_their_underlying_type() {
    let plan = check(&module(vec![Item::Enum(Enum {
        name: "Level".to_owned(),
        namespace: vec!["io".to_owned()],
        scoped: true,
        underlying: int("std::uint8_t", "unsigned char", 1, false, true),
        variants: vec![EnumVariant {
            name: "High".to_owned(),
            value: 200,
        }],
        location: loc(),
    })]));
    assert_eq!(plan.enums[0].repr, IntType::U8);
    assert_eq!(plan.enums[0].type_ref.cpp_path, "::io::Level");
}

#[test]
fn unsupported_items_and_members_are_reported() {
    let mut item = class("Vehicle", Vec::new(), Vec::new());
    if let Item::Class(c) = &mut item {
        c.unsupported_members.push(Unsupported {
            construct: "field".to_owned(),
            name: "geo::Vehicle::count".to_owned(),
            reason: "alan".to_owned(),
            location: loc(),
        });
    }
    let plan = check(&module(vec![
        item,
        Item::Unsupported(Unsupported {
            construct: "variable".to_owned(),
            name: "g".to_owned(),
            reason: "variable".to_owned(),
            location: loc(),
        }),
    ]));
    let names: Vec<&str> = plan.skipped.iter().map(|s| s.name.as_str()).collect();
    assert!(names.contains(&"geo::Vehicle::count"), "{names:?}");
    assert!(names.contains(&"g"), "{names:?}");
}

// ---- Naming ----------------------------------------------------------------------------------

#[test]
fn overloads_get_type_suffixes() {
    let plan = check(&module(vec![
        function(
            &["geo"],
            "clamp",
            vec![param("v", q(i32_ty()))],
            q(i32_ty()),
        ),
        function(
            &["geo"],
            "clamp",
            vec![param("v", q(f64_ty()))],
            q(f64_ty()),
        ),
        function(&["geo"], "only", Vec::new(), q(Type::Void)),
    ]));
    let names: Vec<&str> = plan
        .functions
        .iter()
        .map(|f| f.rust_name.as_str())
        .collect();
    assert_eq!(names, ["clamp_i32", "clamp_f64", "only"]);
}

#[test]
fn same_name_in_different_namespaces_gets_a_prefix() {
    let plan = check(&module(vec![
        function(&["geo"], "length", Vec::new(), q(f64_ty())),
        function(&["physics"], "length", Vec::new(), q(f64_ty())),
    ]));
    let names: Vec<&str> = plan
        .functions
        .iter()
        .map(|f| f.rust_name.as_str())
        .collect();
    assert_eq!(names, ["geo_length", "physics_length"]);
}

#[test]
fn rust_keywords_are_escaped_and_unnamed_params_are_numbered() {
    let plan = check(&module(vec![function(
        &[],
        "type",
        vec![
            param("move", q(i32_ty())),
            Param {
                name: None,
                ty: q(i32_ty()),
            },
        ],
        q(Type::Void),
    )]));
    let f = &plan.functions[0];
    assert_eq!(f.rust_name, "type_");
    assert!(matches!(&f.callee, Callee::Free { cpp_name, .. } if cpp_name == "type"));
    let params: Vec<&str> = f.params.iter().map(|p| p.rust_name.as_str()).collect();
    assert_eq!(params, ["move_", "arg1"]);
}

#[test]
fn type_names_colliding_across_namespaces_are_prefixed() {
    let mut physics = class("Vehicle", Vec::new(), Vec::new());
    if let Item::Class(c) = &mut physics {
        c.namespace = vec!["physics".to_owned()];
    }
    let plan = check(&module(vec![
        class("Vehicle", Vec::new(), Vec::new()),
        physics,
    ]));
    let names: Vec<&str> = plan
        .classes
        .iter()
        .map(|c| c.type_ref.rust_name.as_str())
        .collect();
    assert_eq!(names, ["GeoVehicle", "PhysicsVehicle"]);
}

// ---- Ownership annotations (Milestone 3) ----------------------------------------------------

fn ptr(pointee: QualType) -> QualType {
    q(Type::Pointer {
        pointee: Box::new(pointee),
    })
}

fn vector(element: Type) -> Type {
    Type::Vector {
        element: Box::new(q(element)),
    }
}

fn char_ty() -> Type {
    int("char", "char", 1, true, false)
}

fn with_dtor(mut item: Item, destructor: Destructor, polymorphic: bool) -> Item {
    if let Item::Class(c) = &mut item {
        c.destructor = destructor;
        c.is_polymorphic = polymorphic;
    }
    item
}

fn point_ty() -> BridgeType {
    BridgeType::Class(point_ref())
}

fn reference(mutable: bool, inner: BridgeType) -> BridgeType {
    BridgeType::Ref {
        mutable,
        inner: Box::new(inner),
    }
}

/// The free function `f(x)`, with the parameter `x` annotated `borrowed`.
fn borrowed_param(ty: QualType) -> Result<ParamPlan, String> {
    let plan = check_with(
        &module(vec![
            class("Point", Vec::new(), Vec::new()),
            function(&[], "f", vec![param("x", ty)], q(Type::Void)),
        ]),
        "[functions.\"f\".params]\nx = \"borrowed\"\n",
    )
    .unwrap();
    match plan.functions.as_slice() {
        [f] => {
            assert!(
                plan.annotation_warnings.is_empty(),
                "{:?}",
                plan.annotation_warnings
            );
            Ok(f.params[0].clone())
        }
        _ => Err(plan.skipped[0].reason.clone()),
    }
}

#[test]
fn borrowed_pointer_params_become_references_passed_by_address() {
    let cases = [
        (ptr(konst(record("Point"))), reference(false, point_ty())),
        (ptr(q(record("Point"))), reference(true, point_ty())),
        (ptr(konst(f64_ty())), reference(false, BridgeType::F64)),
        (ptr(q(f64_ty())), reference(true, BridgeType::F64)),
        (ptr(q(Type::String)), reference(true, BridgeType::String)),
        (
            ptr(konst(vector(i32_ty()))),
            reference(
                false,
                BridgeType::Vector(Box::new(BridgeType::Int(IntType::I32))),
            ),
        ),
    ];
    for (ty, expected) in cases {
        let bound = borrowed_param(ty.clone()).unwrap();
        assert_eq!(bound.ty, expected, "{ty:?}");
        assert_eq!(bound.pass, Pass::AddressOf, "{ty:?}");
    }
}

#[test]
fn borrowed_mutable_primitive_refs_become_mut_refs_without_a_shim() {
    let bound = borrowed_param(q(lref(q(f64_ty())))).unwrap();
    assert_eq!(bound.ty, reference(true, BridgeType::F64));
    assert_eq!(bound.pass, Pass::Direct);
}

#[test]
fn some_pointers_stay_rejected_even_when_annotated() {
    for (ty, needle) in [
        (ptr(q(Type::Void)), "void*"),
        (ptr(konst(char_ty())), "C string"),
        (ptr(ptr(q(i32_ty()))), "T**"),
        (ptr(q(record("Elsewhere"))), "is not defined"),
    ] {
        let reason = borrowed_param(ty).unwrap_err();
        assert!(reason.contains(needle), "{needle}: {reason}");
    }
}

#[test]
fn unannotated_pointers_produce_suggestions() {
    let plan = check(&module(vec![
        class("Point", Vec::new(), Vec::new()),
        function(
            &["geo"],
            "link",
            vec![
                param("a", ptr(konst(record("Point")))),
                param("out", q(lref(q(f64_ty())))),
            ],
            q(Type::Void),
        ),
    ]));
    assert!(plan.functions.is_empty());
    let targets: Vec<&SuggestionTarget> = plan.suggestions.iter().map(|s| &s.target).collect();
    assert_eq!(
        targets,
        [
            &SuggestionTarget::Param {
                name: "a".to_owned(),
                slice_lengths: Vec::new(),
            },
            &SuggestionTarget::Param {
                name: "out".to_owned(),
                slice_lengths: Vec::new(),
            },
        ]
    );
    assert_eq!(plan.suggestions[0].key, "geo::link");
    assert_eq!(plan.suggestions[0].cpp_type, "const geo::Point*");
    assert_eq!(
        plan.suggestions[0].signature,
        "geo::link(const geo::Point* a, double& out)"
    );
}

#[test]
fn no_suggestions_when_an_annotation_would_not_help() {
    // Since M5, `int* p, long n` can be bound with `p = { slice = "n" }` (see
    // `pointer_next_to_an_integer_suggests_a_slice`); a pointer to an unknown class, however, cannot
    // be a slice, and no other annotation fixes `long` either.
    let plan = check(&module(vec![function(
        &[],
        "f",
        vec![
            param("p", ptr(q(record("Unknown")))),
            param("n", q(int("long", "long", 8, true, false))),
        ],
        q(Type::Void),
    )]));
    assert!(plan.functions.is_empty());
    assert!(plan.suggestions.is_empty(), "{:?}", plan.suggestions);
}

/// The free function `geo::make()` or the method `Point::get()`, with the given return annotation.
fn annotated_return(
    ret: QualType,
    annotation: Option<&str>,
    method_const: Option<bool>,
    point: Item,
) -> Result<FunctionPlan, String> {
    let (items, key) = match method_const {
        None => (
            vec![point, function(&["geo"], "make", Vec::new(), ret)],
            "geo::make",
        ),
        Some(is_const) => {
            let mut point = point;
            if let Item::Class(c) = &mut point {
                c.methods.push(method("get", Vec::new(), ret, is_const));
            }
            (vec![point], "geo::Point::get")
        }
    };
    let toml = annotation.map_or_else(String::new, |a| {
        format!("[functions.\"{key}\"]\nreturns = \"{a}\"\n")
    });
    let plan = check_with(&module(items), &toml).unwrap();
    let bound = plan
        .functions
        .first()
        .or_else(|| plan.classes.first().and_then(|c| c.methods.first()));
    match bound {
        Some(f) => Ok(f.clone()),
        None => Err(plan
            .skipped
            .iter()
            .map(|s| s.reason.clone())
            .collect::<Vec<_>>()
            .join(" | ")),
    }
}

fn plain_point() -> Item {
    class("Point", Vec::new(), Vec::new())
}

#[test]
fn owned_pointer_returns_become_unique_ptrs() {
    let bound =
        annotated_return(ptr(q(record("Point"))), Some("owned"), None, plain_point()).unwrap();
    assert_eq!(bound.returns, Returns::OwnedPointer(point_ty()));
    assert!(bound.needs_shim());
    let bound = annotated_return(ptr(q(Type::String)), Some("owned"), None, plain_point()).unwrap();
    assert_eq!(bound.returns, Returns::OwnedPointer(BridgeType::String));
}

#[test]
fn owned_is_rejected_where_it_cannot_be_honoured() {
    for (ret, needle) in [
        (ptr(konst(record("Point"))), "const T*"),
        (ptr(q(i32_ty())), "UniquePtr<primitive>"),
        (q(lref(konst(record("Point")))), "returned reference"),
    ] {
        let reason = annotated_return(ret, Some("owned"), Some(true), plain_point()).unwrap_err();
        assert!(reason.contains(needle), "{needle}: {reason}");
    }
}

#[test]
fn owned_pointer_returns_check_the_destructor() {
    let ret = || ptr(q(record("Point")));
    let cases = [
        (Destructor::NotPublic, false, Some("is not public")),
        (Destructor::Deleted, false, Some("is deleted")),
        (
            Destructor::Public { is_virtual: false },
            true,
            Some("is not virtual"),
        ),
        (Destructor::Public { is_virtual: true }, true, None),
        (Destructor::Public { is_virtual: false }, false, None),
    ];
    for (destructor, polymorphic, rejection) in cases {
        let point = with_dtor(plain_point(), destructor, polymorphic);
        let result = annotated_return(ret(), Some("owned"), None, point);
        match rejection {
            Some(needle) => {
                let reason = result.unwrap_err();
                assert!(reason.contains(needle), "{destructor:?}: {reason}");
            }
            None => assert!(result.is_ok(), "{destructor:?}: {result:?}"),
        }
    }
}

#[test]
fn borrowed_pointer_returns_from_methods_follow_the_receiver() {
    let cases = [
        (ptr(q(record("Point"))), false, true),
        (ptr(q(record("Point"))), true, false),
        (ptr(konst(record("Point"))), false, false),
    ];
    for (ret, method_const, mutable) in cases {
        let bound =
            annotated_return(ret, Some("borrowed"), Some(method_const), plain_point()).unwrap();
        assert_eq!(
            bound.returns,
            Returns::BorrowedPointer {
                mutable,
                inner: point_ty()
            }
        );
        assert!(bound.fallible, "the null check can always return `Err`");
        assert!(bound.needs_shim());
    }
}

#[test]
fn borrowed_returns_are_rejected_for_free_functions() {
    let reason = annotated_return(
        ptr(q(record("Point"))),
        Some("borrowed"),
        None,
        plain_point(),
    )
    .unwrap_err();
    assert!(reason.contains("only on methods"), "{reason}");
}

#[test]
fn borrowed_mutable_primitive_ref_returns() {
    let ret = || q(lref(q(f64_ty())));
    let bound = annotated_return(ret(), Some("borrowed"), Some(false), plain_point()).unwrap();
    assert_eq!(
        bound.returns,
        Returns::Value(reference(true, BridgeType::F64))
    );
    assert!(annotated_return(ret(), Some("borrowed"), Some(true), plain_point()).is_err());
    assert!(annotated_return(ret(), None, Some(false), plain_point()).is_err());
}

/// The method `Point::pick(params) -> ret`, with the given return annotation.
fn annotated_pick(
    params: Vec<Param>,
    ret: QualType,
    is_const: bool,
    annotation: Option<&str>,
) -> BridgePlan {
    let point = class(
        "Point",
        Vec::new(),
        vec![method("pick", params, ret, is_const)],
    );
    let toml = annotation.map_or_else(String::new, |a| {
        format!("[functions.\"geo::Point::pick\"]\nreturns = \"{a}\"\n")
    });
    check_with(&module(vec![point]), &toml).unwrap()
}

/// Is `Point::pick(params) -> ret` bound without an annotation?
fn pick_is_bound(params: Vec<Param>, ret: QualType, is_const: bool) -> bool {
    !annotated_pick(params, ret, is_const, None).classes[0]
        .methods
        .is_empty()
}

#[test]
fn a_reference_return_next_to_a_reference_parameter_is_ambiguous() {
    let const_point = || q(lref(konst(record("Point"))));
    let const_double = || q(lref(konst(f64_ty())));
    let const_string = || q(lref(konst(Type::String)));
    let const_vector = || q(lref(konst(vector(i32_ty()))));

    // C++ may return the parameter itself, or something inside it.
    for (parameter, ret) in [
        (const_point(), const_point()),
        (const_double(), const_double()),
        (const_string(), const_string()),
        (const_point(), const_double()),
        (const_point(), const_string()),
        (const_vector(), q(lref(konst(i32_ty())))),
        (q(lref(q(record("Point")))), const_point()),
    ] {
        let params = vec![param("x", parameter.clone())];
        assert!(
            !pick_is_bound(params, ret.clone(), true),
            "{parameter:?} -> {ret:?}"
        );
    }
    // A mutable return may only be a mutable parameter.
    let mut_point = || q(lref(q(record("Point"))));
    assert!(!pick_is_bound(
        vec![param("x", mut_point())],
        mut_point(),
        false
    ));
}

#[test]
fn a_reference_return_that_cannot_be_a_parameter_is_bound() {
    let const_point = || q(lref(konst(record("Point"))));
    let mut_point = || q(lref(q(record("Point"))));
    let const_double = || q(lref(konst(f64_ty())));

    // No reference parameter; by value; a compound assignment operator's signature; a number
    // cannot contain an object, and is not another number.
    for (params, ret, is_const) in [
        (Vec::new(), const_point(), true),
        (vec![param("i", q(i32_ty()))], const_point(), true),
        (vec![param("o", const_point())], mut_point(), false),
        (vec![param("x", const_double())], const_point(), true),
        (
            vec![param("i", q(lref(konst(i32_ty()))))],
            const_double(),
            true,
        ),
    ] {
        assert!(
            pick_is_bound(params.clone(), ret.clone(), is_const),
            "{params:?} -> {ret:?}"
        );
    }
}

#[test]
fn an_ambiguous_reference_return_is_bound_when_it_is_declared_borrowed() {
    let params = || vec![param("x", q(lref(konst(f64_ty()))))];
    let ret = || q(lref(konst(f64_ty())));

    let plan = annotated_pick(params(), ret(), true, None);
    assert!(plan.classes[0].methods.is_empty());
    let reason = &plan.skipped[0].reason;
    assert!(reason.contains("may be a parameter"), "{reason}");
    assert_eq!(plan.suggestions.len(), 1);
    assert_eq!(
        plan.suggestions[0].target,
        SuggestionTarget::Return {
            options: vec![ReturnAnnotation::Borrowed]
        }
    );

    let plan = annotated_pick(params(), ret(), true, Some("borrowed"));
    assert_eq!(
        plan.classes[0].methods[0].returns,
        Returns::Value(reference(false, BridgeType::F64))
    );
    assert_eq!(plan.assumptions.len(), 1);
    assert!(plan.annotation_warnings.is_empty());

    // Where there is no doubt, the annotation is unnecessary, as before.
    let plan = annotated_pick(Vec::new(), ret(), true, Some("borrowed"));
    assert_eq!(plan.annotation_warnings.len(), 1);
}

#[test]
fn an_annotation_needed_by_one_overload_is_not_unnecessary() {
    let sample = || param("x", q(lref(konst(f64_ty()))));
    let point = class(
        "Point",
        Vec::new(),
        vec![
            method("pick", vec![sample()], q(lref(konst(f64_ty()))), true),
            method(
                "pick",
                vec![sample(), param("dt", q(f64_ty()))],
                q(f64_ty()),
                true,
            ),
        ],
    );
    let toml = "[functions.\"geo::Point::pick\"]\nreturns = \"borrowed\"\n";
    let plan = check_with(&module(vec![point]), toml).unwrap();
    assert_eq!(plan.classes[0].methods.len(), 2);
    assert!(
        plan.annotation_warnings.is_empty(),
        "{:?}",
        plan.annotation_warnings
    );
}

#[test]
fn slices_and_borrowed_pointers_make_a_reference_return_ambiguous_too() {
    for annotation in ["\"borrowed\"", "{ slice = \"n\" }"] {
        let pick = method(
            "pick",
            vec![
                param("p", ptr(konst(f64_ty()))),
                param("n", q(int("uint32_t", "unsigned int", 4, false, true))),
            ],
            q(lref(konst(f64_ty()))),
            true,
        );
        let point = class("Point", Vec::new(), vec![pick]);
        let toml = format!("[functions.\"geo::Point::pick\".params]\np = {annotation}\n");
        let plan = check_with(&module(vec![point]), &toml).unwrap();
        assert!(plan.classes[0].methods.is_empty(), "{annotation}");
    }
}

#[test]
fn skipped_functions_are_listed_and_not_bound() {
    let items = || {
        vec![
            class(
                "Point",
                vec![ctor(Vec::new())],
                vec![method("undefined", Vec::new(), q(f64_ty()), true)],
            ),
            function(
                &["geo"],
                "f",
                vec![param("p", ptr(q(f64_ty())))],
                q(Type::Void),
            ),
        ]
    };
    let toml = "[functions.\"geo::Point::undefined\"]\nskip = true\n\n\
                [functions.\"geo::Point::Point\"]\nskip = true\n\n\
                [functions.\"geo::f\"]\nskip = true\n";
    let plan = check_with(&module(items()), toml).unwrap();
    assert!(plan.functions.is_empty());
    assert!(plan.classes[0].methods.is_empty());
    assert!(plan.classes[0].constructors.is_empty());
    let names: Vec<&str> = plan.skipped.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "geo::Point (constructor #1)",
            "geo::Point::undefined",
            "geo::f"
        ]
    );
    for skipped in &plan.skipped {
        assert!(skipped.reason.contains("skip = true"), "{}", skipped.reason);
    }
    // Nothing is left to annotate, and no promise was made.
    assert!(plan.suggestions.is_empty());
    assert!(plan.assumptions.is_empty());

    // A name that is not in the header is still an error.
    let errors =
        check_with(&module(items()), "[functions.\"geo::nope\"]\nskip = true\n").unwrap_err();
    assert!(errors[0].message.contains("geo::nope"));
}

#[test]
fn return_suggestions_offer_only_meaningful_options() {
    let options = |ret: QualType, method_const: Option<bool>| {
        let mut items = vec![plain_point()];
        match method_const {
            None => items.push(function(&["geo"], "make", Vec::new(), ret)),
            Some(is_const) => {
                if let Item::Class(c) = &mut items[0] {
                    c.methods.push(method("get", Vec::new(), ret, is_const));
                }
            }
        }
        let plan = check(&module(items));
        plan.suggestions
            .iter()
            .map(|s| match &s.target {
                SuggestionTarget::Return { options } => options.clone(),
                _ => panic!("no parameter suggestion was expected"),
            })
            .collect::<Vec<_>>()
    };
    use ReturnAnnotation::{Borrowed, Owned};
    assert_eq!(options(ptr(q(record("Point"))), None), [vec![Owned]]);
    assert_eq!(
        options(ptr(q(record("Point"))), Some(false)),
        [vec![Owned, Borrowed]]
    );
    assert_eq!(options(ptr(q(f64_ty())), Some(true)), [vec![Borrowed]]);
    assert!(options(ptr(konst(record("Point"))), None).is_empty());
}

#[test]
fn vectors_follow_the_type_table() {
    let i32_vec = || BridgeType::Vector(Box::new(BridgeType::Int(IntType::I32)));
    assert_eq!(
        single_param(q(lref(konst(vector(i32_ty()))))),
        Ok(reference(false, i32_vec()))
    );
    assert_eq!(
        single_param(q(lref(q(vector(f64_ty()))))),
        Ok(reference(
            true,
            BridgeType::Vector(Box::new(BridgeType::F64))
        ))
    );
    assert_eq!(
        single_param(q(lref(konst(vector(record("Point")))))),
        Ok(reference(false, BridgeType::Vector(Box::new(point_ty()))))
    );
    assert!(single_param(q(vector(i32_ty()))).is_err());
    assert_eq!(
        free_return(q(vector(Type::String))),
        Ok(Returns::OwnedVector(BridgeType::String))
    );
    for (element, needle) in [
        (Type::Bool, "bit-packed"),
        (vector(i32_ty()), "element"),
        (char_ty(), "element"),
    ] {
        let reason = single_param(q(lref(konst(vector(element))))).unwrap_err();
        assert!(reason.contains(needle), "{needle}: {reason}");
    }
}

#[test]
fn classes_that_cannot_be_deleted_get_no_unique_ptrs() {
    let guarded = || {
        with_dtor(
            class("Point", vec![ctor(Vec::new())], Vec::new()),
            Destructor::NotPublic,
            false,
        )
    };
    let plan = check(&module(vec![guarded()]));
    assert!(plan.classes[0].constructors.is_empty());
    assert!(
        plan.skipped
            .iter()
            .any(|s| s.reason.contains("is not public")),
        "{:?}",
        plan.skipped
    );
    for ret in [
        q(record("Point")),
        q(Type::UniquePtr {
            pointee: Box::new(q(record("Point"))),
        }),
        q(vector(record("Point"))),
    ] {
        let plan = check(&module(vec![
            guarded(),
            function(&[], "f", Vec::new(), ret.clone()),
        ]));
        assert!(plan.functions.is_empty(), "{ret:?}");
    }
    // Using it by reference does not need deleting.
    let plan = check(&module(vec![
        guarded(),
        function(
            &[],
            "g",
            vec![param("p", q(lref(konst(record("Point")))))],
            q(Type::Void),
        ),
    ]));
    assert_eq!(plan.functions.len(), 1);
}

#[test]
fn constructor_params_are_annotated_with_the_constructor_name() {
    let plan = check_with(
        &module(vec![class(
            "Point",
            vec![ctor(vec![param("origin", ptr(konst(record("Point"))))])],
            Vec::new(),
        )]),
        "[functions.\"geo::Point::Point\".params]\norigin = \"borrowed\"\n",
    )
    .unwrap();
    assert_eq!(plan.classes[0].constructors.len(), 1);
    assert_eq!(
        plan.classes[0].constructors[0].params[0].pass,
        Pass::AddressOf
    );
}

#[test]
fn used_annotations_become_assumptions_with_file_name_only() {
    let plan = check_with(
        &module(vec![
            plain_point(),
            function(
                &["geo"],
                "make",
                vec![param("seed", ptr(konst(record("Point"))))],
                ptr(q(record("Point"))),
            ),
        ]),
        "[functions.\"geo::make\"]\nreturns = \"owned\"\n\n[functions.\"geo::make\".params]\nseed = \"borrowed\"\n",
    )
    .unwrap();
    let summary: Vec<(&str, &str, &str)> = plan
        .assumptions
        .iter()
        .map(|a| (a.subject.as_str(), a.annotation.as_str(), a.origin.as_str()))
        .collect();
    assert_eq!(
        summary,
        [
            ("parameter `seed`", "borrowed", "ferrobridge.toml:5"),
            ("return", "owned", "ferrobridge.toml:2"),
        ]
    );
    assert!(plan.assumptions[1].promise.contains("delete"));
}

#[test]
fn annotations_that_match_nothing_are_errors() {
    let items = || {
        vec![
            class("Point", vec![ctor(Vec::new())], Vec::new()),
            function(&["geo"], "f", vec![param("a", q(i32_ty()))], q(Type::Void)),
            function(&["geo"], "f", vec![param("b", q(f64_ty()))], q(Type::Void)),
        ]
    };
    let errors = check_with(
        &module(items()),
        r#"[functions."geo::g"]
returns = "owned"

[functions."geo::f".params]
c = "borrowed"

[functions."geo::Point::Point"]
returns = "owned"
"#,
    )
    .unwrap_err();
    let shown: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert_eq!(shown.len(), 3, "{shown:#?}");
    assert!(shown[0].starts_with("ferrobridge.toml:8: "), "{shown:#?}");
    assert!(shown[0].contains("constructor"), "{shown:#?}");
    assert!(shown[1].starts_with("ferrobridge.toml:5: "), "{shown:#?}");
    assert!(shown[1].contains("`a`, `b`"), "{shown:#?}");
    assert!(shown[2].starts_with("ferrobridge.toml:1: "), "{shown:#?}");
    assert!(shown[2].contains("was not found"), "{shown:#?}");

    // A parameter name found in one overload is not an error.
    assert!(
        check_with(
            &module(items()),
            "[functions.\"geo::f\".params]\nb = \"borrowed\"\n"
        )
        .is_ok()
    );
}

#[test]
fn unnecessary_annotations_are_warnings() {
    let plan = check_with(
        &module(vec![function(
            &["geo"],
            "f",
            vec![param("x", q(i32_ty()))],
            q(f64_ty()),
        )]),
        "[functions.\"geo::f\"]\nreturns = \"owned\"\n[functions.\"geo::f\".params]\nx = \"borrowed\"\n",
    )
    .unwrap();
    assert_eq!(plan.functions.len(), 1);
    assert!(plan.assumptions.is_empty());
    let shown: Vec<String> = plan
        .annotation_warnings
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(shown.len(), 2, "{shown:#?}");
    assert!(
        shown
            .iter()
            .all(|w| w.contains("does not need an annotation")),
        "{shown:#?}"
    );
}

// ---- The `suggest` draft --------------------------------------------------------------------

/// Enables the first option for every table and key (the options are alternatives for the same key).
fn uncomment_first_choices(draft: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut table = String::new();
    draft
        .lines()
        .map(|line| {
            if line.starts_with('[') {
                table = line.to_owned();
                return line.to_owned();
            }
            let Some(value) = line.strip_prefix("# ") else {
                return line.to_owned();
            };
            let Some((key, _)) = value.split_once(" = ") else {
                return line.to_owned();
            };
            // The examples in the annotation header (`#   { slice = "n" } ...`) are not keys.
            if key.is_empty() || key.contains(' ') {
                return line.to_owned();
            }
            let is_assignment =
                value.contains(" = \"") || value.contains(" = {") || value.ends_with(" = false");
            if !is_assignment || !seen.insert((table.clone(), key.to_owned())) {
                return line.to_owned();
            }
            value.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn suggestion_draft_is_valid_toml_that_binds_once_uncommented() {
    let items = || {
        let mut point = plain_point();
        if let Item::Class(c) = &mut point {
            c.methods.push(method(
                "attach",
                vec![param("target", ptr(q(record("Point"))))],
                q(Type::Void),
                false,
            ));
            c.methods.push(method(
                "attach",
                vec![
                    param("target", ptr(q(record("Point")))),
                    param("weight", q(lref(q(f64_ty())))),
                ],
                q(Type::Void),
                false,
            ));
            c.methods
                .push(method("child", Vec::new(), ptr(q(record("Point"))), false));
        }
        vec![point]
    };
    let plan = check(&module(items()));
    assert!(plan.classes[0].methods.is_empty());
    let draft = render_suggestions(&plan);

    // The values are comments: the draft as is promises nothing.
    let as_is = Annotations::from_toml_str(&draft, "ferrobridge.toml").unwrap();
    assert!(
        as_is
            .functions
            .values()
            .all(|f| f.returns.is_none() && f.params.is_empty())
    );
    // Overloads are merged into a single table.
    assert_eq!(
        draft
            .matches("[functions.\"geo::Point::attach\".params]")
            .count(),
        1,
        "{draft}"
    );
    assert!(draft.contains("# returns = \"owned\""), "{draft}");
    assert!(draft.contains("# returns = \"borrowed\""), "{draft}");

    let filled = uncomment_first_choices(&draft);
    let plan = check_with(&module(items()), &filled).unwrap();
    assert_eq!(plan.classes[0].methods.len(), 3, "{filled}");
    assert!(plan.suggestions.is_empty());
}

#[test]
fn empty_suggestion_draft_says_so() {
    let plan = check(&module(vec![plain_point()]));
    assert_eq!(
        render_suggestions(&plan),
        "# Nothing needs an annotation.\n"
    );
}

#[test]
fn an_annotation_shared_by_overloads_is_warned_about() {
    let items = vec![
        plain_point(),
        function(
            &["geo"],
            "attach",
            vec![param("w", ptr(q(record("Point"))))],
            q(Type::Void),
        ),
        function(
            &["geo"],
            "attach",
            vec![
                param("w", ptr(q(record("Point")))),
                param("keep", q(Type::Bool)),
            ],
            q(Type::Void),
        ),
    ];
    let plan = check_with(
        &module(items),
        "[functions.\"geo::attach\".params]\nw = \"borrowed\"\n",
    )
    .unwrap();
    assert_eq!(plan.functions.len(), 2);
    let shown: Vec<String> = plan
        .annotation_warnings
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(shown.len(), 1, "{shown:#?}");
    assert!(shown[0].starts_with("ferrobridge.toml:1: "), "{shown:#?}");
    assert!(
        shown[0].contains("geo::attach(geo::Point* w, bool keep)"),
        "{shown:#?}"
    );
}

// ---- Slice annotations (Milestone 5) --------------------------------------------------------

fn u8_ty() -> Type {
    int("uint8_t", "unsigned char", 1, false, true)
}

fn size_ty() -> Type {
    int("size_t", "unsigned long", 8, false, false)
}

fn float_ty() -> Type {
    Type::Float {
        spelling: "float".to_owned(),
        size_bytes: 4,
    }
}

fn slice(mutable: bool, element: BridgeType) -> BridgeType {
    BridgeType::Slice {
        mutable,
        element: Box::new(element),
    }
}

/// The free function `f(params)` and a parameter annotation table for it.
fn check_slice(params: Vec<Param>, table: &str) -> Result<BridgePlan, Vec<AnnotationIssue>> {
    check_with(
        &module(vec![function(&[], "f", params, q(Type::Void))]),
        &format!("[functions.\"f\".params]\n{table}"),
    )
}

#[test]
fn slice_annotation_turns_pointer_and_length_into_one_slice() {
    let plan = check_slice(
        vec![param("p", ptr(konst(u8_ty()))), param("len", q(u8_ty()))],
        "p = { slice = \"len\" }\n",
    )
    .unwrap();
    let f = &plan.functions[0];
    assert_eq!(
        f.params.len(),
        1,
        "the length must leave the Rust signature"
    );
    assert_eq!(f.params[0].rust_name, "p");
    assert_eq!(f.params[0].ty, slice(false, BridgeType::Int(IntType::U8)));
    assert_eq!(f.params[0].pass, Pass::Slice);
    assert_eq!(
        f.lengths,
        vec![LengthParam {
            position: 1,
            slice: 0,
            cpp_type: "unsigned char".to_owned(),
        }]
    );
    assert!(f.needs_shim());
    let assumption = &plan.assumptions[0];
    assert_eq!(assumption.subject, "parameter `p`");
    assert_eq!(assumption.annotation, "{ slice = \"len\" }");
    assert!(
        assumption.promise.contains("array of `len` elements"),
        "{assumption:?}"
    );
    assert_eq!(assumption.origin, "ferrobridge.toml:2");
}

#[test]
fn mutable_slices_and_lengths_rust_cannot_name() {
    // `size_t` can be a length because it is never visible to Rust; `float*` → `&mut [f32]`.
    let plan = check_slice(
        vec![
            param("n", q(size_ty())),
            param("seed", q(i32_ty())),
            param("out", ptr(q(float_ty()))),
        ],
        "out = { slice = \"n\" }\n",
    )
    .unwrap();
    let f = &plan.functions[0];
    let names: Vec<&str> = f.params.iter().map(|p| p.rust_name.as_str()).collect();
    assert_eq!(names, ["seed", "out"]);
    assert_eq!(f.params[1].ty, slice(true, BridgeType::F32));
    assert_eq!(
        f.lengths,
        vec![LengthParam {
            position: 0,
            slice: 1,
            cpp_type: "unsigned long".to_owned(),
        }]
    );
}

#[test]
fn invalid_slice_annotations_are_errors_with_lines() {
    let p_u8 = || param("p", ptr(konst(u8_ty())));
    let cases: Vec<(Vec<Param>, &str, &str)> = vec![
        (
            vec![p_u8()],
            "p = { slice = \"len\" }\n",
            "has no parameter named `len`",
        ),
        (
            vec![p_u8(), param("len", q(f64_ty()))],
            "p = { slice = \"len\" }\n",
            "integer",
        ),
        (
            vec![p_u8(), param("len", q(u8_ty()))],
            "p = { slice = \"p\" }\n",
            "itself",
        ),
        (
            vec![
                param("p", ptr(konst(record("Point")))),
                param("n", q(i32_ty())),
            ],
            "p = { slice = \"n\" }\n",
            "numbers",
        ),
        (
            vec![param("p", ptr(konst(char_ty()))), param("n", q(i32_ty()))],
            "p = { slice = \"n\" }\n",
            "uint8_t",
        ),
        (
            vec![param("p", q(i32_ty())), param("n", q(i32_ty()))],
            "p = { slice = \"n\" }\n",
            "pointer",
        ),
        (
            vec![
                p_u8(),
                param("q", ptr(konst(u8_ty()))),
                param("n", q(i32_ty())),
            ],
            "p = { slice = \"n\" }\nq = { slice = \"n\" }\n",
            "two separate",
        ),
        (
            vec![p_u8(), param("n", q(i32_ty()))],
            "p = { slice = \"n\" }\nn = \"borrowed\"\n",
            "length parameter",
        ),
    ];
    for (params, table, needle) in cases {
        let errors = check_slice(params, table).unwrap_err();
        let shown: Vec<String> = errors.iter().map(ToString::to_string).collect();
        assert!(
            shown
                .iter()
                .any(|e| e.starts_with("ferrobridge.toml:") && e.contains(needle)),
            "{table}: `{needle}` was expected: {shown:#?}"
        );
    }
}

#[test]
fn pointer_next_to_an_integer_suggests_a_slice() {
    let plan = check(&module(vec![function(
        &[],
        "crc",
        vec![
            param("buf", ptr(konst(u8_ty()))),
            param("size", q(size_ty())),
            param("flag", q(Type::Bool)),
        ],
        q(Type::Void),
    )]));
    assert_eq!(
        plan.suggestions[0].target,
        SuggestionTarget::Param {
            name: "buf".to_owned(),
            slice_lengths: vec!["size".to_owned()],
        }
    );
    let draft = render_suggestions(&plan);
    assert!(draft.contains("# buf = \"borrowed\""), "{draft}");
    assert!(draft.contains("# buf = { slice = \"size\" }"), "{draft}");
    // No slice is suggested for a class pointer.
    let plan = check(&module(vec![
        plain_point(),
        function(
            &[],
            "g",
            vec![
                param("p", ptr(konst(record("Point")))),
                param("n", q(i32_ty())),
            ],
            q(Type::Void),
        ),
    ]));
    assert_eq!(
        plan.suggestions[0].target,
        SuggestionTarget::Param {
            name: "p".to_owned(),
            slice_lengths: Vec::new(),
        }
    );
}

// ---- Constants (Milestone 5) ----------------------------------------------------------------

fn constant(ns: &[&str], name: &str, ty: Type, value: ConstantValue) -> Item {
    Item::Constant(ferrobridge_ir::Constant {
        name: name.to_owned(),
        namespace: ns.iter().map(|s| (*s).to_owned()).collect(),
        ty,
        value,
        location: loc(),
    })
}

#[test]
fn constants_get_rust_types_and_keep_their_values() {
    let i8_ty = int("int8_t", "signed char", 1, true, true);
    let u64_ty = int("uint64_t", "unsigned long long", 8, false, true);
    let plan = check(&module(vec![
        constant(&[], "WGS84_A", f64_ty(), ConstantValue::Float(6_378_137.0)),
        constant(
            &[],
            "GRAVITY",
            float_ty(),
            ConstantValue::Float(9.806_650_161_743_164),
        ),
        constant(&[], "OFFSET", i8_ty.clone(), ConstantValue::Signed(-5)),
        constant(&[], "ALL", u64_ty, ConstantValue::Unsigned(u64::MAX)),
        constant(&[], "ON", Type::Bool, ConstantValue::Bool(true)),
        constant(&[], "LETTER", char_ty(), ConstantValue::Signed(65)),
    ]));
    let summary: Vec<(&str, &BridgeType, ConstantValue)> = plan
        .constants
        .iter()
        .map(|c| (c.rust_name.as_str(), &c.ty, c.value))
        .collect();
    assert_eq!(
        summary,
        [
            (
                "WGS84_A",
                &BridgeType::F64,
                ConstantValue::Float(6_378_137.0)
            ),
            (
                "GRAVITY",
                &BridgeType::F32,
                ConstantValue::Float(9.806_650_161_743_164)
            ),
            (
                "OFFSET",
                &BridgeType::Int(IntType::I8),
                ConstantValue::Signed(-5)
            ),
            (
                "ALL",
                &BridgeType::Int(IntType::U64),
                ConstantValue::Unsigned(u64::MAX)
            ),
            ("ON", &BridgeType::Bool, ConstantValue::Bool(true)),
            ("LETTER", &BridgeType::Char, ConstantValue::Signed(65)),
        ]
    );
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
}

#[test]
fn constants_that_cannot_be_written_portably_are_skipped() {
    let plan = check(&module(vec![
        constant(
            &[],
            "BIG",
            int("long", "long", 8, true, false),
            ConstantValue::Signed(1),
        ),
        constant(&[], "HIGH", char_ty(), ConstantValue::Unsigned(200)),
        constant(
            &[],
            "WRONG",
            int("int8_t", "signed char", 1, true, true),
            ConstantValue::Signed(300),
        ),
        constant(
            &["(anonymous)"],
            "HIDDEN",
            i32_ty(),
            ConstantValue::Signed(1),
        ),
    ]));
    assert!(plan.constants.is_empty(), "{:?}", plan.constants);
    let reasons: Vec<(&str, &str)> = plan
        .skipped
        .iter()
        .map(|s| (s.name.as_str(), s.reason.as_str()))
        .collect();
    assert!(reasons[0].1.contains("different platforms"), "{reasons:?}");
    assert!(reasons[1].1.contains("between 0 and 127"), "{reasons:?}");
    assert!(reasons[2].1.contains("does not fit"), "{reasons:?}");
    assert!(reasons[3].1.contains("anonymous namespace"), "{reasons:?}");
}

#[test]
fn constant_names_avoid_collisions() {
    let plan = check(&module(vec![
        constant(&["metric"], "UNIT", f64_ty(), ConstantValue::Float(1.0)),
        constant(
            &["imperial"],
            "UNIT",
            f64_ty(),
            ConstantValue::Float(0.3048),
        ),
        constant(&[], "type", i32_ty(), ConstantValue::Signed(1)),
        constant(&[], "half", i32_ty(), ConstantValue::Signed(2)),
        function(&[], "half", vec![param("x", q(i32_ty()))], q(i32_ty())),
    ]));
    let names: Vec<&str> = plan
        .constants
        .iter()
        .map(|c| c.rust_name.as_str())
        .collect();
    assert_eq!(names, ["metric_UNIT", "imperial_UNIT", "type_"]);
    assert_eq!(plan.skipped.len(), 1);
    assert!(
        plan.skipped[0].reason.contains("share a namespace"),
        "{:?}",
        plan.skipped
    );
}

// ---- Cross-header types (Milestone 6) -------------------------------------------------------

#[test]
fn a_type_from_a_header_outside_the_bridge_says_which_header_to_add() {
    let outside = Type::Record {
        name: "Rotation".to_owned(),
        namespace: Vec::new(),
        declared_in: Some("rotations.h".to_owned()),
    };
    let plan = check(&module(vec![function(
        &[],
        "rotate",
        vec![param("r", q(lref(konst(outside))))],
        q(Type::Void),
    )]));
    assert!(plan.functions.is_empty());
    let reason = &plan.skipped[0].reason;
    assert!(reason.contains("`rotations.h`"), "{reason}");
    assert!(reason.contains("to the bridge too"), "{reason}");
}

// ---- Value types (Milestone 6) --------------------------------------------------------------

fn field(name: &str, ty: Type, offset_bits: u64, public: bool) -> ferrobridge_ir::Field {
    ferrobridge_ir::Field {
        name: name.to_owned(),
        ty: q(ty),
        public,
        offset_bits: Some(offset_bits),
        location: loc(),
    }
}

/// The class `geo::<name>`, with the given fields and layout.
fn value_class(
    name: &str,
    fields: Vec<ferrobridge_ir::Field>,
    size: u64,
    methods: Vec<Method>,
) -> Item {
    let mut item = class(name, vec![ctor(Vec::new())], methods);
    if let Item::Class(c) = &mut item {
        c.fields = fields;
        c.layout = Some(ferrobridge_ir::Layout {
            size_bytes: size,
            align_bytes: 8,
        });
    }
    item
}

fn pt() -> Item {
    value_class(
        "Pt",
        vec![
            field("x", f64_ty(), 0, true),
            field("y", f64_ty(), 64, true),
        ],
        16,
        vec![method(
            "scale",
            vec![param("k", q(f64_ty()))],
            q(Type::Void),
            false,
        )],
    )
}

fn value_ty(name: &str) -> BridgeType {
    BridgeType::Value(TypeRef {
        rust_name: name.to_owned(),
        cpp_path: format!("::geo::{name}"),
    })
}

#[test]
fn plain_structs_with_public_fields_become_value_types() {
    let plan = check(&module(vec![
        pt(),
        function(
            &["geo"],
            "mid",
            vec![
                param("a", q(record("Pt"))),
                param("b", q(lref(konst(record("Pt"))))),
            ],
            q(record("Pt")),
        ),
    ]));
    let class = &plan.classes[0];
    let layout = class.value.as_ref().expect("a value type was expected");
    assert_eq!(layout.size_bytes, 16);
    let fields: Vec<(&str, &BridgeType, u64)> = layout
        .fields
        .iter()
        .map(|f| (f.rust_name.as_str(), &f.ty, f.offset_bytes))
        .collect();
    assert_eq!(
        fields,
        [("x", &BridgeType::F64, 0), ("y", &BridgeType::F64, 8)]
    );
    // The constructor returns by value; fields produce no warnings.
    assert_eq!(
        class.constructors[0].returns,
        Returns::Value(value_ty("Pt"))
    );
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    // Parameters and returns by value.
    let mid = &plan.functions[0];
    assert_eq!(mid.params[0].ty, value_ty("Pt"));
    assert_eq!(mid.params[1].ty, reference(false, value_ty("Pt")));
    assert_eq!(mid.returns, Returns::Value(value_ty("Pt")));
}

#[test]
fn value_types_may_contain_value_types() {
    let line = value_class(
        "Line",
        vec![
            field("from", record("Pt"), 0, true),
            field("to", record("Pt"), 128, true),
        ],
        32,
        Vec::new(),
    );
    let plan = check(&module(vec![line, pt()]));
    let line = plan.classes.iter().find(|c| c.cpp_name == "Line").unwrap();
    let layout = line.value.as_ref().unwrap();
    assert_eq!(layout.fields[1].ty, value_ty("Pt"));
    assert_eq!(layout.fields[1].offset_bytes, 16);
}

#[test]
fn classes_that_cannot_be_copied_bit_by_bit_stay_opaque() {
    let private = value_class(
        "Private",
        vec![field("x", f64_ty(), 0, false)],
        8,
        Vec::new(),
    );
    let mut copy = value_class("Copy", vec![field("x", f64_ty(), 0, true)], 8, Vec::new());
    if let Item::Class(c) = &mut copy {
        c.user_copy_or_move = true;
    }
    let bits = value_class(
        "Bits",
        vec![field(
            "flags",
            Type::Unsupported {
                spelling: "int".to_owned(),
                reason: "bit field".to_owned(),
            },
            0,
            true,
        )],
        4,
        Vec::new(),
    );
    // A `const` field: writing it from Rust would change a `const` object in C++.
    let mut frozen = value_class("Frozen", vec![field("x", f64_ty(), 0, true)], 8, Vec::new());
    if let Item::Class(c) = &mut frozen {
        c.fields[0].ty.is_const = true;
    }
    // A class containing an opaque class stays opaque too.
    let holder = value_class(
        "Holder",
        vec![field("p", record("Private"), 0, true)],
        8,
        Vec::new(),
    );
    let plan = check(&module(vec![private, copy, bits, holder, frozen]));
    for class in &plan.classes {
        assert!(
            class.value.is_none(),
            "{} should have stayed opaque",
            class.cpp_name
        );
    }
    // The public fields of opaque classes are still reported.
    assert!(
        plan.skipped.iter().any(|s| s.name == "geo::Copy::x"),
        "{:?}",
        plan.skipped
    );
}

// ---- `[library] exceptions = false` (Milestone 6) --------------------------------------------

#[test]
fn a_library_without_exceptions_returns_plain_values() {
    let items = || {
        vec![
            function(&[], "add", vec![param("a", q(i32_ty()))], q(i32_ty())),
            function(
                &[],
                "sum",
                vec![param("p", ptr(konst(u8_ty()))), param("n", q(u8_ty()))],
                q(i32_ty()),
            ),
        ]
    };
    let plan = check_with(
        &module(items()),
        "[library]\nexceptions = false\n\n[functions.\"sum\".params]\np = { slice = \"n\" }\n",
    )
    .unwrap();
    assert!(
        !plan.functions[0].fallible,
        "the promise was made: a plain value"
    );
    // ferrobridge's own length check stays `Result`.
    assert!(plan.functions[1].fallible);
    assert!(
        plan.assumptions
            .iter()
            .any(|a| a.annotation == "exceptions = false" && a.origin == "ferrobridge.toml:2"),
        "{:?}",
        plan.assumptions
    );
    // Without the promise, everything is `Result`.
    assert!(check(&module(items())).functions[0].fallible);
}

// ---- Function template instantiations (ADR-0015) ----------------------------------------------

/// An instantiation of the template `ns::name` declared on `line`, as the parser gives it.
fn instance(
    ns: &[&str],
    name: &str,
    line: u32,
    args: Vec<QualType>,
    params: Vec<Param>,
    ret: QualType,
) -> Item {
    let spelling = args
        .iter()
        .map(|arg| match &arg.ty {
            Type::Float { spelling, .. } | Type::Integer { spelling, .. } => spelling.clone(),
            Type::Record {
                name, namespace, ..
            } => format!("{}::{name}", namespace.join("::")),
            other => format!("{other:?}"),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let Item::Function(plain) = function(ns, name, params, ret) else {
        unreachable!("`function` builds a function");
    };
    Item::Function(Function {
        instance_of: Some(FunctionInstance { args, spelling }),
        location: SourceLocation { line, ..loc() },
        ..plain
    })
}

fn names(plan: &BridgePlan) -> Vec<&str> {
    plan.functions
        .iter()
        .map(|f| f.rust_name.as_str())
        .collect()
}

#[test]
fn instantiations_of_one_template_are_named_by_their_arguments() {
    let f = || q(float_ty());
    let d = || q(f64_ty());
    let plan = check(&module(vec![
        class("Point", Vec::new(), Vec::new()),
        // Two instantiations of one template: the suffix is the template arguments.
        instance(
            &["m"],
            "constrain",
            10,
            vec![f()],
            vec![param("v", f()), param("lo", f())],
            f(),
        ),
        instance(
            &["m"],
            "constrain",
            10,
            vec![d()],
            vec![param("v", d()), param("lo", d())],
            d(),
        ),
        // A single instantiation keeps the template's name.
        instance(&["m"], "neg", 20, vec![f()], vec![param("v", f())], f()),
        // Two templates of the same name: ADR-0005 rule 3 (the parameter types).
        instance(
            &["m"],
            "min",
            30,
            vec![f()],
            vec![param("a", f()), param("b", f())],
            f(),
        ),
        instance(
            &["m"],
            "min",
            31,
            vec![f()],
            vec![param("a", f()), param("b", f()), param("c", f())],
            f(),
        ),
        // An instantiation next to an ordinary function of the same name: rule 3 as well.
        instance(&["m"], "lerp", 40, vec![f()], vec![param("t", f())], f()),
        function(&["m"], "lerp", vec![param("t", d())], d()),
        // A class argument is named by its Rust name; no parameter is needed for a suffix.
        instance(
            &["m"],
            "zero",
            50,
            vec![q(record("Point"))],
            Vec::new(),
            q(record("Point")),
        ),
        instance(&["m"], "zero", 50, vec![f()], Vec::new(), f()),
    ]));
    assert_eq!(
        names(&plan),
        [
            "constrain_f32",
            "constrain_f64",
            "neg",
            "min_f32_f32",
            "min_f32_f32_f32",
            "lerp_f32",
            "lerp_f64",
            "zero_Point",
            "zero_f32",
        ]
    );
    let constrain = &plan.functions[0];
    assert_eq!(
        constrain.instance,
        Some(FunctionInstancePlan {
            spelling: "float".to_owned(),
            arg_names: vec!["f32".to_owned()],
            cpp_return: "float".to_owned(),
            cpp_params: vec!["float".to_owned(), "float".to_owned()],
        })
    );
    assert!(constrain.fallible, "an instantiation may always throw");
    assert!(plan.functions.iter().any(|f| f.instance.is_none()));
}

#[test]
fn function_annotations_apply_to_every_instantiation() {
    let items = || {
        vec![
            instance(
                &["m"],
                "fill",
                10,
                vec![q(float_ty())],
                vec![param("p", ptr(q(float_ty())))],
                q(Type::Void),
            ),
            instance(
                &["m"],
                "fill",
                10,
                vec![q(f64_ty())],
                vec![param("p", ptr(q(f64_ty())))],
                q(Type::Void),
            ),
        ]
    };
    // Without an annotation both are skipped, under their instantiation's name.
    let plan = check(&module(items()));
    let skipped: Vec<&str> = plan.skipped.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(skipped, ["m::fill<float>", "m::fill<double>"]);
    assert_eq!(plan.suggestions.len(), 2, "{:?}", plan.suggestions);

    // The template's full name annotates every instantiation.
    let plan = check_with(
        &module(items()),
        "[functions.\"m::fill\".params]\np = \"borrowed\"\n",
    )
    .unwrap();
    assert_eq!(names(&plan), ["fill_f32", "fill_f64"]);

    let plan = check_with(&module(items()), "[functions.\"m::fill\"]\nskip = true\n").unwrap();
    assert!(plan.functions.is_empty());
    let skipped: Vec<(&str, &str)> = plan
        .skipped
        .iter()
        .map(|s| (s.name.as_str(), s.reason.as_str()))
        .collect();
    assert_eq!(
        skipped,
        [
            ("m::fill<float>", REASON_SKIP),
            ("m::fill<double>", REASON_SKIP)
        ]
    );
}

#[test]
fn instantiations_carry_their_exact_cpp_signature() {
    // `const Point fill<int32_t>(int32_t* p, const Point& at, const std::vector<float>& xs)`: the
    // shim casts the template to this type, so typedefs are resolved, classes get their full path and
    // `const` stays where C++ has it (on the returned value through `std::add_const_t`, which does not
    // trigger `-Wignored-qualifiers`).
    let i32_typedef = || int("int32_t", "int", 4, true, true);
    let plan = check_with(
        &module(vec![
            class("Point", Vec::new(), Vec::new()),
            instance(
                &["m"],
                "fill",
                10,
                vec![q(i32_typedef())],
                vec![
                    param("p", ptr(q(i32_typedef()))),
                    param("at", q(lref(konst(record("Point"))))),
                    param("xs", q(lref(konst(vector(float_ty()))))),
                ],
                konst(record("Point")),
            ),
        ]),
        "[functions.\"m::fill\".params]\np = \"borrowed\"\n",
    )
    .unwrap();
    let instance = plan.functions[0].instance.as_ref().unwrap();
    assert_eq!(instance.cpp_return, "::std::add_const_t<::geo::Point>");
    assert_eq!(
        instance.cpp_params,
        ["int*", "::geo::Point const&", "::std::vector<float> const&"]
    );
    assert!(
        plan.functions[0].needs_shim(),
        "only a shim can name an instantiation"
    );
}

#[test]
fn instantiations_return_plain_values_only_with_the_library_promise() {
    let items = || {
        vec![instance(
            &["m"],
            "neg",
            1,
            vec![q(float_ty())],
            vec![param("v", q(float_ty()))],
            q(float_ty()),
        )]
    };
    assert!(check(&module(items())).functions[0].fallible);
    let plan = check_with(&module(items()), "[library]\nexceptions = false\n").unwrap();
    assert!(!plan.functions[0].fallible);
}

mod keeps;
