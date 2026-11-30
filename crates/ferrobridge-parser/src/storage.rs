//! Can an object of a class keep the address of something else (ADR-0014)?
//!
//! A class can if it, one of its bases or one of its by-value members contains a reference, a data
//! pointer, a view (`std::string_view`...) or something whose content cannot be seen. Access does
//! not matter. Whatever is not recognized counts: the answer "cannot" is only given for what was
//! read completely.
//!
//! The answer must not depend on the libclang version or on the standard library (committed files,
//! ADR-0004): standard types are recognized by name and their bodies are not read, and the bases of
//! template instantiations are read from the template, because libclang before 20 does not list them.

use clang_sys as cx;
use ferrobridge_ir::AddressStorage;

use crate::clang::{Cursor, Type};
use crate::lower::{definition_of, scope_path};

/// At most this deep into bases and template patterns; anything beyond counts as unknown.
const MAX_DEPTH: usize = 64;
/// At most this many classes are read for one answer; anything beyond counts as unknown.
const MAX_RECORDS: usize = 4096;

/// Standard classes that keep no address the user could have given them.
const STD_NONE: [&str; 30] = [
    "allocator",
    "atomic_flag",
    "bitset",
    "char_traits",
    "condition_variable",
    "default_delete",
    "domain_error",
    "duration",
    "equal_to",
    "exception",
    "greater",
    "hash",
    "invalid_argument",
    "length_error",
    "less",
    "logic_error",
    "monostate",
    "mutex",
    "out_of_range",
    "overflow_error",
    "path",
    "range_error",
    "recursive_mutex",
    "recursive_timed_mutex",
    "runtime_error",
    "shared_mutex",
    "shared_timed_mutex",
    "time_point",
    "timed_mutex",
    "underflow_error",
];

/// Standard classes that keep an address only if one of their type arguments does.
const STD_BY_ARGUMENTS: [&str; 24] = [
    "array",
    "atomic",
    "basic_string",
    "complex",
    "deque",
    "enable_shared_from_this",
    "forward_list",
    "list",
    "map",
    "multimap",
    "multiset",
    "optional",
    "pair",
    "priority_queue",
    "queue",
    "set",
    "stack",
    "tuple",
    "unordered_map",
    "unordered_multimap",
    "unordered_multiset",
    "unordered_set",
    "variant",
    "vector",
];

/// Can an object of this class (a canonical, concrete type) keep an address, and where?
/// `pointer_align`: the target's pointer alignment; `None` if it is not known.
pub(crate) fn of_class(class: Type<'_>, pointer_align: Option<u64>) -> AddressStorage {
    let mut walk = Walk {
        visited: Vec::new(),
        pointer_align,
    };
    match walk.record(class, 0) {
        Some(place) => AddressStorage::Possible { place },
        None => AddressStorage::None,
    }
}

/// Can an object that is reached through a pointer or a reference to this class be of a subclass
/// that overrides something: is the class polymorphic and not `final`?
pub(crate) fn may_be_subclass(class: Type<'_>) -> bool {
    let definition = definition_of(class.declaration());
    let is_final = |cursor: Cursor<'_>| {
        cursor
            .children()
            .iter()
            .any(|c| c.kind() == cx::CXCursor_CXXFinalAttr)
    };
    let members = members_of(definition);
    if is_final(definition) || is_final(members) {
        return false;
    }
    is_polymorphic(definition, 0)
}

/// Does the class or one of its bases have a virtual function? `true` if it is not known.
fn is_polymorphic(class: Cursor<'_>, depth: usize) -> bool {
    if depth > MAX_DEPTH || class.is_null() || !class.is_definition() {
        return true;
    }
    members_of(class)
        .children()
        .into_iter()
        .any(|member| match member.kind() {
            cx::CXCursor_CXXMethod | cx::CXCursor_Destructor | cx::CXCursor_ConversionFunction => {
                member.is_virtual_method()
            }
            cx::CXCursor_CXXBaseSpecifier => {
                let base = member.ty().canonical();
                if base.kind() == cx::CXType_Record {
                    is_polymorphic(definition_of(base.declaration()), depth + 1)
                } else {
                    named_template(member)
                        .is_none_or(|template| is_polymorphic(template, depth + 1))
                }
            }
            _ => false,
        })
}

/// Where the declarations of a class's members are: the class itself, or, for an implicit
/// template instantiation (libclang gives it no children), the template.
fn members_of(class: Cursor<'_>) -> Cursor<'_> {
    let template = class.specialized_template();
    if template.is_null() || !class.children().is_empty() {
        return class;
    }
    definition_of(template)
}

/// The class template a base specifier names (`Vector` in `: public Vector<T, 3>`).
fn named_template<'tu>(base: Cursor<'tu>) -> Option<Cursor<'tu>> {
    let reference = base
        .children()
        .into_iter()
        .rfind(|c| c.kind() == cx::CXCursor_TemplateRef)?;
    let template = reference.referenced();
    if template.is_null() {
        return None;
    }
    let definition = definition_of(template);
    (definition.kind() == cx::CXCursor_ClassTemplate && definition.is_definition())
        .then_some(definition)
}

/// The search for a place. It stops at the first one, so a class seen before does not have to be
/// read again: if it had a place, the search would be over.
struct Walk<'tu> {
    visited: Vec<Cursor<'tu>>,
    pointer_align: Option<u64>,
}

impl<'tu> Walk<'tu> {
    /// The place in a class that is not a standard one, if there is any.
    fn record(&mut self, class: Type<'tu>, depth: usize) -> Option<String> {
        let definition = definition_of(class.declaration());
        // A forward declaration has no members to read; it must not look empty.
        if class.size_of().is_none() || !definition.is_definition() {
            return Some("its definition cannot be seen".to_owned());
        }
        if self.visited.iter().any(|seen| seen.same_as(&definition)) {
            return None;
        }
        if depth > MAX_DEPTH || self.visited.len() > MAX_RECORDS {
            return Some("it is too large to check".to_owned());
        }
        self.visited.push(definition);
        for field in class.fields() {
            if self.holds(field.ty(), depth + 1) {
                let name = field.spelling();
                // Some libclang versions write a description of an anonymous struct or union here.
                return Some(if name.is_empty() || name.contains('(') {
                    "an unnamed field".to_owned()
                } else {
                    format!("the field `{name}`")
                });
            }
        }
        let members = members_of(definition);
        // Nothing in such a class can be a pointer, unless it is packed.
        let below_pointer_align = matches!(
            (class.align_of(), self.pointer_align),
            (Some(align), Some(pointer)) if align < pointer
        ) && !has_layout_attribute(members);
        for base in members.children() {
            if base.kind() == cx::CXCursor_CXXBaseSpecifier
                && self.base(base, below_pointer_align, depth + 1)
            {
                let name = match named_template(base) {
                    Some(template) => template.spelling(),
                    None => base.ty().canonical().declaration().spelling(),
                };
                return Some(format!("the base class `{name}`"));
            }
        }
        None
    }

    /// Can a base class keep an address? `below_pointer_align`: the alignment of the class that is
    /// being read says that nothing in it is a pointer.
    fn base(&mut self, base: Cursor<'tu>, below_pointer_align: bool, depth: usize) -> bool {
        let ty = base.ty().canonical();
        if ty.kind() == cx::CXType_Record && ty.size_of().is_some() {
            return self.holds(ty, depth);
        }
        match named_template(base) {
            Some(template) if depth <= MAX_DEPTH => {
                self.pattern(template, below_pointer_align, depth)
            }
            _ => true,
        }
    }

    /// Can a base class that depends on a template parameter keep an address? Read from the
    /// template, because libclang before 20 does not give the instantiated base.
    fn pattern(&mut self, template: Cursor<'tu>, below_pointer_align: bool, depth: usize) -> bool {
        if depth > MAX_DEPTH {
            return true;
        }
        let below = below_pointer_align && !has_layout_attribute(template);
        template
            .children()
            .into_iter()
            .any(|member| match member.kind() {
                cx::CXCursor_FieldDecl => self.pattern_field(member.ty(), below, depth + 1),
                cx::CXCursor_CXXBaseSpecifier => self.base(member, below, depth + 1),
                cx::CXCursor_StructDecl | cx::CXCursor_ClassDecl | cx::CXCursor_UnionDecl
                    if member.is_anonymous() =>
                {
                    self.pattern(member, below, depth + 1)
                }
                _ => false,
            })
    }

    fn pattern_field(&mut self, ty: Type<'tu>, below_pointer_align: bool, depth: usize) -> bool {
        let mut ty = ty.canonical();
        for _ in 0..MAX_DEPTH {
            let element = ty.array_element();
            if element.kind() == cx::CXType_Invalid {
                break;
            }
            ty = element.canonical();
        }
        match ty.kind() {
            cx::CXType_Pointer | cx::CXType_LValueReference | cx::CXType_RValueReference => {
                !is_function(ty.pointee())
            }
            cx::CXType_MemberPointer => false,
            _ if ty.size_of().is_some() => self.holds(ty, depth),
            // It depends on a parameter (`T`, `Foo<T>`).
            _ => !below_pointer_align,
        }
    }

    /// Can something of this type keep an address?
    fn holds(&mut self, ty: Type<'tu>, depth: usize) -> bool {
        let ty = ty.canonical();
        match ty.kind() {
            kind if is_number(kind) => false,
            cx::CXType_Enum | cx::CXType_MemberPointer => false,
            cx::CXType_ConstantArray
            | cx::CXType_IncompleteArray
            | cx::CXType_Vector
            | cx::CXType_ExtVector => {
                let element = ty.array_element();
                if element.kind() == cx::CXType_Invalid {
                    // `array_element` does not know vector types; their elements are numbers.
                    matches!(
                        ty.kind(),
                        cx::CXType_ConstantArray | cx::CXType_IncompleteArray
                    )
                } else {
                    self.holds(element, depth)
                }
            }
            cx::CXType_Pointer | cx::CXType_LValueReference | cx::CXType_RValueReference => {
                !is_function(ty.pointee())
            }
            cx::CXType_Record => match std_name(ty.declaration()) {
                Some(name) => self.std_holds(&name, ty, depth),
                None => self.record(ty, depth).is_some(),
            },
            _ => true,
        }
    }

    fn std_holds(&mut self, name: &str, ty: Type<'tu>, depth: usize) -> bool {
        if STD_NONE.contains(&name) {
            return false;
        }
        // `template_args` gives an invalid type for an argument that is not a type (`array<T, 3>`).
        let arguments: Vec<Type<'tu>> = ty
            .template_args()
            .into_iter()
            .filter(|a| a.kind() != cx::CXType_Invalid)
            .collect();
        // With its own deleter the pointer owns what it points to, so it is as good as a member,
        // unless the object may be something else than the type says. Another deleter may delete
        // nothing, and a `shared_ptr` can be made with any deleter: both can keep a plain address.
        if name == "unique_ptr" {
            let [pointee, deleter] = arguments.as_slice() else {
                return true;
            };
            if std_name(deleter.canonical().declaration()).as_deref() != Some("default_delete") {
                return true;
            }
            let mut pointee = pointee.canonical();
            let element = pointee.array_element();
            if element.kind() != cx::CXType_Invalid {
                pointee = element.canonical();
            }
            return (pointee.kind() == cx::CXType_Record && may_be_subclass(pointee))
                || self.holds(pointee, depth + 1);
        }
        if STD_BY_ARGUMENTS.contains(&name) {
            return arguments.iter().any(|a| self.holds(*a, depth + 1));
        }
        true
    }
}

/// Is the class or template packed, or does it have an attribute libclang does not name?
fn has_layout_attribute(class: Cursor<'_>) -> bool {
    class.children().iter().any(|c| {
        matches!(
            c.kind(),
            cx::CXCursor_PackedAttr | cx::CXCursor_UnexposedAttr
        )
    })
}

fn is_function(ty: Type<'_>) -> bool {
    matches!(
        ty.canonical().kind(),
        cx::CXType_FunctionProto | cx::CXType_FunctionNoProto
    )
}

fn is_number(kind: cx::CXTypeKind) -> bool {
    matches!(
        kind,
        cx::CXType_Bool
            | cx::CXType_Char_U
            | cx::CXType_UChar
            | cx::CXType_Char16
            | cx::CXType_Char32
            | cx::CXType_UShort
            | cx::CXType_UInt
            | cx::CXType_ULong
            | cx::CXType_ULongLong
            | cx::CXType_UInt128
            | cx::CXType_Char_S
            | cx::CXType_SChar
            | cx::CXType_WChar
            | cx::CXType_Short
            | cx::CXType_Int
            | cx::CXType_Long
            | cx::CXType_LongLong
            | cx::CXType_Int128
            | cx::CXType_Float
            | cx::CXType_Double
            | cx::CXType_LongDouble
            | cx::CXType_Float16
            | cx::CXType_Float128
            | cx::CXType_Half
            | cx::CXType_Complex
            | cx::CXType_NullPtr
    )
}

/// The name of a standard class; `None` if it is not declared in `std`. A class nested in a
/// standard class (an iterator) or in a namespace that is not known has an empty name.
fn std_name(declaration: Cursor<'_>) -> Option<String> {
    let mut outermost = String::new();
    let mut parent = declaration.semantic_parent();
    for _ in 0..MAX_DEPTH {
        match parent.kind() {
            cx::CXCursor_TranslationUnit => break,
            cx::CXCursor_Namespace => outermost = parent.spelling(),
            _ => {}
        }
        parent = parent.semantic_parent();
    }
    if outermost != "std" {
        return None;
    }
    let known = scope_path(declaration).filter(|(namespace, name)| match namespace.as_slice() {
        [_] => !matches!(name.as_str(), "duration" | "time_point" | "path"),
        [_, inner] => matches!(
            (inner.as_str(), name.as_str()),
            ("chrono", "duration" | "time_point") | ("filesystem", "path")
        ),
        _ => false,
    });
    Some(known.map_or_else(String::new, |(_, name)| name))
}
