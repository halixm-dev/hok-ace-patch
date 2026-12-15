---
name: rust-style-guide
description: Google Rust Style Guide conventions for API design, module layout, imports, ownership, traits, naming, docs, unsafe code, and implementation patterns. Use when writing, refactoring, or reviewing Rust code.
---

# Google Rust Style Guide

Apply every rule relevant to the code being written, refactored, or reviewed. Follow the official Rust Style Guide (`rustfmt`) and Rust API Guidelines wherever this guide does not override them.

First classify the target:

- **Library code** (reusable across crates/projects): API design rules are binding.
- **Application code** (single-purpose binary/app): API design rules are strong recommendations; favor simplicity and directness over premature generalization.

## Code organization and imports

- **Leaf module naming**: Name a leaf module and its `.rs` file after its primary user-defined item (`struct Foo` → `mod foo` / `foo.rs`).
- **Non-leaf modules**: Limit non-leaf modules to `mod` declarations and `pub use` re-exports (at most minimal glue code). Leaf modules may contain `mod test` and FFI bridge modules (e.g., `#[cxx::bridge]`).
- **Explicit imports**: Import items explicitly and avoid defining preludes. Exceptions: `use super::*` in inline modules, `use Enum::*` inside that enum's methods or functions primarily operating on it, `pub use sub::*` in non-leaf modules, private C++ namespace-merging modules, or reviewer-approved third-party preludes.
- **One module per `use`**: Match `imports_granularity = Module` — keep `::` out of `{...}` blocks (`use foo::bar::{Bar, Baz};`, not `use foo::{Foo, bar::Bar};`).
- **Locally-scoped trait imports**: Import traits inside function bodies unless their methods are used extensively across the file.
- **Qualify foreign free functions**: Import the module and call `module::func()`, except for sufficiently disambiguated C++ free functions or collision-prone module names.
- **Unqualified types and traits**: Import types and traits and reference them unqualified (`Regex`), except ambiguous common names (`io::Error` or `use std::io::Error as IoError`), large type groups (like `hir`), macros/generated code, or dependency-heavy files.

## Formatting

- Format with `rustfmt` (`max_width = 100`, `hex_literal_case = Lower`, `format_macro_matchers = true`). Escape invisible characters in literals (e.g., `\u{200D}`).
- Restrict `#[rustfmt::skip]` to purposeful manual alignment (such as matrices or aligned tables) or generated code; keep formatting enabled for all other code.

## Ownership and borrowing

- **Unique ownership first**: Prefer unique ownership and borrowing over `Rc` and `Arc`; use shared ownership only when the alternative borrowing graph is unreasonably complex.
- **Borrow over deep copies**: Prefer borrowing over `.clone()`. Use `.clone()` when a genuine deep copy is needed or borrowing relationships become excessive. (Cloning `Rc`/`Arc` is shallow and expected.)

## Function signatures and errors

- **Flexible immutable references**: Accept `&T` (not `&Box<T>`), `&[T]` (not `&Vec<T>`), `&str` (not `&String`), and `Option<&T>` (not `&Option<T>`), unless expecting non-linear text such as a rope/cord.
- **Iterators vs. `Vec<T>` returns**: In libraries, prefer returning concrete iterators or `impl Iterator` over `Vec<T>`. Return `Vec<T>` when callers need an owned or randomly indexed vector, the implementation naturally builds one, or in application code when simpler.
- **Iterators vs. slices in parameters**: In reusable libraries, accept iterators or `impl IntoIterator` when only iterating. In application code, `&[T]` is fine when simpler.
- **`impl Into<T>`**: Use in library APIs only when call-site ergonomics outweigh generic signature complexity and code bloat; almost never in application code.
- **Enums over `bool`**: Use an `enum` parameter when a `bool`'s purpose is not obvious; if keeping `bool`, clarify it with an inline comment at call sites.
- **Error reporting**:
  - `Option` — obvious single-cause absence or mismatch (e.g., `checked_add`).
  - `Result` — recoverable failures where callers need context to handle or distinguish causes (e.g., I/O).
  - `panic!` — bugs and violated invariants (developer-facing binaries and tests may panic more freely).

## Types and traits

- **Newtypes vs. type aliases**: Use a newtype when the type has distinct semantics, warrants its own API, may change underlying representation later, or prevents mix-ups (e.g., `Day`, `Month`, `Year`).
- **Named fields**: Prefer structs with named fields over tuples and multi-field tuple structs. Exceptions: single-field newtypes and very local, unambiguous contexts.
- **Proactive vs. on-demand impls**: Add trait impls proactively in low-level libraries and as needed in application code.
- **Standard library traits**: Implement matching `std` traits (e.g., `FromStr`) instead of custom methods with the same semantics; keeping both for discoverability is acceptable.
- **Derive first**: Use `#[derive(...)]` over manual implementations whenever possible.
- **Generics vs. `dyn Trait`**: In libraries, prefer generics (`T: Trait` / `impl Trait`) over `dyn Trait` unless code size matters.
- **Inherent impls vs. traits**: Use inherent `impl` blocks by default. Define a trait only for generic bounds, `impl Trait`/`dyn Trait`, or extension traits — never merely to organize code.
- **Extension traits**: Suffix with `Ext` (e.g., `ForeignTypeExt`). The team owning the base type should own the extension trait, except for well-known foundational libraries.
- **Key trait conventions**:
  - Public-field structs: consider implementing traits supported by all fields.
  - Error types: implement `Copy` whenever possible (when fields allow).
  - `Copy`: implement when the type will clearly remain `Copy`.
  - `Clone`: implement on most types unless they represent external resources.
  - `Default`: implement when `new()` or a default state exists, and on all-public "bag of options" structs (enabling `..Default::default()`).
  - `PartialEq` / `PartialOrd`: prefer over `Eq` / `Ord` unless reflexivity (`Eq`) or total ordering (`Ord`) holds.
  - Map keys / cached types: implement `Hash` and `Eq` (plus `Ord` if total ordering exists).
- **Pair `From` with constructors**: When a `From` impl is a primary way to construct a type, pair it with an inherent `new()`, `new_from_foo()`, or `from_foo()` method.

## Naming

- **Conversion prefixes**: Follow `as_`, `to_`, and `into_` receiver conventions (`wrong_self_convention`).
- **Initialization**: Use `new()`, `new_with_foo()` for additional constructors, `try_new()` when returning `Result`, and `from_foo()` paired with `From` for value-to-value conversions.
- **Getters and setters**:
  - `foo(&self) -> &T` (or `T` if `Copy`), `foo_mut(&mut self) -> &mut T`
  - `take_foo(&mut self) -> Option<T>` (clears to `None`/default and returns old value)
  - `set_foo(&mut self, T)` and `replace_foo(&mut self, T) -> T`
  - `with_foo(&self, impl FnOnce(&T) -> R) -> R` / `with_mut_foo` for scoped access (preferred over returning `MutexGuard`/`RefCell` guards or when post-mutation validation is needed).
- **Lifetimes**: Give lifetimes descriptive names, especially on types. Exceptions: ultra-generic abstractions (`Cow`), anonymous `'_`, and up to two single-letter local lifetimes (`for<'a>` or input-to-output).
- **Generics**: Use short names indicative of the primary trait bound; use `T`/`U` when broadly unconstrained.
- **Abbreviations**: Spell out names rather than deleting letters or using project-local acronyms. Widely known abbreviations (e.g., Wikipedia-level, `IpAddr`) are acceptable.

## Documentation

- Document public APIs with `///` (items) and `//!` (crate/module top) in Markdown; use `//` for implementation notes and TODOs (mix both freely). Write doc comments directly rather than generating them via macros.
- Include representative examples at the crate/API level, `# Panics` for functions that panic on malformed input, and `# Safety` for `unsafe` functions and traits.
- Omit comments that merely restate the item name, explain language basics, or document self-explanatory enum variants. Omit lifetime docs unless lifetimes encode a non-obvious contract (`# Lifetimes`).

## API surface, safety, macros, and concurrency

- **Unsafe code**: Use safe Rust whenever equivalent functionality is possible. When `unsafe` is unavoidable:
  1. Isolate it inside a safe abstraction (ideally a small, low-dependency crate).
  2. Add a `# Safety` doc section on `unsafe` functions and traits.
  3. Place a `// SAFETY: ...` comment on every `unsafe` block and `unsafe impl` explaining why it is sound.
  4. Record a technical justification (why safe code is insufficient; include benchmarks if for performance).
- **Stable Rust**: Use stable features only; avoid unstable/nightly features.
- **Paired API sets**: Implement expected pairs together (e.g., `len()` with `is_empty()`).
- **`#[doc(hidden)]`**: Treat `#[doc(hidden)]` items you do not own as private.
- **`const fn`**: Mark public functions `const` only when committed to keeping them `const` (removing `const` is a breaking change).
- **Operator overloading**: Restrict operator overloads to mathematical or logical operations.
- **`#[non_exhaustive]`**: Apply to cross-team public enums and public structs with public fields. Exceptions: closed ontologies (e.g., `Color { Red, Green, Blue }` or `Rectangle`), two-state enums, types backed by LSC migration commitments, or structs intentionally supporting `..Default::default()` update syntax.
- **`#[must_use]`**: Apply to functions whose return value must be used (pure functions, error/critical results unless the return type is already `#[must_use]`), and to error types or lazy-computation types.
- **Startup**: Run initialization inside `main()`, never before `main()` (avoid `ctor`-style hooks).
- **Poisoned mutexes**: Never reach inside a poisoned mutex to recover its inner value.
- **Macro hierarchy**: Prefer in order: regular Rust (functions/types/traits/modules) → `macro_rules!` → other codegen → `proc_macro`.

## Implementation patterns

- **Explicit types**: Add explicit type annotations where inference hurts readability (especially `.into()`, `.parse()`, and complex iterator chains). Annotate variable bindings over turbofish; use `_` if turbofish is required.
- **Pattern matching over check-then-unwrap**: Prove validity to the compiler with `if let` / `match` instead of checking `is_some()` then calling `unwrap()`.
- **`expect` over `unwrap`**: When a panic is required for an invariant the type system cannot express, call `.expect("reason")` to document the invariant.
- **Matching `#[non_exhaustive]` enums**: List every known variant (grouping ignored ones into `IgnoredVariant | _ => {}`), or use `if let` / `let ... else` when handling only specific variants.
- **Assertion context**: Pass a format string to `assert!` when logging values, stating why an invariant holds, distinguishing API misuse from internal bugs, or replacing a comment. Omit strings that merely repeat the condition.
- **Direct loops over complex chains**: Replace long or stateful iterator combinator chains and `Iterator::for_each` with `for` loops. Assign combinator chains to a named variable before iterating in a `for` loop. Keep short chains (e.g., `.iter().any(...)`) when they are clearer than a loop.
- **No `catch_unwind`**: Propagate errors via `Result`; `panic::catch_unwind` is prohibited in first-party code (environments may use `panic=abort`).
- **String formatting**: Prefer `format!`/`write!` over `+` chains when concatenating more than two strings, and over `str::replace` for literal string substitutions.
