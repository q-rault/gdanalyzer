# Design

How gdanalyzer is built, why, and how it is checked.

## Two crates, one parser

[gdsyntax](https://github.com/q-rault/gdsyntax) parses GDScript into a
lossless tree: every byte of the file, comments and whitespace included,
is in it. It is a translation of Godot's tokenizer and parser, for syntax
only, and the base of gdtidy, gdtest and gdhealth.

gdanalyzer adds what comes after syntax: scopes, types, constant values,
and the errors and warnings of Godot's analyzer. Its `analyzer.rs` is a
translation of `gdscript_analyzer.cpp`, function by function, so that a new
Godot version is a diff to carry over. That file mutates Godot's parse tree
in place (`datatype`, `reduced_value`, `usages`, block `locals`, class
`members`), so the analyzer keeps a tree shaped like Godot's.

The question was where that tree comes from. gdanalyzer first had its own
translation of Godot's tokenizer and parser, next to gdsyntax's: two
translations of the same files to carry over at each Godot release, and no
link between the typed tree and the lossless one, which an editor
integration needs (hover, rename, fixes).

Options considered:

- **Keep both parsers** and match their nodes by position: twice the
  upkeep, and positions are ambiguous (several nodes share a range).
- **Make gdsyntax build both trees**: puts scopes and warnings into a
  syntax-only crate that four tools use.
- **Drop gdsyntax** for gdanalyzer's parser: loses the lossless tree, byte
  offsets and the nesting bound, and the tools depend on it.
- **Lower gdsyntax's tree into Godot's**, inside gdanalyzer, the way
  rust-analyzer lowers its syntax tree into its HIR. Chosen.

With lowering there is one parser to follow (gdsyntax pins its Godot release
in `godot.toml` and checks it with `just godot-sync`), each node can keep a
pointer into the lossless tree, deep nesting cannot overflow the stack, and
script classes can come from `gdsyntax::project`.

So: changes to parsing go in gdsyntax; what Godot's parser does beyond
syntax goes in `lower.rs`.

## The lowering (`src/lower.rs`)

`lower::parse(source, path)` runs `gdsyntax::parse`, then `lower::lower`
builds the tree Godot's parser builds, and does what gdsyntax leaves out on
purpose:

- each block's locals, identifiers resolved to them at parse time, and
  their usage counts;
- names declared twice (members, locals, parameters, enum keys, pattern
  binds);
- `@tool`, `@icon`, `@static_unload`, `@abstract` and `@warning_ignore*`
  bookkeeping;
- the parser's warnings: `EMPTY_FILE`, `STANDALONE_EXPRESSION`,
  `STANDALONE_TERNARY`, `RETURN_VALUE_DISCARDED`, `UNREACHABLE_CODE`,
  `UNREACHABLE_PATTERN`;
- Godot's node extents, which the lines of warnings depend on.

Scripts with syntax errors are lowered too (see below), so code being typed
is analyzed.

`src/script.rs` holds the result (`ParsedScript`: tree, errors, warnings,
ignored lines) and the annotation rules the lowering and the analyzer share.

### Godot's extents

Godot's nodes do not span what the syntax tree's nodes span:

- binary, ternary, assignment, cast, subscript, attribute, call and
  type-test nodes start at their left operand;
- declarations end before their newline;
- a type starts at the token before it; a block starts at its first
  statement;
- an `elif` is an `if` inside the `else` block;
- dedents do not move extents; a newline token is one column wide;
- inline setters and getters become `@var_setter` and `@var_getter`
  functions;
- at the end of the file, Godot's tokenizer adds a newline: a token on the
  last character ends at column 1 of the next line, and the end-of-file
  token and its dedents sit at column 1, one line past the last (two if the
  file ends with a newline);
- an annotation that ends a block (`@warning_ignore(...)` then a dedent)
  goes to the next statement or member, even outside that block, as Godot
  keeps annotations on a stack.

### One walk

Walking rowan's tree allocates a cursor for every node and token visited,
and the extents look at the same tokens many times: a node's first and last
tokens, those of its parent, the token before a type. So `lower/flat.rs`
first flattens gdsyntax's tree, walking rowan's green tree once without
cursors: every node and token in one array, in source order, each node
with the end of its subtree and each token with its line and column. The
lowering then visits each syntax node once, and finds a node's start, end
and span in one look at its first tokens and one at its last ones
(`Lowerer::bounds`). `just lowering-dump` and `cargo run --release --bin
lowering -- time` check that a change to the lowering leaves its output
byte-identical and how long it takes.

### Spans

Besides Godot's extents, each node keeps `span`, the exact bytes of the
source it was lowered from: the range of that gdsyntax node or token without
the comments, whitespace, newlines and statement-ending semicolons around
it. `lower::lower` takes the
gdsyntax tree, which the caller keeps, and `covering_element(span)` finds
the syntax node back: hover, rename and fixes need that link.

A span is a `TextRange`, not a `SyntaxNodePtr`. Many of Godot's nodes come
from tokens (declared names, attribute names, a type's chain), which a
`SyntaxNodePtr` cannot point at, and some have no syntax node at all: an
`elif`'s `else` block, the negation of `not in`, inline accessors. A range
is also `Copy` and `Send` and holds no part of rowan's tree, so the parsed
script stays `Send`; the syntax kind a pointer would add is there when the
range is resolved. Nodes Godot adds span what they stand for (see
`ast::Node::span`).

### Syntax errors

Godot does not analyze a script that does not parse; gdanalyzer does, as an
editor needs. gdsyntax's recovery leaves `ERROR` nodes and nodes missing a
part (a broken node: the innermost node around an error, or one that leaves
a bracket open, and up through its parts, such as a parameter list to its
function or an argument list to its call).

- **Error nodes.** An erroneous expression becomes `Kind::Error`, a
  gdanalyzer-only kind: an *unknown* type, holding the sub-expressions that
  could be lowered (so their own errors are still found). A missing block is
  an empty one, a broken or lost type an `Error` type node (not no type,
  which would make a declaration untyped), a function with a broken
  signature has `FunctionData::broken_signature`, and one whose body a
  syntax error inside or right after it may have cut short has
  `FunctionData::body_may_be_cut` (the analyzer then doesn't ask for a
  `return` on every path). The analyzer reports nothing that hinges on an
  `Error`: it is unknown, and a `return` of one in a `void` function may be
  a cut-off call.
- **Lost names.** Recovery can swallow a declaration or move code to
  another block or class (an unexpected indent ends a block; a stray
  parenthesis turns the rest of the file into one expression). So that the
  analysis adds no error a syntax error caused, `Flat::mark_errors` lists
  the names it may have lost: names in `ERROR` nodes and broken nodes, every
  declared name, tokens left straight in a block, the words of strings in
  broken code or spanning lines (a stray quote pairs with a later string's
  opening one; the damage then starts at that string), keywords taken as
  names, names in the body of a function with a broken signature. An
  identifier that does not resolve is an `Error` if its name is lost or if
  it comes after the first syntax error; so is a local past the first
  syntax error whose name is lost (a function turned into a lambda declares
  its parameters there), `self` and `super` calls past it (they may be in
  another class), and an `extends` that may have lost its base. Undeclared
  names before the first syntax error are still reported.
- **Order.** Godot reports errors in the order of its single parse. The
  lowering tags each of its errors with how far its walk has come
  (`Lowerer::reached`, called after each member, statement, parameter...),
  and `merge_errors` puts the syntax errors before that point first. A
  scope error placed before a syntax error is reported first.

It is checked by injecting garbage lines (41 kinds) into the scripts Godot
accepts, each analyzed in the project of Godot's tests at its own path (so
preloads and script classes resolve): `tests/syntax_errors.rs` runs 7,140
of them, and 142,800 were run during development, with no panic and no
analyzer error.

### Pitfalls

- Godot treats `PI`, `TAU`, `INF` and `NAN` as identifiers, not literals.
- rowan's `first_token`, `last_token`, `next_token` and `prev_token` stop at
  empty nodes (an empty block, a parameter ending in one). The flattened
  tree (below) has no such case: a node's tokens are the tokens between it
  and the end of its subtree.
- `preload`'s path and `assert`'s arguments sit under an argument list.
- A name can be a keyword token: `var match`, `when`, the built-in
  constants.

## How it is checked

**Godot's own tests are the oracle.** `conformance` runs the scripts of
Godot's `modules/gdscript/tests/scripts/{parser,analyzer,runtime}` (vendored
by gdsyntax in `tests/godot/4.7`) and compares the status line and every
error and warning with Godot's `.out` files. `cargo test` runs it as a
floor: no script Godot accepts may be rejected, and the exact matches may
not go down.

**Silence over guessing.** What is not ported yet gets an *unknown* type,
and every check involving it is skipped. The number that matters for a
checker is the false errors: scripts Godot accepts and gdanalyzer rejects.
It stays at 0.

**The switch to gdsyntax was checked against the old parser.** Before
gdanalyzer's own tokenizer and parser were removed, both trees were compared
node by node (structure, extents, errors, warnings) on Godot's 543 test
scripts, about 1,000 scripts of real projects (the gdUnit4 and GUT addons
among them) and 6,000 randomly edited ones: identical, with no panic, except
3 edited scripts with a scope error (a name declared twice) before a syntax
error, which gdanalyzer, lowering only error-free trees then, did not report
first. It now does. The comparison tool is in the git history, at 3f3a67e;
`src/bin/lowering.rs` now dumps everything the lowering builds, to compare
before and after a change (`just lowering-dump`).

## Limits

- In a script with syntax errors, names a syntax error may have lost and
  undeclared names past the first syntax error are not reported, nor are
  errors that hinge on them.
- Script classes are types only within a project (`project::Project`):
  analyzed alone, a script knows other scripts' `class_name`s by name
  only (`analyzer::set_global_classes`), with unknown types. Within a
  project, the scripts a script extends or preloads are analyzed on demand
  and cached; in a dependency cycle, what comes from the script still
  being analyzed has an unknown type, where Godot resolves it in stages.
  Script autoloads are typed; scene autoloads are not (Godot types them
  from the autoload's instance, which exists only in the editor).
  Preloaded resources are typed from their files (`.tscn`, `.tres`
  header, `.import`), but their values are not read. `gdsyntax::project` has no API for the class map alone,
  so `Project::open` reads each script's `class_name` with
  `gdsyntax::project::parse_script`.
- Enums of scripts and of the engine are types; a script's enum with a
  value the port can't fold
  (an operator it doesn't evaluate) is an unknown type. Constants hold
  scalars, strings and arrays (folded only in `const` initializers, as
  Godot does); dictionaries and other constant values are opaque: known
  to be constant, not folded.
- Cyclic references are reported within a script. Through another
  script, a member of its main class reached by an attribute (`S.x`,
  where `S` is a preload, a constant holding one or a `class_name`) is
  reported when resolving it there reaches a member being resolved here
  ("Could not resolve external class member"): the other script, analyzed
  first, remembers which of its members reached this script
  (`ParsedScript::external_waits`). Other cycles between scripts leave
  the types unknown.
- Confusable identifiers use Unicode's data from `unicode-security`
  (skeletons and restriction levels), where Godot uses ICU's spoof
  checker: a newer Unicode version may judge a rare name differently.
- Over Godot's 543 test scripts, the lowering takes 7 ms (it took 29 ms
  before the tree was flattened) and gdsyntax 11 ms.

## Following Godot

gdanalyzer targets Godot 4.7.2. A new Godot release means:

1. gdsyntax follows it (`just godot-sync update` there) and is released.
2. Here, the diff of `gdscript_analyzer.cpp` is carried over to
   `analyzer.rs`, and that of `gdscript_parser.cpp` beyond syntax to
   `lower.rs`.
3. `data/engine-<version>.json` is extracted from the new engine:
   `godot --headless --dump-extension-api`, then
   `python3 scripts/slim_api.py extension_api.json data/engine-<version>.json`.
4. `conformance` on the new test scripts shows what changed.
