# Relation

A fast, pure-Rust CLI tool for analyzing function call graphs, architectural roles, coupling risk, and symbol dependencies across **Rust**, **Java**, **C++**, and **C** codebases—built with a custom zero-C-dependency parser.

## Purpose

This project was created for learning and experimentation—to explore building a lightweight static analysis tool for myself to make reading and navigating unfamiliar codebases easier. For now, it focuses only on **Rust**, **Java**, **C++**, and **C**, as these are the languages I use most frequently.

---

## Features

- **Pure Rust (Zero C-Dependencies):** No Tree-sitter or native C bindings required; compiles quickly into a single lightweight binary.
- **Multi-Language Curly-Brace Parser:** Supports:
  - **Rust** (`.rs`)
  - **Java** (`.java`)
  - **C++** (`.cpp`, `.cc`, `.cxx`, `.hpp`)
  - **C** (`.c`, `.h`)
- **Two-Way Relationship Overview:** Displays both `called by:` (incoming callers with file and line) and `calls:` (outgoing callees) per symbol.
- **Role + Centrality Classification (`-l` / `--levels`):** Classifies functions into architectural roles (`EntryPoint`, `Hub`, `Dispatcher`, `Utility`, `Bridge`, `Leaf`, `Isolated`) using dynamic median-based thresholds (`T_high`, `T_low`).
- **Coupling Heat Map & Cycle Detection:** Computes `coupling_score = fan_in × fan_out`, assigns percentile-based risk levels (`🔴 Critical`, `🟡 Important`, `🟢 Simple`, `⚪ Isolated`), and flags recursive/cyclic functions (`🔄 Cyclic`).
- **Call Tree Exploration (`-s <symbol> --tree`):** Traces multi-level outgoing call chains with configurable depth and automatic cycle stopping.
- **Noise Control & Filtering:** Filter out external/unresolved calls (`-i`), truncate long lists by default (`--verbose` for full), compact view (`-c`), or filter by `--critical`, `--cyclic`, and `--role`.
- **Graph & Data Export (`-f` / `--format`):** Export call graphs directly to **Mermaid** (`flowchart TD`) or **JSON**.

---

## Installation & Build

### Run directly with Cargo
```bash
cargo run -- <PATH> [OPTIONS]
```

### Build a release binary
```bash
cargo build --release
# Binary is located at ./target/release/relation
```

### Install locally
```bash
cargo install --path .
```

---

## CLI Reference

```text
Usage: relation [OPTIONS] [PATH]

Arguments:
  [PATH]  File or directory to analyze [default: .]

Options:
  -s, --symbol <SYMBOL>    Inspect incoming/outgoing relationships for a symbol
  -l, --levels             Show Role + Coupling Heat Map hierarchy report
  -v, --show-vars          Include variables in Overview mode
  -i, --internal-only      Hide external/unresolved calls in Overview, Symbol Detail (-s), and Call Tree modes [aliases: --no-external]
      --verbose            Show full called-by / calls lists without (+N more) truncation
  -c, --compact            Compact view in -l mode (hide called-by / calls sub-lines)
  -t, --tree               Show multi-level outgoing Call Tree in -s mode
  -d, --depth <DEPTH>      Maximum Call Tree depth in -s --tree mode [default: 4]
      --critical           Filter -l output to 🔴 Critical functions only
      --cyclic             Filter -l output to 🔄 Cyclic functions only
      --role <ROLE>        Filter -l output by comma-separated roles (e.g. hub,utility)
  -f, --format <FORMAT>    Output format: text, mermaid, json [default: text]
      --exclude <PATTERN>  Skip folders/files matching patterns (repeatable or comma-separated)
  -h, --help               Print help
  -V, --version            Print version
```

---

## Usage Guide

### 1. Project Overview (Default Mode)

Lists all scanned files and their functions/methods along with `called by:` and `calls:`.

```bash
# Scan a directory
relation ./src

# Hide external/stdlib/unresolved calls for a cleaner view
relation ./src -i

# Include variables as well as functions/methods
relation ./src -v

# Show all callers/callees without (+N more) truncation
relation ./src --verbose
```

---

### 2. Role & Coupling Heat Map (`-l` / `--levels`)

Analyzes the internal call graph to help you understand **where to start reading** and **which functions carry the highest refactoring risk**.

```bash
# Full Role + Coupling Heat Map report
relation ./src -l

# Compact summary (hides called-by / calls details)
relation ./src -l -c
```

#### Summary Header
At the top of `-l`, Relation prints:
- Total functions, `🔴 Critical` count, and `🔄 Cyclic` count
- **Top Hotspots:** Top 3 functions ranked by `coupling_score`
- **Dynamic Thresholds (`T_high`, `T_low`):** Automatically computed from the median non-zero degree of the codebase

#### Architectural Roles
| Role | Condition | Meaning |
|---|---|---|
| 🚀 **EntryPoint** | `in = 0, out > 0` | Top-level entry points — great for Top-Down reading |
| 🕸️ **Hub** | `in ≥ T_high, out ≥ T_high` | Central functions with high fan-in and fan-out |
| 📡 **Dispatcher** | `in < T_low, out ≥ T_high` | Orchestrators that fan out work to many callees |
| 🔁 **Utility** | `in ≥ T_high, out < T_low` | Shared helpers called by many functions |
| 🧩 **Bridge** | `in > 0, out > 0` | General intermediate connectors |
| 🍃 **Leaf** | `in > 0, out = 0` | Terminal functions — great for Bottom-Up reading |
| 📦 **Isolated** | `in = 0, out = 0` | Unconnected functions |

#### Coupling Heat Map
Coupling risk is scored as `coupling_score = fan_in × fan_out` (using unique internal callers and callees) and bucketed by the 25th (`P25`) and 75th (`P75`) percentiles of positive scores:
- 🔴 **Critical:** `score ≥ P75` (high blast radius if changed)
- 🟡 **Important:** `P25 ≤ score < P75`
- 🟢 **Simple:** Low coupling or one-sided (`in = 0` or `out = 0`)
- ⚪ **Isolated:** `in = 0` and `out = 0`
- `[🔄 Cyclic]` badge: Flagged whenever a function can reach itself in the call graph (direct or indirect recursion)

#### Filtering in `-l` Mode
```bash
# Focus only on high-risk Critical functions in compact view
relation ./src -l -c --critical

# Find all recursive/cyclic functions
relation ./src -l --cyclic

# Inspect specific roles (entry, hub, dispatcher, utility, bridge, leaf, isolated)
relation ./src -l --role hub,utility
```

---

### 3. Symbol Inspection & Call Tree (`-s` / `--symbol`)

#### Single-Level Detail
Shows where a symbol is defined, every incoming caller (`called by`), and every outgoing call site with line numbers:
```bash
relation ./src -s compute_hierarchy

# Hide external/stdlib calls in symbol detail mode
relation ./src -s main -i
```

#### Multi-Level Call Tree (`--tree`)
Traces the execution flow starting from a symbol down to `--depth` levels (default `4`), stopping cycles with `[🔄 cycle]`:
```bash
# Trace outgoing calls from main up to depth 3, hiding external calls
relation ./src -s main --tree -i -d 3
```

---

### 4. Exporting (`-f` / `--format`)

#### Mermaid Flowchart
Generates a `flowchart TD` diagram with Heat Map node styling (`critical`, `important`, `simple`, `isolated`) ready to paste into Markdown, GitHub PRs, or Notion:
```bash
relation ./src -f mermaid > graph.mmd
```

#### JSON
Exports `t_high`, `t_low`, and the full list of analyzed functions (`name`, `file`, `line`, `role`, `heat`, `level`, `in`, `out`, `coupling_score`, `is_cyclic`, `calls`) for downstream tooling or CI checks:
```bash
relation ./src -f json > report.json
```

---

## How It Works (Internal Architecture & Algorithms)

Relation is designed as a 5-stage static analysis pipeline in pure Rust—fast enough to scan whole repositories without invoking a compiler or external C parser:

```text
Source Files ──▶ 1. Discovery ──▶ 2. Tokenizer ──▶ 3. Scope/Symbol Parser ──▶ 4. Call Resolution ──▶ 5. Graph & Metrics
```

### 1. File Discovery (`src/analyzer.rs`, `src/parser/mod.rs`)
- Recursively walks the target path using `walkdir` (`follow_links`).
- Automatically skips hidden folders (`.git`, etc.), common dependency/build folders (`node_modules`, `venv`, `.venv`, `target`, `build`, `dist`, `out`, `vendor`, `cmake-build-*`), and any user-specified `--exclude` patterns.
- Routes supported file extensions to the parser: `.rs` (Rust), `.java` (Java), `.cpp`/`.cc`/`.cxx`/`.hpp` (C++), and `.c`/`.h` (C).

### 2. Lightweight Tokenizer (`src/parser/tokenizer.rs`)
Instead of building a full language-specific AST, Relation converts source code into a clean stream of structural tokens with 1-based line numbers:
- **Strips non-code noise:** Removes `//` and `/* ... */` comments as well as string and char literals (`"..."`, `'...'`, Rust raw/byte/C-strings like `r#"..."#`, `br#"..."#`, `b"..."`, `c"..."`) so braces or parentheses inside text never break scope tracking.
- **Preserves Rust lifetimes:** Distinguishes single-character literals (`'a'`, `'\n'`) from Rust lifetimes (`'a`, `'static`) so lifetimes do not swallow the rest of the file.
- **Skips C/C++ preprocessor directives:** When scanning `.c`/`.h`/`.cpp`/`.hpp`, ignores `#include`, `#define` (including `\` line continuations), and `#ifdef` lines so function-like macros do not masquerade as real functions.

### 3. Single-Pass Scope & Symbol Parser (`src/parser/c_family.rs`)
The parser scans the token stream using two stacks:
- **`scope_stack`:** Tracks enclosing `class`, `struct`, `interface` (and `impl`/`trait` in Rust, `enum` in Java/C++) using brace depth.
- **`fn_stack`:** Tracks the active enclosing function/method (supporting nested functions in Rust and anonymous-class methods in Java).

Using these stacks, it extracts:
- **Annotations/Attributes Filtering:** Skips Rust attributes (`#[...]`, `#![...]`) and Java annotations (`@Override`, `@GetMapping(...)`) so they are never misread as function calls or method headers.
- **Functions & Methods:**
  - **Rust:** Detects `fn <name>` that has a `{ ... }` body before `;` (ignoring bodyless `extern` or trait declarations).
  - **C/C++/Java:** Detects `<name>(...)` with a valid signature prefix (not preceded by `.`, `->`, `=`, `new`, `return`, `if`, etc.) followed by `{` before `;` or `=`. Also handles C++ out-of-line methods (`ClassName::method`) and destructors (`~ClassName`).
- **Variables:**
  - **Rust:** Extracts bound variable names from `let` patterns (including tuples/structs while ignoring variant/type constructors like `Some`, `Ok`, `Err`, `None`) as well as `const` and `static` declarations.
  - **C/C++/Java:** Inspects top-level/local statements at parenthesis depth 0 to catch variable and field declarations (`Type name;`, `Type name = ...;`, `Type a, b;`) while ignoring assignments, calls, and control statements.
- **Function Calls & Call Styles:** Any `ident(` (excluding control keywords like `if`, `for`, `while`, `match`, `constexpr`) inside a function is recorded as a `SymbolRef` tagged with its caller and **call style**:
  - `Direct`: `helper()`
  - `Method`: `obj.helper()` or `ptr->helper()`
  - `ScopedPath`: `Type::helper()` or `mod::helper()`

### 4. Context-Aware Symbol Resolution (`ProjectGraph::resolve_def_for_ref`)
To build accurate internal edges and avoid false matches with external libraries:
1. **Kind Separation:** Function/method calls only match `Function` or `Method` definitions—local variables with common names (`len`, `filter`, `label`, `badge`) never shadow real functions.
2. **Call-Style Matching:**
   - **`ScopedPath` (`A::b`):** `Self`/`self` resolves inside the caller's scope; `crate`/`super` resolves to top-level functions; otherwise matches a project scope `A` or module file stem `A`. External paths like `Cli::parse()` or `std::fs::read_to_string()` remain `None` (`external / unresolved`).
   - **`Method` (`x.b()`):** Matches `Method` definitions (`self`/`this` stays within the caller's scope; otherwise prefers same file & scope, then same file, then project-wide).
   - **`Direct` (`b()`):** Prefers same file & scope, then same file, then top-level functions, then project-wide.
3. **External Filtering (`-i` / `--internal-only`):** Any call whose `resolved_def` is `None` is classified as external and hidden when `-i` is enabled.

### 5. Call Graph Metrics, Roles & Cycle Detection (`ProjectGraph::compute_hierarchy`)
Internal functions are keyed uniquely by `(file, line)` so identically named methods in different classes or files never collide:
- **Degrees (`in`, `out`):** Counts unique internal callers (`in`) and unique internal callees (`out`).
- **Dynamic Thresholds (`T_high`, `T_low`):** Computes the median of all non-zero `in`/`out` degrees across the project:
  `T_high = max(median, 2)` and `T_low = max(ceil(T_high / 2), 2)`.
- **Architectural Roles:** Classifies each function into `EntryPoint`, `Hub`, `Dispatcher`, `Utility`, `Bridge`, `Leaf`, or `Isolated` based on `(in, out)` vs `(T_high, T_low)`.
- **Coupling Heat Map:** Scores impact as `coupling_score = in × out`, computes the 25th (`P25`) and 75th (`P75`) percentiles of positive scores, and assigns `Critical`, `Important`, `Simple`, or `Isolated`.
- **Call Depth (`[L1]`, `[L2]`, ...):** Runs Breadth-First Search (BFS) starting from `EntryPoint`/`Isolated` nodes (`in = 0` at Level 1) to assign call-chain depth (capped at 15 to avoid infinite expansion).
- **Cycle Detection (`[🔄 Cyclic]`):** Runs Depth-First Search (`can_reach_self`) from each function to flag direct and indirect recursion.

---

## Project Structure

```text
src/
├── main.rs               # CLI definition (Clap) and mode router
├── model.rs              # Core data structures (SymbolDef, SymbolRef, SymbolKind, CallStyle)
├── parser/
│   ├── mod.rs            # File extension dispatcher (.rs, .java, .cpp, .c, .h, .hpp)
│   ├── tokenizer.rs      # Strips comments, strings, lifetimes, and C/C++ preprocessor lines
│   └── c_family.rs       # Universal curly-brace scope, variable, and call parser
├── analyzer.rs           # ProjectGraph, call resolution, roles, heat map, cycle detection
└── printer.rs            # Terminal formatting, Call Tree, Mermaid & JSON exporters
```

