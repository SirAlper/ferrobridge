//! References that C++ may keep (ADR-0014).

use super::*;

/// A class that can hold an address.
fn holder(name: &str, constructors: Vec<Constructor>, methods: Vec<Method>) -> Item {
    let mut item = class(name, constructors, methods);
    if let Item::Class(class) = &mut item {
        class.storage = AddressStorage::Possible {
            place: "the field `p`".to_owned(),
        };
    }
    item
}

/// A polymorphic class that is not `final` and can itself hold no address.
fn open(name: &str, constructors: Vec<Constructor>, methods: Vec<Method>) -> Item {
    let mut item = class(name, constructors, methods);
    if let Item::Class(class) = &mut item {
        class.may_be_subclass = true;
        class.is_polymorphic = true;
        class.destructor = Destructor::Public { is_virtual: true };
    }
    item
}

fn void() -> QualType {
    q(Type::Void)
}

fn cref(name: &str) -> QualType {
    q(lref(konst(record(name))))
}

fn mref(name: &str) -> QualType {
    q(lref(q(record(name))))
}

fn pointer(name: &str) -> QualType {
    q(Type::Pointer {
        pointee: Box::new(q(record(name))),
    })
}

fn unique(name: &str) -> QualType {
    q(Type::UniquePtr {
        pointee: Box::new(q(record(name))),
    })
}

fn vector(name: &str) -> QualType {
    q(Type::Vector {
        element: Box::new(q(record(name))),
    })
}

/// Why the item named `name` is not bound; `None` if it is.
fn skipped_because(plan: &BridgePlan, name: &str) -> Option<String> {
    plan.skipped
        .iter()
        .find(|s| s.name == name)
        .map(|s| s.reason.clone())
}

/// The classes `Source` (cannot hold an address), `Keeper` (can) and the items.
fn plan_of(items: Vec<Item>, toml: &str) -> BridgePlan {
    let mut all = vec![class("Source", Vec::new(), Vec::new())];
    if !items
        .iter()
        .any(|i| matches!(i, Item::Class(c) if c.name == "Keeper"))
    {
        all.push(holder("Keeper", Vec::new(), Vec::new()));
    }
    all.extend(items);
    check_with(&module(all), toml).unwrap()
}

/// Is the free function `geo::f` bound, with these parameters and this return?
fn f_is_bound(params: Vec<QualType>, ret: QualType, toml: &str) -> bool {
    let params = params
        .into_iter()
        .zip(["a", "b", "c"])
        .map(|(ty, name)| param(name, ty))
        .collect();
    let plan = plan_of(vec![function(&["geo"], "f", params, ret)], toml);
    skipped_because(&plan, "geo::f").is_none()
}

/// Is the method `geo::Keeper::m` bound, with this parameter and this return?
fn m_is_bound(params: Vec<QualType>, ret: QualType, is_const: bool) -> bool {
    let params = params.into_iter().map(|ty| param("x", ty)).collect();
    let keeper = holder(
        "Keeper",
        Vec::new(),
        vec![method("m", params, ret, is_const)],
    );
    skipped_because(&plan_of(vec![keeper], ""), "geo::Keeper::m").is_none()
}

#[test]
fn a_function_without_a_place_needs_no_annotation() {
    for ty in [
        cref("Source"),
        mref("Source"),
        cref("Keeper"),
        q(lref(konst(f64_ty()))),
        q(lref(konst(Type::String))),
        q(lref(konst(Type::Vector {
            element: Box::new(q(f64_ty())),
        }))),
    ] {
        assert!(f_is_bound(vec![ty.clone()], void(), ""), "{ty:?}");
        assert!(f_is_bound(vec![ty.clone()], unique("Source"), ""));
        assert!(f_is_bound(vec![ty], q(Type::String), ""));
    }
}

#[test]
fn two_references_without_a_place_need_no_annotation() {
    assert!(f_is_bound(vec![cref("Source"), mref("Source")], void(), ""));
}

#[test]
fn every_kind_of_reference_needs_an_annotation_if_there_is_a_place() {
    for ty in [
        cref("Source"),
        mref("Source"),
        cref("Keeper"),
        q(lref(konst(f64_ty()))),
        q(lref(konst(Type::String))),
        q(lref(konst(Type::Vector {
            element: Box::new(q(f64_ty())),
        }))),
    ] {
        assert!(!m_is_bound(vec![ty.clone()], void(), false), "{ty:?}");
        assert!(!f_is_bound(vec![ty.clone()], unique("Keeper"), ""));
        let mut keeper = holder("Keeper", vec![ctor(vec![param("x", ty)])], Vec::new());
        if let Item::Class(class) = &mut keeper {
            class.namespace = vec!["geo".to_owned()];
        }
        let plan = plan_of(vec![keeper], "");
        let reason = skipped_because(&plan, "geo::Keeper (constructor #1)").unwrap();
        assert!(
            reason.contains("`geo::Keeper` (the field `p`)")
                && reason.contains("keeps_references = false"),
            "{reason}"
        );
    }
    // Not references.
    assert!(m_is_bound(vec![q(i32_ty())], void(), false));
    assert!(m_is_bound(vec![unique("Source")], void(), false));
    assert!(m_is_bound(Vec::new(), q(Type::String), true));
}

#[test]
fn const_removes_no_place() {
    assert!(!m_is_bound(vec![cref("Source")], void(), true));
    assert!(!f_is_bound(
        vec![cref("Source"), cref("Keeper")],
        void(),
        ""
    ));
}

#[test]
fn a_returned_object_is_a_place() {
    assert!(!f_is_bound(vec![cref("Source")], q(record("Keeper")), ""));
    assert!(!f_is_bound(vec![cref("Source")], unique("Keeper"), ""));
    assert!(!f_is_bound(vec![cref("Source")], vector("Keeper"), ""));
    let owned = "[functions.\"geo::f\"]\nreturns = \"owned\"\n";
    assert!(!f_is_bound(vec![cref("Source")], pointer("Keeper"), owned));
    assert!(f_is_bound(vec![cref("Source")], pointer("Source"), owned));
}

#[test]
fn another_parameter_is_a_place_but_not_for_itself() {
    assert!(!f_is_bound(
        vec![mref("Keeper"), cref("Source")],
        void(),
        ""
    ));
    assert!(!f_is_bound(
        vec![cref("Source"), unique("Keeper")],
        void(),
        ""
    ));
    assert!(!f_is_bound(
        vec![q(lref(q(vector("Keeper").ty))), cref("Source")],
        void(),
        ""
    ));
    let borrowed = "[functions.\"geo::f\".params]\na = \"borrowed\"\n";
    assert!(!f_is_bound(
        vec![pointer("Keeper"), cref("Source")],
        void(),
        borrowed
    ));
    // A promised pointer is not asked about again, and one keeper alone has nowhere to go.
    assert!(f_is_bound(vec![pointer("Keeper")], void(), borrowed));
    assert!(f_is_bound(vec![mref("Keeper")], void(), ""));
    // Two keepers are each other's places.
    assert!(!f_is_bound(
        vec![mref("Keeper"), mref("Keeper")],
        void(),
        borrowed
    ));
}

#[test]
fn the_object_itself_is_a_reference() {
    let child = |returns: QualType, params: Vec<Param>| {
        let parent = class(
            "Parent",
            Vec::new(),
            vec![method("child", params, returns, true)],
        );
        skipped_because(&plan_of(vec![parent], ""), "geo::Parent::child")
    };
    let reason = child(q(record("Keeper")), Vec::new()).unwrap();
    assert!(reason.contains("the object itself (`this`)"), "{reason}");
    assert!(child(unique("Keeper"), Vec::new()).is_some());
    assert!(child(void(), vec![param("to", mref("Keeper"))]).is_some());
    assert!(child(q(record("Source")), Vec::new()).is_none());
    // The object is not a place for itself, and a static method has none.
    assert!(m_is_bound(Vec::new(), void(), false));
    let mut make = method("make", Vec::new(), unique("Keeper"), false);
    make.is_static = true;
    let plan = plan_of(vec![class("Parent", Vec::new(), vec![make])], "");
    assert_eq!(skipped_because(&plan, "geo::Parent::make"), None);
}

#[test]
fn operators_are_functions_too() {
    let mut plus = method(
        "operator+",
        vec![param("o", cref("Keeper"))],
        q(record("Keeper")),
        true,
    );
    plus.operator = Some("+".to_owned());
    let plan = plan_of(vec![holder("Keeper", Vec::new(), vec![plus])], "");
    assert!(skipped_because(&plan, "geo::Keeper::operator+").is_some());
}

#[test]
fn value_types_are_no_place_even_if_the_parser_could_not_tell() {
    let mut value = value_class("Keeper", vec![field("x", f64_ty(), 0, true)], 8, Vec::new());
    if let Item::Class(class) = &mut value {
        class.storage = AddressStorage::default();
    }
    let plan = plan_of(
        vec![
            value,
            function(
                &["geo"],
                "f",
                vec![param("a", cref("Source"))],
                q(record("Keeper")),
            ),
        ],
        "",
    );
    assert!(plan.classes.iter().any(|c| c.value.is_some()));
    assert_eq!(skipped_because(&plan, "geo::f"), None);
}

// ---- Subclasses ----------------------------------------------------------------------------------

/// The names of the functions that are not bound, for an `open` class `Shape` with two methods, a
/// constructor, and functions that take and make one.
fn blocked(handed_out: &[Item]) -> Vec<String> {
    let mut items = vec![
        open(
            "Shape",
            vec![ctor(vec![param("s", cref("Source"))])],
            vec![method(
                "on",
                vec![param("s", cref("Source"))],
                void(),
                false,
            )],
        ),
        function(
            &["geo"],
            "feed",
            vec![param("to", mref("Shape")), param("s", cref("Source"))],
            void(),
        ),
        function(
            &["geo"],
            "copy",
            vec![param("s", cref("Source"))],
            q(record("Shape")),
        ),
        function(
            &["geo"],
            "all",
            vec![param("s", cref("Source"))],
            vector("Shape"),
        ),
    ];
    items.extend(handed_out.iter().cloned());
    plan_of(items, "")
        .skipped
        .into_iter()
        .map(|s| s.name)
        .collect()
}

#[test]
fn objects_rust_makes_itself_are_exactly_of_their_class() {
    assert_eq!(blocked(&[]), Vec::<String>::new());
}

#[test]
fn a_class_that_is_handed_out_may_be_a_subclass() {
    let give = |returns: QualType| function(&["geo"], "give", Vec::new(), returns);
    assert_eq!(
        blocked(&[give(unique("Shape"))]),
        ["geo::Shape::on", "geo::feed"]
    );
    // The function that hands it out may itself not be bound.
    assert_eq!(
        blocked(&[give(pointer("Shape"))]),
        ["geo::Shape::on", "geo::feed", "geo::give"]
    );
    // By reference, from a method.
    let owner = class(
        "Owner",
        Vec::new(),
        vec![method("shape", Vec::new(), mref("Shape"), false)],
    );
    assert_eq!(blocked(&[owner]), ["geo::Shape::on", "geo::feed"]);
    // And what it is given when it is made.
    let make = function(
        &["geo"],
        "make",
        vec![param("s", cref("Source"))],
        unique("Shape"),
    );
    assert_eq!(
        blocked(&[make]),
        ["geo::Shape::on", "geo::feed", "geo::make"]
    );
}

#[test]
fn a_promise_covers_subclasses() {
    let items = vec![
        open(
            "Shape",
            Vec::new(),
            vec![method(
                "on",
                vec![param("s", cref("Source"))],
                void(),
                false,
            )],
        ),
        function(&["geo"], "give", Vec::new(), unique("Shape")),
    ];
    let toml = "[classes.\"geo::Shape\"]\nkeeps_references = false\n";
    let plan = plan_of(items, toml);
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    assert_eq!(plan.assumptions.len(), 1);
}

// ---- Annotations ---------------------------------------------------------------------------------

fn setter() -> Vec<Item> {
    vec![
        holder(
            "Keeper",
            vec![ctor(vec![param("s", cref("Source"))])],
            vec![method(
                "set",
                vec![param("s", cref("Source"))],
                void(),
                false,
            )],
        ),
        function(
            &["geo"],
            "attach",
            vec![param("k", mref("Keeper")), param("s", cref("Source"))],
            void(),
        ),
    ]
}

#[test]
fn a_class_promise_answers_for_all_its_functions() {
    let toml = "[classes.\"geo::Keeper\"]\nkeeps_references = false\n";
    let plan = plan_of(setter(), toml);
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    assert!(plan.annotation_warnings.is_empty());
    let [assumption] = plan.assumptions.as_slice() else {
        panic!("{:?}", plan.assumptions);
    };
    assert_eq!(assumption.name, "geo::Keeper");
    assert_eq!(assumption.annotation, "keeps_references = false");
    assert_eq!(assumption.origin, "ferrobridge.toml:2");
    assert!(
        assumption.promise.contains("subclass"),
        "{}",
        assumption.promise
    );
}

#[test]
fn a_borrowed_parameter_answers_for_one_function() {
    let toml = "[functions.\"geo::attach\".params]\ns = \"borrowed\"\n";
    let plan = plan_of(setter(), toml);
    assert_eq!(skipped_because(&plan, "geo::attach"), None);
    assert!(skipped_because(&plan, "geo::Keeper::set").is_some());
    assert!(
        plan.assumptions
            .iter()
            .any(|a| a.subject == "parameter `s`" && a.promise.contains("not kept"))
    );
    assert!(
        plan.annotation_warnings.is_empty(),
        "{:?}",
        plan.annotation_warnings
    );
    // All references of the function need an answer.
    let two = vec![function(
        &["geo"],
        "f",
        vec![param("a", cref("Source")), param("b", cref("Source"))],
        unique("Keeper"),
    )];
    let plan = plan_of(two, "[functions.\"geo::f\".params]\na = \"borrowed\"\n");
    assert!(
        skipped_because(&plan, "geo::f")
            .unwrap()
            .contains("parameter `b`")
    );
}

#[test]
fn the_object_itself_is_annotated_as_this() {
    let items = || {
        vec![class(
            "Parent",
            Vec::new(),
            vec![method("child", Vec::new(), q(record("Keeper")), true)],
        )]
    };
    let toml = "[functions.\"geo::Parent::child\".params]\nthis = \"borrowed\"\n";
    let plan = plan_of(items(), toml);
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    assert!(plan.assumptions[0].subject.contains("`this`"));
}

#[test]
fn annotations_nobody_needs_are_warnings() {
    let toml = "[classes.\"geo::Source\"]\nkeeps_references = false\n\n\
         [functions.\"geo::f\".params]\na = \"borrowed\"\n\n\
         [functions.\"geo::Source::m\".params]\nthis = \"borrowed\"\n";
    let all = vec![
        class(
            "Source",
            Vec::new(),
            vec![method("m", Vec::new(), void(), true)],
        ),
        function(&["geo"], "f", vec![param("a", cref("Source"))], void()),
    ];
    let plan = check_with(&module(all), toml).unwrap();
    assert!(plan.assumptions.is_empty(), "{:?}", plan.assumptions);
    let warnings: Vec<String> = plan
        .annotation_warnings
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(warnings.len(), 3, "{warnings:?}");
    for (text, line) in [
        ("`geo::Source` cannot keep", 2),
        ("parameter `a`", 5),
        ("`this`", 8),
    ] {
        assert!(
            warnings
                .iter()
                .any(|w| w.contains(text) && w.contains(&format!("ferrobridge.toml:{line}"))),
            "{text}: {warnings:?}"
        );
    }
}

#[test]
fn annotations_that_cannot_be_right_are_errors() {
    let errors = |toml: &str| {
        let mut all = vec![class("Source", Vec::new(), Vec::new())];
        all.extend(setter());
        check_with(&module(all), toml)
            .unwrap_err()
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
    };
    let unknown = errors("[classes.\"geo::Nothing\"]\nkeeps_references = false\n");
    assert!(
        unknown.len() == 1
            && unknown[0].contains("ferrobridge.toml:1")
            && unknown[0].contains("geo::Nothing"),
        "{unknown:?}"
    );
    // A constructor and a free function are not called on an object.
    for key in ["geo::Keeper::Keeper", "geo::attach"] {
        let error = errors(&format!(
            "[functions.\"{key}\".params]\nthis = \"borrowed\"\n"
        ));
        assert!(error[0].contains("no parameter named `this`"), "{error:?}");
    }
    let slice = errors("[functions.\"geo::Keeper::set\".params]\nthis = { slice = \"s\" }\n");
    assert!(slice[0].contains("only `borrowed`"), "{slice:?}");
}

#[test]
fn other_reasons_come_first_and_then_there_is_nothing_to_suggest() {
    let items = vec![function(
        &["geo"],
        "f",
        vec![
            param("s", cref("Source")),
            param(
                "p",
                q(Type::RValueRef {
                    referent: Box::new(q(i32_ty())),
                }),
            ),
        ],
        unique("Keeper"),
    )];
    let plan = plan_of(items, "");
    assert!(skipped_because(&plan, "geo::f").unwrap().contains("T&&"));
    assert!(plan.suggestions.is_empty(), "{:?}", plan.suggestions);
}

#[test]
fn a_skipped_function_is_not_asked_about() {
    let plan = plan_of(setter(), "[functions.\"geo::attach\"]\nskip = true\n");
    assert!(
        skipped_because(&plan, "geo::attach")
            .unwrap()
            .contains("skip")
    );
    assert!(plan.suggestions.iter().all(|s| s.key != "geo::attach"));
}

#[test]
fn the_draft_offers_the_class_first_and_is_enough() {
    let plan = plan_of(setter(), "");
    let draft = render_suggestions(&plan);
    let class = draft.find("[classes.\"geo::Keeper\"]").unwrap();
    let function = draft.find("[functions.\"geo::attach\".params]").unwrap();
    assert!(class < function, "{draft}");
    assert_eq!(draft.matches("[classes.").count(), 1, "{draft}");
    assert!(
        draft.contains(
            "# geo::Keeper: the field `p`; for geo::Keeper::Keeper, geo::Keeper::set, geo::attach"
        ),
        "{draft}"
    );
    // Nothing is promised as long as the lines are comments.
    let plan = plan_of(setter(), &draft);
    assert_eq!(plan.skipped.len(), 3);
    // Every line enabled; or only the class line.
    let plan = plan_of(setter(), &uncomment_first_choices(&draft));
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    let only_class = draft.replace("# keeps_references", "keeps_references");
    let plan = plan_of(setter(), &only_class);
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    assert_eq!(plan.assumptions.len(), 1);
}

#[test]
fn an_overload_that_needs_the_annotation_makes_it_necessary() {
    let items = vec![
        function(
            &["geo"],
            "f",
            vec![param("s", cref("Source"))],
            unique("Keeper"),
        ),
        function(
            &["geo"],
            "f",
            vec![param("s", cref("Source")), param("n", q(i32_ty()))],
            void(),
        ),
    ];
    let plan = plan_of(items, "[functions.\"geo::f\".params]\ns = \"borrowed\"\n");
    assert!(plan.skipped.is_empty(), "{:?}", plan.skipped);
    assert!(
        plan.annotation_warnings.is_empty(),
        "{:?}",
        plan.annotation_warnings
    );
}
