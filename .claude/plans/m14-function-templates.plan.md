# Plan: Function templates (Milestone 14)

**Source**: `docs/adr/0015-function-template-instantiation.md` (accepted 2026-12-06) and the ADR-0005 amendment of the same date
**Inputs**:
- `docs/adr/0009-multi-header-bridges-and-template-instantiation.md` (the substitution engine for class templates)
- `.claude/plans/m8-px4-measurement.md` (36 of the 55 unbound `mathlib` items are function templates)
- An inventory of PX4 `v1.18.0` and ArduPilot `AP_Math`, and probes with `ferrobridge parse` on `main` (`d7f9345`), 2026-12-06
**Complexity**: Large (parser, IR, analysis and code generation; one TOML section; no runtime change)
**Status**: Complete (2026-12-08); approved 2026-12-06. Planned for the Antigravity trial (tasks written by Claude, implemented by Antigravity, audited by Claude); after the trial was paused, Claude implemented the tasks
**Start**: `main` at `d7f9345`

## Summary
The user names a function template and its concrete types in `ferrobridge.toml`:
```toml
[function_templates]
"math::constrain" = ["float", "double"]
```
In Rust these become `constrain_f32(v, lo, hi)` and `constrain_f64(...)`, without `unsafe` and without copied flags.

**Measurable goal:**
- PX4 `geo` + `mathlib`: at least 111 of 146 items reachable (91 today), up to 124 if the `Utilities` functions bind with `matrix::Dcm<float>`.
- `AP_Math`: `wrap_180`, `constrain_value` and `safe_sqrt` bound for `float` and `double`, linked against the library's own explicit instantiations, and tested.

## What the inventory showed
PX4 `mathlib` (`v1.18.0`):

| Group | Items | In M14 |
|---|---|---|
| `Limits.hpp`: `min` ×2, `max` ×2, `constrain`, `isInRange`, `radians`, `degrees` | 8 | bound |
| `Functions.hpp`: `signNoZero`, `sq`, `expo`, `superexpo`, `deadzone`, `expo_deadzone`, `interpolate`, `sqrt_linear`, `lerp`, `negate`, `countSetBits`, `countTrailingZeros` | 12 | bound |
| `SearchMin.hpp`: `abs_t` | 1 | bound |
| `Utilities.hpp`: 12 functions (`getEulerYaw`, `updateYawInRotMat`, …) | 12 | depends on instantiating `matrix::Dcm<float>` and `matrix::Quaternion<float>`; measured in T06 |
| `interpolateN`, `interpolateNXY` (`size_t N`, array references) | 2 | out of scope (non-type parameter) |
| `goldensection` (a function pointer parameter) | 1 | out of scope |

`AP_Math` declares `wrap_180<T>`, `constrain_value<T>`, `safe_sqrt<T>`, `is_zero<T>` and others in `AP_Math.h` and defines them in `AP_Math.cpp` with explicit instantiations (38 lines). This is the case where the header has only a declaration. `is_equal` (an `enable_if` return type), the variadic `sq`/`norm` and `MIN`/`MAX` (`auto … -> decltype`) stay unbound, with a reason.

**Found on the way:** an explicit specialization of a function template is bound today as an ordinary function. In PX4, `template <> constexpr int16_t negate<int16_t>(int16_t)` becomes `negate(i16)` in Rust. The function called is the right one, but the name hides that only one type exists, and once instantiations are bound the same C++ function would get two Rust functions. Explicit instantiation declarations (`extern template int f<int>(int);`) appear as `UnexposedDecl` ("not recognized"), named after the namespace; that is left for later.

## Decisions
1. **TOML.**
   - A new section `[function_templates]`.
   - The key is the template's full C++ name, as in `[functions]`: no leading `::`, no `<…>`.
   - The value is a non-empty list. Each element is one instantiation's template arguments in C++ syntax, separated by commas (`"float"`, `"float, int"`).
   - It is not part of `[templates]`: there, the key is a Rust type name and the value a class type. One key covers overloaded templates (`min/2`, `min/3`), and a list keeps `float` and `double` on one line.
2. **Matching.**
   - Every namespace-scope function template with that name in the bridge's headers is instantiated with every argument list.
   - The following become `Unsupported` with a reason, never skipped silently:
     - a template whose parameter count does not match;
     - a template with a non-type, template-template or pack parameter.
   - A key that matches no function template becomes `Unsupported` with a reason (`construct: "function_template_instance"`), like a `[templates]` entry that is not a class template.
3. **Resolving the arguments.**
   - The synthetic unit declares `template <typename...> struct __ferrobridge_args {};` once, and `using __ferrobridge_fn_<i> = ::__ferrobridge_args<ARGS>;` for each instantiation. libclang splits and resolves the arguments (`template_args()`), so commas inside nested templates are no problem.
   - A non-type argument (`3`) is a compile error, labelled with the entry: `` `[function_templates]` "math::constrain" = "float": … ``.
   - The same character checks as for `[templates]` keep anything but types out of the unit.
4. **Substitution.**
   - The M6 engine (`type-parameter-0-N`) is generalized: `Env` carries the argument list, and the class instantiation being lowered if there is one.
   - Dependent class references (`const matrix::Vector3<T>&`) are tied to `[templates]` instantiations as before.
   - Every other dependent type becomes an unsupported type, so the function is not bound: `typename T::type`, `enable_if`, `auto`/`decltype` returns.
5. **IR.**
   - `Function` gets `instance_of: Option<FunctionInstance>`: the template's name, the arguments as IR types, and their C++ spelling (clang's canonical spelling, e.g. `float`, `matrix::Vector3<float>`).
   - `name`, `namespace` and `location` are the template's.
   - `IR_FORMAT_VERSION` 6 → 7. In every parser snapshot only that line changes.
6. **Explicit specializations** are not bound as functions of their own. Calling the instantiation reaches them by C++ rules.
7. **Exceptions.**
   - An instantiation may always throw: it returns `Result`, and its shim is inside `try/catch`.
   - The one exception is `[library] exceptions = false`.
   - Why: the pattern's `noexcept` may be dependent, and an explicit specialization, maybe in another header, may have a different exception specification. Specializations are not searched for.
8. **Calls.** An instantiation is always called through a shim that selects exactly the lowered signature:
   ```cpp
   return static_cast<float (*)(float, float, float)>(&::math::constrain<float>)(val, min_val, max_val);
   ```
   - A plain `math::min<float>(a, b)` goes through overload resolution over every `min` template and may reach another template than the lowered pattern. The cast picks the specialization of exactly that type or does not compile.
   - A `const T` return is kept in the cast type.
9. **Naming (ADR-0005 amendment).**
   - If every function in an overload set is an instantiation of one and the same template, the suffix comes from the template arguments (`constrain_f32`, `constrain_f64`); a single instantiation has no suffix (`constrain`).
   - Otherwise ADR-0005 rule 3 applies unchanged (`min_f32_f32`, `min_f32_f32_f32`).
   - The Rust documentation says `C++: math::constrain<float>`.
10. **Annotations.** `[functions."math::constrain"]` applies to every instantiation, as to overloads. No new key form.

## Out of scope
- Function templates that are members of a class or class template.
- Non-type, pack and template-template parameters.
- Argument deduction and default template arguments: the user writes every parameter.
- Explicit instantiation declarations (`UnexposedDecl`, see above).
- `ferrobridge suggest` printing `[function_templates]` lines.

## Tasks
| Task | Subject | Files | Depends on | Size |
|---|---|---|---|---|
| T01 | Read and check `[function_templates]` | `analysis/src/config.rs` | — | small |
| T02 | Explicit specializations are not bound as functions | `parser/src/lower.rs`, a new fixture | — | small |
| T03 | Parser instantiations (decisions 2–5), IR v7 | `parser`, `ir` | T02, this ADR | large |
| T04 | Analysis (decisions 7, 9, 10); CLI and `ferrobridge-build` wiring | `analysis`, `cli`, `build` | T01, T03 | medium |
| T05 | Code generation: the shim cast, the safe layer, an e2e fixture | `codegen`, `e2e` | T04 | large |
| T06 | Demos and docs: PX4 and `AP_Math` entries and tests, `coverage.py`, READMEs, CHANGELOG | `demo`, `docs` | T05 | medium |

T01 and T02 start from `d7f9345` and touch different files. The task files of T03–T06 are written when the task before merges, since their start commit is known only then.

## Negative cases (tests in T03/T05, and the audit)
1. Two templates with the same name and parameter count (`f(T)`, `f(T*)`): each call reaches its own; the `T*` one is not bound without an annotation.
2. `f(T)` and `f(const T&)` together: the cast selects each by its type.
3. A template returning `T&`/`const T&`: ADR-0006 and ADR-0014 apply.
4. `typename T::value_type`, an `enable_if` return, `auto`/`decltype` returns: not bound, with a reason.
5. Non-type, pack and template-template parameters, and a count mismatch: not bound, with a reason.
6. A `noexcept` pattern whose specialization throws: Rust gets `Err` (e2e).
7. An injection attempt (`float>(); void evil(); x<int`): `InvalidArgument`.
8. A non-type argument (`"3"`): a diagnostic labelled with the entry.
9. A class type argument taken by value (`f(T)`, `T = Vec3`): the existing "class by value" rule.
10. A member function template: still not bound.

Known limits, documented (a compile or link error, not undefined behavior):
- A template whose body does not compile for the type (the `static_assert` in `negate<int8_t>`) fails in the shim.
- A template that is only declared and not instantiated by the library fails to link.

## Success criteria
- PX4: `coverage.py` reports at least 111/146; `check.sh` passes with new Rust calls (`constrain`, `radians`, and `negate` for `i16` reaching the specialization).
- `AP_Math`: the functions above bound and tested against the library's explicit instantiations.
- The generated code of the existing fixtures is unchanged; parser snapshots change only in the IR version line.
- No new `unsafe` outside `clang.rs`. All 10 CI jobs green, libclang 16 and MSRV included.

## Risks
- **libclang versions** may show a function template's pattern differently between 16 and 23. Mitigation: the same snapshots in the libclang 16 CI job.
- **The substitution engine grows:** the `Env` change must not break class templates. Mitigation: the `templates` snapshot and both demos stay byte for byte the same (a T03 criterion).
- **The trial:** T03 and T05 are large. If Antigravity misses them in the first round, the task is split; the scope does not grow.

## Implementation notes
The Antigravity trial was paused on 2026-12-07; Claude implements the tasks, with the task files in the owner's notes as the specification.

- **T01** (PR #14, `1c2e22b`): `[function_templates]` is read by `Annotations` (`FunctionTemplateEntry`, `function_instantiations()`), with line numbers for the four error cases. As planned.
- **T02** (PR #15, `4503fd2`): an explicit function template specialization is `Unsupported` (`function_template_specialization`). New fixture `function_templates`. As planned.
- **T03**:
  - The parser instantiates function templates from `ParseOptions::instantiate_functions`.
  - Deviations from the plan:
    - `FunctionInstance` has `args` and `spelling` but no template name: `Function::name` and `namespace` already are the template's.
    - Decision 7 is implemented in the parser: an instantiation's `noexcept` is always `false`. The existing exception rule of the analysis then gives `Result` and `try/catch`, so T04 needs no rule of its own.
    - A function template that is declared and then defined is now listed once instead of twice.
    - The reason for an uninstantiated function template now says how to bind it, so the `unsupported` snapshot changes in that line as well as in the version line.
  - libclang facts that shaped the code:
    - `clang_Cursor_getNumArguments` returns -1 for a `FunctionTemplate`, so the parameters are its `ParmDecl` children.
    - A parameter pack is a `TemplateTypeParameter` whose second token is `...`.
  - The CLI and `ferrobridge-build` pass an empty list until T04, so a `[function_templates]` section is read and checked but has no effect yet.
- **T04**:
  - `FunctionPlan::instance` (`FunctionInstancePlan`: the C++ arguments, and one Rust word per argument) carries the instantiation to code generation.
  - Naming follows decision 9. "The same template" is recognized by the C++ name and the template's location, which the IR gives every instantiation.
  - A class argument is named by its Rust name (`zero_Point`), and an instantiation without parameters gets the argument suffix too.
  - Skipped instantiations are listed as `ns::f<args>`, with clang's canonical spelling of the arguments.
  - Decision 10 needed no change: the annotation key is the template's full name, which every instantiation has.
  - The CLI and `ferrobridge-build` pass `[function_templates]` to the parser.
  - Until T05 the generated code binds an instantiation directly through cxx (`#[cxx_name = "neg"] fn neg_f32(…)`). That resolves the specialization from the function pointer type, not through the planned shim cast.
- **T05**:
  - `FunctionInstancePlan` also carries the instantiation's C++ return and parameter types (`cpp_return`, `cpp_params`). The analysis spells them from the IR at global scope: integers by their underlying builtin type, classes and enums by their full path (`::m::Pair<float>` for a class template instantiation), `const` after what it qualifies. An instantiation whose type cannot be spelled would be skipped with a reason; every type the analysis accepts can be spelled, so this is a guard only.
  - Every instantiation needs a shim, which calls `static_cast<R (*)(P...)>(&::ns::f<ARGS>)(args)`. The template arguments are written as clang spells them; the synthetic unit already resolved that spelling at global scope.
  - Errors and documentation name the instantiation (`m::neg<short>`).
  - The `function_templates` fixture gained `pick` (two templates of one name, a call would be ambiguous), `checked` (a specialization that throws) and `cube` (defined and explicitly instantiated only in `impl.cc`), and joined the e2e crate.
  - Finding about decision 7: C++ requires an explicit specialization of a template with a non-dependent `noexcept` to be `noexcept` as well (clang rejects it otherwise). A specialization can only throw where the pattern does not when the exception specification depends on the template parameters (`noexcept(sizeof(T) > 4)`), which `checked` tests. Treating every instantiation as throwing is still safe; it is stricter than needed for a non-dependent `noexcept`. Whether to trust a non-dependent `noexcept` is left to the owner (an ADR-0015 amendment if so).
- **T06**:
  - PX4: `[function_templates]` lists 33 templates of `Limits.hpp`, `Functions.hpp`, `SearchMin.hpp` and `Utilities.hpp`; `[templates]` gained `Dcmf` and `Quaternionf` for `Utilities`. `coverage.py` reports **124/146 (85%)**, the plan's upper bound; CI's minimum went from 88 to 120. `interpolateN`, `interpolateNXY` (non-type parameter) and `goldensection` (a function pointer) stay unbound, as planned.
  - `coverage.py` counts an explicit function template specialization as bound when the bridge binds the instantiation that reaches it (`/// C++: \`math::negate<short>\``), and shows the reason for function templates that are not instantiated.
  - The PX4 module has a fourth command, `templates`: `constrain` (float, int), `radians<double>`, `max` with three parameters, `countTrailingZeros`, `negate<int16_t>` (the specialization: `negate(INT16_MAX)` is `INT16_MIN`, the pattern would give -32767), `negate<float>`, and `getEulerYaw`/`updateYawInRotMat` over `Quaternionf` and `Dcmf`. 26 checks pass in SITL (macOS, libclang 23).
  - `AP_Math`: `wrap_180`, `wrap_180_cd`, `wrap_PI`, `constrain_value` (also `int`), `safe_sqrt` and `safe_asin` for `float` and `double`, tested against the explicit instantiations in `AP_Math.cpp`; 343/412 (83%). `is_zero<T>` is left out: `is_zero(float)` and `is_zero(double)` are already bound as plain functions, and the instantiations would only add a second name for them.
  - **Deviation (a T05 bug found by PX4):** the cast spelled a `const` return directly (`float const (*)(…)` for PX4's `const T expo(…)`), and clang's `-Wignored-qualifiers`, which PX4's `-Wextra -Werror` makes an error, rejected the shim. The `const` is part of the function's type (without it the cast does not compile), so the analysis now spells it as `::std::add_const_t<float>`, which clang does not warn about; GCC 13 and 14 warn about neither form (checked on Compiler Explorer). Decision 8 still holds. The `function_templates` fixture gained `damp` (a `const T` return), and the e2e crate compiles the shims with `-Werror=ignored-qualifiers`.
  - Found on the way: PX4's `make` deletes the build directory when CMake configuration fails, e.g. on a stale `FERROBRIDGE_EXECUTABLE` in `CMakeCache.txt`. Configuring with `cmake -D FERROBRIDGE_EXECUTABLE=…` as CI does avoids it.
