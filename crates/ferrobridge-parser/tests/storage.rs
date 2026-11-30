//! Which classes can keep an address (ADR-0014).
//!
//! Except for the last test the headers bring their own `std`, so they need no standard library
//! and can be read by every libclang.

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use ferrobridge_ir::{AddressStorage, Class, Item};
use ferrobridge_parser::{ParseOptions, parse_header};

/// A small stand-in for the standard library. The bodies must not be read: all of them contain
/// pointers.
const STD: &str = "
namespace std { inline namespace __1 {
template <class T> struct allocator { T* p; };
template <class T> struct char_traits { T* p; };
template <class T> struct default_delete { };
template <class T> struct less { };
template <class T, class R = char_traits<T>, class A = allocator<T>> class basic_string { T* p; };
using string = basic_string<char>;
template <class T, class R = char_traits<T>> class basic_string_view { const T* p; };
using string_view = basic_string_view<char>;
template <class T, class A = allocator<T>> class vector { T* p; public: struct iterator { T* i; }; };
template <class T, unsigned long N> struct array { T a[N]; };
template <class... T> class tuple { void* p; };
template <class K, class V, class C = less<K>> class map { void* p; };
template <class T> class optional { T v; };
template <class T> class reference_wrapper { T* p; };
template <class F> class function;
template <class R, class... A> class function<R(A...)> { void* p; };
template <class T, class D = default_delete<T>> class unique_ptr { T* p; };
template <class T, class D> class unique_ptr<T[], D> { T* p; };
template <class T> class shared_ptr { T* p; };
class mutex { void* p; };
class exception { public: virtual ~exception(); };
class runtime_error : public exception { char* p; };
class thread { void* p; };
}
namespace chrono { template <class R> class duration { R r; }; }
namespace pmr { template <class T> class polymorphic_allocator { void* p; };
  using string = basic_string<char, char_traits<char>, polymorphic_allocator<char>>; }
}
";

fn classes(header: &str, instantiate: &[(&str, &str)]) -> Vec<Class> {
    classes_for(header, instantiate, &[])
}

fn classes_for(header: &str, instantiate: &[(&str, &str)], args: &[&str]) -> Vec<Class> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "ferrobridge-storage-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("input.h");
    std::fs::write(&path, header).unwrap();
    let options = ParseOptions {
        instantiate: instantiate
            .iter()
            .map(|(name, spelling)| ((*name).to_owned(), (*spelling).to_owned()))
            .collect(),
        extra_args: args.iter().map(|arg| (*arg).to_owned()).collect(),
        ..ParseOptions::default()
    };
    let module = parse_header(&path, &options);
    std::fs::remove_dir_all(&dir).unwrap();
    module
        .unwrap()
        .items
        .into_iter()
        .filter_map(|item| match item {
            Item::Class(class) => Some(class),
            _ => None,
        })
        .collect()
}

fn class(header: &str, instantiate: &[(&str, &str)], name: &str) -> Class {
    classes(header, instantiate)
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no class `{name}`"))
}

/// The place in a class `X` with these members, if there is any.
fn place(members: &str) -> Option<String> {
    let header =
        format!("{STD}\nclass Other {{ int x; }};\nclass Hidden;\nclass X {{ {members} }};\n");
    place_of(&class(&header, &[], "X"))
}

fn place_of(class: &Class) -> Option<String> {
    match &class.storage {
        AddressStorage::None => None,
        AddressStorage::Possible { place } => Some(place.clone()),
    }
}

#[test]
fn numbers_and_other_harmless_members_are_no_place() {
    for members in [
        "",
        "int a; double b; bool c; char d; long double e; unsigned long f;",
        "int a[3]; float m[2][2];",
        "enum E { A }; E e; unsigned bits : 3;",
        "enum class E : unsigned char { A }; E e;",
        "void (*callback)(int); int X::* member; int (X::*method)();",
        "Other other; Other others[4];",
        "struct { int x; } s; union { int i; float f; };",
        "static int* shared; static const Other& other;",
        "using Pointer = int*; int f(int* p, const Other& o);",
    ] {
        assert_eq!(place(members), None, "{members}");
    }
}

#[test]
fn references_and_pointers_are_places() {
    for members in [
        "const double& f;",
        "Other& f;",
        "Other&& f;",
        "const Other* f;",
        "Other* const f;",
        "void* f;",
        "char* f;",
        "int* f[2];",
        "int** f;",
        "using P = int*; P f;",
        "struct { int* x; } f;",
        "union U { int i; int* p; }; U f;",
        "struct Inner { const Other& o; }; Inner f;",
        "mutable const Other* f;",
    ] {
        assert_eq!(
            place(members),
            Some("the field `f`".to_owned()),
            "{members}"
        );
    }
    assert_eq!(
        place("union { int i; int* p; };"),
        Some("an unnamed field".to_owned())
    );
}

#[test]
fn the_access_of_a_member_does_not_matter() {
    for access in ["public", "protected", "private"] {
        assert!(place(&format!("{access}: int* f;")).is_some());
    }
}

#[test]
fn standard_types_are_known_by_name() {
    for members in [
        "std::string f;",
        "std::vector<int> f; std::vector<std::string> g; std::array<Other, 3> h;",
        "std::tuple<int, Other, std::string> f; std::map<std::string, int> g;",
        "std::optional<Other> f; std::mutex g; std::chrono::duration<int> h;",
        "std::unique_ptr<Other> f; std::unique_ptr<int> g; std::unique_ptr<int[]> h;",
        "std::runtime_error f;",
        "std::unique_ptr<X> next;",
    ] {
        assert_eq!(place(members), None, "{members}");
    }
    for members in [
        "std::string_view f;",
        "std::reference_wrapper<int> f;",
        "std::function<void(int)> f;",
        "std::thread f;",
        "std::vector<const Other*> f;",
        "std::vector<int>::iterator f;",
        "std::vector<std::string_view> f;",
        "std::array<int*, 3> f;",
        "std::tuple<int, Other, int*> f;",
        "std::map<int, Other*> f;",
        "std::optional<std::string_view> f;",
        "std::pmr::string f;",
        "std::unique_ptr<Hidden> f;",
        "std::shared_ptr<Hidden> f;",
        // Can be made with a deleter that deletes nothing.
        "std::shared_ptr<int> f;",
        "std::shared_ptr<Other> f;",
        "std::shared_ptr<void> f;",
        "struct NoDelete { void operator()(const Other*); }; std::unique_ptr<const Other, NoDelete> f;",
        "std::unique_ptr<int, void (*)(int*)> f;",
        "struct Deleter { int* x; void operator()(int*); }; std::unique_ptr<int, Deleter> f;",
    ] {
        assert_eq!(
            place(members),
            Some("the field `f`".to_owned()),
            "{members}"
        );
    }
}

#[test]
fn a_smart_pointer_may_point_to_a_subclass() {
    let header = |class: &str| format!("{STD}\n{class}\nclass X {{ std::unique_ptr<P> f; }};\n");
    let place = |class_text: &str| place_of(&class(&header(class_text), &[], "X"));
    assert!(place("class P { public: virtual ~P(); };").is_some());
    assert_eq!(place("class P final { public: virtual ~P(); };"), None);
    assert_eq!(place("class P { public: ~P(); };"), None);
}

#[test]
fn classes_that_contain_each_other_are_each_answered_correctly() {
    let header = format!(
        "{STD}\nclass B;\nclass A {{ std::unique_ptr<B> b; int* p; public: ~A(); }};\n\
         class B {{ std::unique_ptr<A> a; public: ~B(); }};\n\
         class D;\nclass C {{ std::unique_ptr<D> d; public: ~C(); }};\n\
         class D {{ std::unique_ptr<C> c; public: ~D(); }};\n"
    );
    let classes = classes(&header, &[]);
    let places: Vec<_> = classes
        .iter()
        .filter(|c| c.name.len() == 1)
        .map(|c| (c.name.as_str(), place_of(c).is_some()))
        .collect();
    assert_eq!(
        places,
        [("A", true), ("B", true), ("C", false), ("D", false)]
    );
}

#[test]
fn base_classes_are_read() {
    let base = |text: &str| place_of(&class(&format!("{STD}\n{text}"), &[], "X"));
    assert_eq!(
        base("class B { int* p; }; class X : private B { };"),
        Some("the base class `B`".to_owned())
    );
    // The type is forward declared first; the definition must be found.
    assert!(base("class B; class B { int* p; }; class X : public B { };").is_some());
    assert!(
        base("class B; class X; class B { int* p; }; class X : public virtual B { };").is_some()
    );
    assert!(base("class A { int* p; }; class B : A {}; class X : B { };").is_some());
    assert!(base("class M; class M { int* p; }; class X { M f; };").is_some());
    assert_eq!(
        base("class B { int x; }; class X : public B { int y; };"),
        None
    );
    assert_eq!(base("class X : public std::runtime_error { };"), None);
    assert!(base("class X : public std::thread { };").is_some());
}

#[test]
fn template_instantiations_are_read_with_their_arguments() {
    let header = format!(
        "{STD}\nclass Other {{ int x; }};\n\
         template <class T> class Box {{ T value; }};\n\
         template <class T> class Ref {{ const T* p; }};\n\
         template <class T> class Many {{ std::vector<T> values; Box<T> box; }};\n"
    );
    let place = |spelling: &str| place_of(&class(&header, &[("X", spelling)], "X"));
    assert_eq!(place("Box<double>"), None);
    assert_eq!(place("Box<Other>"), None);
    assert_eq!(
        place("Box<const Other*>"),
        Some("the field `value`".to_owned())
    );
    assert!(place("Ref<double>").is_some());
    assert_eq!(place("Many<int>"), None);
    assert!(place("Many<int*>").is_some());
}

#[test]
fn the_bases_of_template_instantiations_are_read_from_the_template() {
    let header = format!(
        "{STD}\n\
         template <class T, unsigned M, unsigned N> class Matrix {{ T d[M][N]; }};\n\
         template <class T, unsigned M> class Vector : public Matrix<T, M, 1> {{ }};\n\
         template <class T> class Vector3 : public Vector<T, 3> {{ }};\n\
         template <class T> class WithMember : public Vector<T, 3> {{ Vector<T, 2> v; }};\n\
         template <class T> class PointerBase {{ T x; void* p; }};\n\
         template <class T> class OnPointer : public PointerBase<T> {{ }};\n\
         template <class T> class NotDependent : public Matrix<int*, 1, 1> {{ T x; }};\n\
         template <class T> class NotDependentOk : public Matrix<int, 1, 1> {{ T x; }};\n\
         template <class T> class Mixin : public T {{ }};\n\
         template <class T> class __attribute__((packed)) Packed {{ T x; }};\n\
         template <class T> class OnPacked : public Packed<T> {{ }};\n\
         template <class T> class AnonymousUnion {{ union {{ T x; void* p; }}; }};\n\
         template <class T> class OnAnonymousUnion : public AnonymousUnion<T> {{ }};\n\
         template <class T> class Special {{ T x; }};\n\
         template <> class Special<float> {{ float* p; }};\n\
         template <> class Special<short> : public PointerBase<short> {{ }};\n\
         template <class T> class OnSpecial {{ Special<T> s; }};\n\
         template <class T> class Partial {{ T x; }};\n\
         template <class T> class Partial<T*> : public PointerBase<T> {{ }};\n\
         template <class T> class OnPartial {{ Partial<T*> s; }};\n"
    );
    let place = |spelling: &str| place_of(&class(&header, &[("X", spelling)], "X"));
    assert_eq!(place("Vector3<float>"), None);
    assert_eq!(place("WithMember<float>"), None);
    // The alignment of a pointer: nothing tells them apart without the instantiated base.
    assert_eq!(
        place("Vector3<double>"),
        Some("the base class `Vector`".to_owned())
    );
    assert!(place("Vector3<int*>").is_some());
    assert!(place("OnPointer<float>").is_some());
    assert!(place("NotDependent<float>").is_some());
    assert_eq!(place("NotDependentOk<float>"), None);
    assert!(place("Mixin<Vector3<float>>").is_some());
    assert!(place("OnPacked<int*>").is_some());
    assert!(place("OnAnonymousUnion<float>").is_some());
    assert!(place("OnSpecial<float>").is_some());
    assert!(place("OnSpecial<short>").is_some());
    assert_eq!(place("OnSpecial<int>"), None);
    assert!(place("OnPartial<int>").is_some());
}

#[test]
fn the_pointer_alignment_is_the_targets() {
    let header = "template <class T> class Base { T x; };\n\
         template <class T> class OnBase : public Base<T> { };\n";
    let place = |target: &str, spelling: &str| {
        place_of(&classes_for(header, &[("X", spelling)], &[target])[0])
    };
    for target in ["--target=aarch64-linux-gnu", "--target=x86_64-linux-gnu"] {
        assert_eq!(place(target, "OnBase<float>"), None, "{target}");
        assert!(place(target, "OnBase<double>").is_some(), "{target}");
    }
    // A 32-bit pointer has the alignment of a `float`.
    let target = "--target=armv7-linux-gnueabihf";
    assert!(place(target, "OnBase<float>").is_some());
    assert_eq!(place(target, "OnBase<short>"), None);
}

#[test]
fn a_class_that_is_not_final_and_has_a_virtual_function_may_be_a_subclass() {
    let header = format!(
        "{STD}\n\
         class Plain {{ int x; }};\n\
         class Virtual {{ public: virtual void f(); }};\n\
         class VirtualDestructor {{ public: virtual ~VirtualDestructor(); }};\n\
         class Final final {{ public: virtual void f(); }};\n\
         class Derived : public Virtual {{ }};\n\
         class Conversion {{ public: virtual operator int(); }};\n\
         template <class T> class Base {{ T x; }};\n\
         template <class T> class VirtualBase {{ T x; virtual void f(); }};\n\
         template <class T> class OnBase : public Base<T> {{ }};\n\
         template <class T> class OnVirtualBase : public VirtualBase<T> {{ }};\n"
    );
    let may = |name: &str| class(&header, &[], name).may_be_subclass;
    assert!(!may("Plain"));
    assert!(may("Virtual"));
    assert!(may("VirtualDestructor"));
    assert!(!may("Final"));
    assert!(may("Derived"));
    assert!(may("Conversion"));
    let may = |spelling: &str| class(&header, &[("X", spelling)], "X").may_be_subclass;
    assert!(!may("OnBase<int>"));
    assert!(may("OnVirtualBase<int>"));
}

#[test]
fn a_class_that_keeps_its_content_out_of_the_header_is_a_place() {
    let header = format!("{STD}\nclass Impl;\nclass X {{ std::shared_ptr<Impl> impl; }};\n");
    assert_eq!(
        place_of(&class(&header, &[], "X")),
        Some("the field `impl`".to_owned())
    );
}

#[test]
fn the_real_standard_library_gives_the_same_answers() {
    let header = "#include <array>\n#include <chrono>\n#include <functional>\n#include <map>\n\
         #include <memory>\n#include <mutex>\n#include <optional>\n#include <stdexcept>\n\
         #include <string>\n#include <string_view>\n#include <tuple>\n#include <unordered_map>\n\
         #include <variant>\n#include <vector>\n\
         class Plain { std::string a; std::vector<std::string> b; std::map<std::string, int> c;\n\
           std::unordered_map<int, std::vector<double>> d; std::optional<int> e;\n\
           std::tuple<int, float> f; std::variant<int, std::string> g; std::array<int, 3> h;\n\
           std::mutex i; std::chrono::milliseconds j; std::unique_ptr<int> k; };\n\
         class Error : public std::runtime_error { using std::runtime_error::runtime_error; };\n\
         class View { std::string_view f; };\n\
         class Callback { std::function<void()> f; };\n\
         class Iterator { std::vector<int>::const_iterator f; };\n\
         class Time { std::chrono::steady_clock::time_point f; };\n";
    let found: Vec<_> = classes(header, &[])
        .iter()
        .map(|c| (c.name.clone(), place_of(c).is_some()))
        .collect();
    let expected = [
        ("Plain", false),
        ("Error", false),
        ("View", true),
        ("Callback", true),
        ("Iterator", true),
        ("Time", false),
    ]
    .map(|(name, place)| (name.to_owned(), place));
    assert_eq!(found, expected);
}
