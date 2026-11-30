# ADR-0014: References that C++ may keep

**Date**: 2026-11-30
**Status**: accepted
**Deciders**: Alper (project owner)

## Context

A `const T&` parameter, and a non-const reference to a class, is bound without an annotation and assumed to be used only during the call (`param_type` in `rules.rs`). If C++ keeps it, safe Rust gets a dangling reference: `explicit Keeper(const double& x) : r(x) {}` becomes `Keeper::new(x: &f64) -> Result<Keeper>`, with no lifetime. This contradicts "ask, don't guess", and is in 0.1.0. Milestone 11 closed the neighbouring hole (a *reference* returned from a method that takes one, ADR-0006 amendment) and left this one open, because an annotation on every reference parameter could make most C++ APIs unusable by default.

The hole is wider than one constructor. 16 ways to keep a reference were written in one header, generated with the M11 generator and called from Rust code with no `unsafe`. **All 16 were bound without an annotation, and all 16 are a heap-use-after-free under AddressSanitizer:**

| Where C++ keeps it | Cases |
|---|---|
| The class's own reference or pointer field | constructor, setter, template instantiation, copy constructor (copies the kept reference), `T&` constructor |
| The class's storage, not visible in its own fields | base class, by-value member, container of pointers, `std::string_view`, PIMPL (`std::shared_ptr<Impl>`) |
| An object the function returns | `unique_ptr<Keeper> make(const T&)`, `Keeper make(const T&)` |
| Another parameter | `void attach(Setter& to, const T& x)` |
| **No reference parameter: the receiver** | `Child Parent::child() const`, where `Child` points into the parent |
| Global state | `void set_default(const T&)`, and a method that publishes `this` |

Two details matter for any solution. A `&str` argument is copied into a temporary `std::string` inside the Rust wrapper, so a kept `const std::string&` dangles even if the caller keeps the `&str` alive. And a receiver is a reference too, so a rule about "parameters" alone is not enough.

## Decision

**Ask only where C++ has a place to keep the reference.** Most C++ classes have none; the type tells us.

1. **A class "can hold an address"** if, following fields (whatever their access), base classes and by-value members recursively, it contains a reference, a data pointer, a view or callable (`std::string_view`, `std::span`, `std::reference_wrapper`, `std::function`...), or a type whose content cannot be seen (PIMPL, an unknown `std` type, a smart pointer to a polymorphic class). Numbers, enums, arrays of them, `std::string`, and `std::vector`/`unique_ptr`/`optional`... of types that cannot hold an address do not count. Anything unknown counts. A virtual method of a non-`final` class counts as a place too: the object may be a subclass.
2. **A reference needs an annotation if the function has a place for it:** the receiver (or the object being constructed), an object it returns (by value, `unique_ptr`, `owned` pointer, inside a vector), or another parameter, whose class can hold an address. The receiver itself is such a reference if the result or a parameter is such a place. `const` does not remove a place (`mutable` members, handles writing through a pointer).
3. **Two ways to answer**, both promises, listed as assumptions:
   - for a whole class: `[classes."ns::Buffer"] keeps_references = false` — after a call returns, no object of the class refers to something it was given by reference or to something inside it (memory it owns and global data are fine). This removes the class as a place;
   - for one parameter: the existing `params.x = "borrowed"`, or `params.this = "borrowed"` for the receiver (`this` cannot be a parameter name in C++).

   If neither is true, `skip = true`. `ferrobridge suggest` prints the class line first.
4. **Lifetimes** (`Keeper<'a>`) are a later, separate decision (Alternative 4). They turn "left out" into "bound" for classes that really keep a reference; they are not needed for soundness.
5. **What stays a documented limit:** global state, and addresses stored as integers or behind a cast. No type shows them.

It changes generated code, so it belongs in 0.2.0, not in a 0.1.x patch (ADR-0012). Items that now need an annotation are listed as not bound with the reason and a suggestion.

### Measurements

Generator of commit `6452aca` (branch `m11/px4-demo`), with each project's own `ferrobridge.toml`. The class test was done outside the generator with libclang's Python bindings on the instantiated types. "Functions" are bound functions, methods and constructors that would stop being bound until annotated; "lines" are the `params.x` lines that would bring them back.

| Set | Bound | With an unannotated reference | Every reference (Alt. 1) | Same, without operators | Own class, fields in the IR, unknown types count (Alt. 2) | **This decision** | Classes that can hold an address |
|---|---|---|---|---|---|---|---|
| `tests/fixtures` (20 of 21; `syntax_error` does not parse) | 168 | 31 | 31 functions, 33 lines | 21, 23 | 0 | **0** | 0 of 42 |
| `demo/ap_math` (has 58 assumptions) | 515 | 189 | 189 functions, 287 lines | 129, 229 | 5 functions, 15 lines | **0** | 0 of 12 |
| `demo/px4` (has 22 assumptions) | 96 | 17 | 17 functions, 18 lines | 17, 18 | 2 functions, 4 lines | **0** | 0 of 10 |

These are value-heavy libraries, so the zero is not representative. Five installed libraries with no `ferrobridge.toml` (so everything with a raw pointer is already left out), as a stress test:

| Library | Bound | Every reference: functions / lines | Own class only: functions / lines | **This decision: functions / `params` lines / class lines** |
|---|---|---|---|---|
| FTGL 2.1.3-rc5 | 53 | 5 / 5 | 0 / 0 | 0 / 0 / 0 |
| spdlog 1.17.0 (4 headers) | 27 | 7 / 8 | 2 / 2 | 3 / 5 / 1 |
| yaml-cpp 0.9.0 (9 headers) | 80 | 47 / 50 | 13 / 13 | 13 / 16 / 3 |
| tinyxml2 11.0.0 | 92 | 18 / 14 | 11 / 11 | 26 / 28 / 10 |
| z3++ 5.4.1 | 541 | 299 / 359 | 123 / 135 | 394 / 511 / 28 |

tinyxml2 and z3++ cost more than "every reference" because receivers count. In z3++ the question is right: 30 of 31 classes can hold an address (objects point to their `context`), and safe Rust can drop the context first. It is the case for lifetimes, not for promises. "Class lines" is the number of distinct classes that act as a place; it is an upper bound on `[classes]` lines, not a claim that each promise would be true.

Not counting `const` receivers and parameters as places would save 2 of 13 functions in yaml-cpp, 13 of 394 in z3++ and none elsewhere; virtual methods add 7 of 26 in tinyxml2 and none elsewhere. Comparing the kept type with the parameter's type (M11's rule: a number is not another kind of number) removed nothing in any set, so it is not part of the rule.

### How many of the 16 cases each option stops

| Option | Stopped | Still bound |
|---|---|---|
| Today | 0 | all |
| Alt. 1: every reference parameter | 14 | both receiver cases |
| Alt. 2: own class, direct reference/pointer fields | 5 | base, member, container, view, PIMPL, returned objects, other parameter, receivers, global |
| Alt. 2 with unknown types counted, or own class tested recursively | 10 | returned objects, other parameter, receivers, global |
| **This decision** | **14** | global state (`set_default`, publishing `this`) |

## Alternatives considered

### Alternative 1: require an annotation on every reference parameter
- **Pros**: simple; no class analysis; also covers a parameter kept in global state.
- **Cons**: 287 lines for `AP_Math` (which has 58 assumptions today), in a library where no class can hold an address; still misses receivers.
- **Why not chosen**: promises written by the hundred are not read. They cost the trust in the assumptions list that ADR-0006 depends on, and the library that is not bound by default is the common one.

### Alternative 2: only constructors and methods of classes with reference or pointer fields in the IR
- **Pros**: analysis only; the IR has private fields.
- **Cons**: the IR has no base classes and no content for types outside the bridge. Trusting only visible pointers stops 5 of 16 cases; treating everything unknown as a pointer gives false positives (`SCurve`, `SplineCurve` in `AP_Math`: arrays and unnamed structs; a nested enum in PX4). Functions that return the holder are not covered.
- **Why not chosen**: it leaves most of the hole open. The recursive test needs the parser, where the same walk already exists for destructors (`record_lifetime`).

### Alternative 3: keep the documented limit, with or without warnings
- **Pros**: no change; with a warning per reference parameter, at least visible.
- **Cons**: safe Rust has undefined behavior in ordinary C++ patterns, and the README has to say so; 189 functions to warn about in `AP_Math`, where no class can hold an address.
- **Why not chosen**: contradicts safety rule 1, and this rule costs the existing projects nothing. Limit plus `skip = true` requires the user to know the problem in advance.

### Alternative 4: bind such classes with a lifetime
A spike with cxx 1.0.205 (`type Keeper<'a>;`, `UniquePtr<Keeper<'a>>`, `Pin<&mut Keeper<'a>>`) works: a dangling constructor argument, a dangling setter argument and a wrong drop order are compile errors.
- **Pros**: binds classes that really keep references; the compiler enforces it instead of a promise.
- **Cons**: the generator still has to know *which* class and parameter (`params.x = "kept"`), so it does not replace the rule above. cxx's opaque types are covariant, so a `const` method that keeps its argument compiles and dangles (checked); such methods would have to be refused. The lifetime has to reach everything derived from the holder (copies, returned holders). Kept `const std::string&` would need `&'a CxxString` instead of `&str`. All wrapper types get generics.
- **Why not chosen now**: additive and large; it fits after the rule, as `"kept"` next to `"borrowed"`.

### Alternative 5: one library-wide promise (`[library] keeps_references = false`, like ADR-0011)
- **Pros**: one line.
- **Cons**: a broken `exceptions = false` ends the program; a broken promise here is undefined behavior, and one line for 500 functions cannot be checked by reading the source.
- **Why not chosen**: the class promise is the largest unit that can be checked in one place.

## Consequences

### Positive
- A simple invariant: except through global state, no C++ object reachable from safe Rust refers to something Rust lent it, unless a listed promise is wrong.
- No new line and no lost item in the fixtures, the `AP_Math` demo and the PX4 demo.
- One promise per class, next to the class's definition, can be reviewed.

### Negative
- Pointer-heavy libraries lose items until annotated (tinyxml2 28%, yaml-cpp 16%, z3++ 73% of the functions bound today). This is a breaking change for 0.1 users of such libraries.
- A class that truly keeps references stays unbound until lifetimes exist.
- A private field added in a C++ update can make items disappear from the bridge (with a warning).
- More work in the parser, and a list of known `std` types to maintain.

### Risks
- The class test wrongly says "cannot hold" → the hole stays open for that class. Mitigation: unknown counts as holding, the list of harmless `std` types is an allow list, and the 16 cases become fixtures with the two global ones marked as known limits.
- libclang 16 (the minimum) has no call that lists the base classes of an implicit template instantiation. Mitigation: read the template's base specifiers; if one depends on a template parameter, count it as holding. The measurement used a newer libclang.
- A wrong `keeps_references = false`. Mitigation: the assumptions list, the exact wording of the promise, and the README.
- Global state remains. Mitigation: the README limit, narrowed to that.

## Accepted with
- The rule as written, for 0.2.0, with `[classes]` as a new table in `ferrobridge.toml`. Receivers are part of it (point 2).
- Lifetimes (Alternative 4) are not decided here; they need their own ADR (point 4).
- Implemented as described in the amendment below (plan: `.claude/plans/adr-0014-kept-references.plan.md`).

## Amendment (2026-11-30, implementation)
- **Subclasses (replaces "a virtual method of a non-`final` class counts as a place too" in point 1).** The virtual method is only one of four ways in: a non-virtual method that calls it, a function that returns `std::unique_ptr<Shape>`, and one that takes `Shape&` were bound too, and all four are a use after free. Now a polymorphic, non-`final` class is a place wherever an object of it is reached through a pointer or a reference, if some public signature of the bridge's headers hands it out by pointer, reference or `std::unique_ptr`. Objects Rust makes itself (constructors, returns by value, elements of a `std::vector`) are exactly of their class. No set of the table needs a line for it; of the stress libraries only spdlog changes (3 to 8 functions). Without "handed out" the `classes` fixture would lose two methods for nothing.
- **`shared_ptr` and `weak_ptr` always hold, and `unique_ptr` holds unless its deleter is `std::default_delete`** (stricter than point 1): a `shared_ptr<const T>(&x, [](auto*) {})` keeps a plain address.
- **Base classes of template instantiations** are read from the template for every libclang version, so the answer does not depend on the version (libclang lists them only since 20). A field that depends on a parameter counts as unknown, unless the instantiation's alignment is below the target's pointer alignment and the template is not packed. `#pragma pack` is not visible to libclang, so a packed base whose pointer exists only as a substituted parameter is missed; that is part of the limit in point 5.
- **A class of the standard library is known by name; its body is not read.** The list is in `crates/ferrobridge-parser/src/storage.rs`.
- **Checked with the generator:** 18 of 20 cases are not bound (`tests/fixtures/kept_references`), the two global ones are a tested limit. The bridges of `AP_Math` and PX4 are byte for byte the same as before.

## References
- ADR-0006 (annotations; its Milestone 11 amendment names this gap), ADR-0010 (value types cannot hold an address), ADR-0011 (library-wide promises), ADR-0012 (what may change in which release)
