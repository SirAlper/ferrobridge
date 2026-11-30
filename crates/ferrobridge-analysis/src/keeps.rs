//! Where C++ has a place to keep a reference it is given (ADR-0014).
//!
//! A reference can outlive the call only if something that lives longer can hold an address: the
//! object whose method is called (or that is being constructed), an object the function returns, or
//! another parameter. If no such class can, the reference is bound without an annotation; otherwise
//! the user has to say that it is not kept. Global state is a place too, but no type shows it: that
//! is a documented limit.

use std::collections::BTreeSet;

use ferrobridge_ir::{AddressStorage, Class, Item, Module, Param, QualType, Type};

use crate::config::{Annotations, ReturnAnnotation};
use crate::plan::{AnnotationIssue, Assumption};
use crate::rules::{Known, TypeKey};

const PLACE_SUBCLASS: &str = "an object of it may be of a subclass";
const PROMISE_KEEPS_NOTHING: &str = "after a call returns, no object of the class (or of a subclass) refers \
     to something it was given by reference, or to something inside it; memory it owns and global data \
     are fine";

/// Who could keep a reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keeper {
    /// The object whose method is called, or that is being constructed.
    Object,
    /// An object the function returns.
    Return,
    /// The parameter at this position.
    Param(usize),
}

/// A place where a reference can be kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub(crate) keeper: Keeper,
    /// The full C++ name of the class (its `[classes]` key).
    pub(crate) class: String,
    /// What in the class can hold an address, for the user.
    pub(crate) why: String,
}

/// The object a function is called on or constructs.
#[derive(Debug, Clone)]
pub(crate) struct Object {
    pub(crate) class: TypeKey,
    /// Is it certainly of this class and not of a subclass (a constructor)?
    pub(crate) exact: bool,
}

/// The places of a function. `returned`: the return annotation.
pub(crate) fn places(
    object: Option<&Object>,
    params: &[Param],
    return_type: Option<&QualType>,
    returned: Option<ReturnAnnotation>,
    known: &Known,
) -> Vec<Place> {
    let mut places = Vec::new();
    let mut add = |keeper: Keeper, key: &TypeKey, exact: bool| {
        if let Some(why) = why(key, exact, known) {
            places.push(Place {
                keeper,
                class: class_key(key),
                why,
            });
        }
    };
    if let Some(object) = object {
        add(Keeper::Object, &object.class, object.exact);
    }
    if let Some(return_type) = return_type {
        // A returned reference or a `borrowed` pointer is not a new object: it belongs to the
        // receiver (that is what the annotation says), and that is a place of its own.
        let owned_pointer = matches!(return_type.ty, Type::Pointer { .. })
            && returned == Some(ReturnAnnotation::Owned);
        let passes_ownership = matches!(
            return_type.ty,
            Type::Record { .. } | Type::Vector { .. } | Type::UniquePtr { .. }
        );
        if owned_pointer || passes_ownership {
            if let Some((key, exact)) = class_in(&return_type.ty) {
                add(Keeper::Return, &key, exact);
            }
        }
    }
    for (index, param) in params.iter().enumerate() {
        if let Some((key, exact)) = class_in(&param.ty.ty) {
            add(Keeper::Param(index), &key, exact);
        }
    }
    places
}

/// The class a type gives access to, and whether the object is certainly of that class.
fn class_in(ty: &Type) -> Option<(TypeKey, bool)> {
    let target = match ty {
        Type::LValueRef { referent } => &referent.ty,
        Type::Pointer { pointee } | Type::UniquePtr { pointee } => &pointee.ty,
        Type::Record {
            name, namespace, ..
        } => return Some(((namespace.clone(), name.clone()), true)),
        Type::Vector { element } => return class_in(&element.ty),
        _ => return None,
    };
    match target {
        Type::Record {
            name, namespace, ..
        } => Some(((namespace.clone(), name.clone()), false)),
        // The elements of a `std::vector<T>` are exactly `T`.
        Type::Vector { element } => class_in(&element.ty),
        _ => None,
    }
}

/// What in the class can hold an address; `None` if nothing.
fn why(key: &TypeKey, exact: bool, known: &Known) -> Option<String> {
    let class = known.classes.get(key)?;
    if class.value {
        return None;
    }
    match &class.place {
        Some(place) => Some(place.clone()),
        None if !exact && class.subclass_place => Some(PLACE_SUBCLASS.to_owned()),
        None => None,
    }
}

/// The `[classes]` key of a class: its full C++ name.
fn class_key((namespace, name): &TypeKey) -> String {
    let mut path = namespace.clone();
    path.push(name.clone());
    path.join("::")
}

/// The result of reading the `[classes]` table.
#[derive(Default)]
pub(crate) struct ClassPromises {
    pub(crate) assumptions: Vec<Assumption>,
    /// Promises about classes that cannot keep anything.
    pub(crate) warnings: Vec<AnnotationIssue>,
    /// Promises about classes that do not exist.
    pub(crate) errors: Vec<AnnotationIssue>,
}

/// Records in `known` which classes are places, without those the user made a promise for.
pub(crate) fn mark_places(
    module: &Module,
    annotations: &Annotations,
    origin: impl Fn(usize) -> String,
    known: &mut Known,
) -> ClassPromises {
    let handed_out = handed_out(module);
    let mut promises = ClassPromises::default();
    let mut found = BTreeSet::new();
    for class in classes(module) {
        let key = (class.namespace.clone(), class.name.clone());
        let Some(entry) = known.classes.get_mut(&key) else {
            continue;
        };
        let place = match &class.storage {
            AddressStorage::None => None,
            AddressStorage::Possible { place } => Some(place.clone()),
        };
        let subclass_place = class.may_be_subclass && handed_out.contains(&key);
        let can_keep = !entry.value && (place.is_some() || subclass_place);
        let name = class_key(&key);
        let promise = annotations.classes.get(&name).and_then(|class| {
            found.insert(name.clone());
            class.keeps_no_references
        });
        if let Some(line) = promise {
            if can_keep {
                promises.assumptions.push(Assumption {
                    name,
                    subject: "objects".to_owned(),
                    annotation: "keeps_references = false".to_owned(),
                    promise: PROMISE_KEEPS_NOTHING.to_owned(),
                    origin: origin(line),
                });
            } else {
                promises.warnings.push(AnnotationIssue {
                    origin: origin(line),
                    message: format!(
                        "`{name}` cannot keep a reference (it can hold no address); \
                         `keeps_references = false` is not needed and was ignored."
                    ),
                });
            }
        } else if can_keep {
            entry.place = place;
            entry.subclass_place = subclass_place;
        }
    }
    for (name, class) in &annotations.classes {
        if !found.contains(name) {
            promises.errors.push(AnnotationIssue {
                origin: origin(class.line),
                message: format!(
                    "the class `{name}` was not found in the header. Write the full C++ name \
                     (`ns::Class`), or the Rust name of a template instantiation."
                ),
            });
        }
    }
    promises
}

/// The classes some signature hands out by pointer, reference or `std::unique_ptr`: an object
/// that comes from there may be of a subclass. All other objects Rust can have are made by a
/// constructor or returned by value, and are exactly of their class.
fn handed_out(module: &Module) -> BTreeSet<TypeKey> {
    let mut handed_out = BTreeSet::new();
    let mut add = |ty: &QualType| {
        let target = match &ty.ty {
            Type::LValueRef { referent } => &referent.ty,
            Type::Pointer { pointee } | Type::UniquePtr { pointee } => &pointee.ty,
            _ => return,
        };
        if let Type::Record {
            name, namespace, ..
        } = target
        {
            handed_out.insert((namespace.clone(), name.clone()));
        }
    };
    for item in &module.items {
        match item {
            Item::Function(function) => add(&function.return_type),
            Item::Class(class) => class.methods.iter().for_each(|m| add(&m.return_type)),
            _ => {}
        }
    }
    handed_out
}

fn classes(module: &Module) -> impl Iterator<Item = &Class> {
    module.items.iter().filter_map(|item| match item {
        Item::Class(class) => Some(class),
        _ => None,
    })
}
