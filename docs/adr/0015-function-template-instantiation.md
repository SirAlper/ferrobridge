# ADR-0015: Function template instantiation

**Date**: 2026-12-06
**Status**: accepted
**Deciders**: Alper (project owner)

## Context

ADR-0009 instantiates class templates and rejects function templates. In real libraries the small helpers are function templates:
- 36 of the 55 unbound items of PX4 `mathlib` are function templates (`constrain<T>`, `radians<T>`, `min<T>`…).
- In ArduPilot `AP_Math`, `wrap_180<T>`, `constrain_value<T>` and `safe_sqrt<T>` are declared in the header and defined in a `.cpp` file with explicit instantiations.

A function template has no type to alias, can be overloaded by other templates of the same name, and its exception specification can depend on its parameters or differ in an explicit specialization. Explicit specializations are bound today as ordinary functions (`negate<int16_t>` becomes `negate(i16)`).

## Decision

1. **The user lists the instantiations** in a new section, keyed by the template's full C++ name:
   ```toml
   [function_templates]
   "math::constrain" = ["float", "double"]
   "math::lerp" = ["float"]
   ```
   - Each element is one instantiation's template arguments in C++ syntax (`"float, int"` for two).
   - Every namespace-scope function template of that name in the bridge's headers is instantiated with each list.
   - Every argument is written: there is no deduction, and default template arguments are not used.
2. **The parser resolves the arguments through the synthetic unit**: `template <typename...> struct __ferrobridge_args {};` and `using __ferrobridge_fn_<i> = ::__ferrobridge_args<ARGS>;`.
   - libclang splits and resolves the arguments; an error is labelled with the entry.
   - The characters rejected in `[templates]` spellings are rejected here too.
3. **The signature comes from the template's pattern** with `type-parameter-0-N` replaced, the engine of ADR-0009 generalized to an argument list.
   - Dependent class references are tied to `[templates]` instantiations.
   - Any other dependent type leaves the function unbound with a reason. Examples: `typename T::type`, `enable_if`, `auto` or `decltype` returns.
   - Templates whose parameter count does not match, or that have non-type, template-template or pack parameters, are listed as not bound with a reason. So is a key that names no function template.
   - The IR records the instantiation (`Function::instance_of`); its format version becomes 7.
4. **The shim calls exactly the lowered signature**: `static_cast<R (*)(P...)>(&::ns::f<ARGS>)(args...)`. Either the specialization of exactly that type is called, or the shim does not compile.
5. **An instantiation may always throw**: it returns `Result` and its shim catches. The one exception is `[library] exceptions = false` (ADR-0011).
6. **Explicit specializations are not bound as functions of their own.** Calling the instantiation reaches them by C++ rules.
7. **Annotations** under `[functions."ns::f"]` apply to every instantiation, as to overloads. Naming follows the ADR-0005 amendment of the same date.

## Alternatives considered

### Alternative 1: extending `[templates]` (`constrain_f = "math::constrain<float>"`)
- **Pros**: One section for all templates; the user picks every Rust name.
- **Cons**: `[templates]` keys are Rust type names and its values types. One spelling can name several overloaded templates (`min/2`, `min/3`), which then need more names. `float` and `double` take two lines each time.
- **Why not chosen**: The function form differs enough that mixing them makes both harder to read and check.

### Alternative 2: finding the instantiations used in the headers automatically
- **Pros**: No configuration.
- **Cons**: As in ADR-0009 Alternative 2: a mention in a header does not mean the library defines it. Header-only templates would compile, declared-only ones would fail to link, and which to bind would be a guess.
- **Why not chosen**: Safety rule 1 (ask, don't guess).

### Alternative 3: a plain call `ns::f<ARGS>(args...)` in the shim, or binding through cxx directly
- **Pros**: Simpler generated code. A direct cxx binding would need no shim.
- **Cons**: A plain call runs overload resolution over every template of that name and can reach another template than the one whose signature was bound. cxx cannot name a template instantiation (`cxx_name` takes an identifier).
- **Why not chosen**: The cast makes "the function called is the one described" a compile-time fact.

### Alternative 4: using the pattern's `noexcept`
- **Pros**: `noexcept` templates would return values, not `Result`.
- **Cons**: The specification may be dependent (`noexcept(noexcept(a + b))`). An explicit specialization, possibly in a header outside the bridge, may throw while the pattern does not. An exception through a function bound as non-throwing is undefined behavior.
- **Why not chosen**: Most restrictive default. Few templates declare `noexcept`, and libraries without exceptions already have `[library] exceptions = false`.

## Consequences

### Positive
- PX4 `mathlib`: 21 function templates bind directly and 12 more with `matrix::Dcm<float>`. Expected coverage goes from 91/146 to at least 111/146.
- `AP_Math`'s declared-only templates bind against the library's explicit instantiations.
- Explicit specializations no longer appear under a misleading plain name.

### Negative
- A template whose body does not compile for the given type (a `static_assert`) is a compile error in the shim, reported by the C++ compiler, not by ferrobridge.
- A declared-only template that the library does not instantiate is a link error (as for class templates in ADR-0009).
- Non-throwing templates still return `Result` unless the library promises `exceptions = false`.
- Bridges that bound an explicit specialization as a plain function lose that function. It comes back through `[function_templates]`, under the instantiation's name.

### Risks
- The pattern's representation may differ between libclang versions. Mitigation: the same snapshots on libclang 16 (CI) and 23.
- Generalizing the substitution engine could change class template output. Mitigation: the `templates` snapshot and both demos must stay byte for byte the same.
